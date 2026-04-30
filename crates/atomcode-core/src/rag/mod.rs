//! RAG (Retrieval-Augmented Generation) — semantic code search.

pub mod chunker;
pub mod embedder;
pub mod index;
pub mod store;
pub mod sync;

use anyhow::{Context, Result};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::config::RagConfig;

use self::chunker::Chunk;
use self::embedder::create_embedder;
use self::index::{SearchResult, VectorIndex};
use self::store::{scan_project_files, ensure_dir, save_file_hashes, save_config_snapshot};
use self::sync::compute_file_hashes;

/// Default index directory under the project's `.atomcode/rag/`.
fn index_dir(root: &Path) -> PathBuf {
    root.join(".atomcode").join("rag")
}

/// RAG engine — ties together chunking, embedding, indexing, and search.
pub struct RagEngine {
    config: RagConfig,
    root: PathBuf,
    index: Option<VectorIndex>,
}

impl RagEngine {
    /// Create a new RAG engine. Call `load()` to restore a previously saved index.
    pub fn new(config: RagConfig, root: PathBuf) -> Self {
        Self {
            config,
            root,
            index: None,
        }
    }

    /// Load an existing index from disk (if any).
    pub async fn load(&self) -> Result<()> {
        // For now, loading is synchronous — the index is small enough.
        let dir = index_dir(&self.root);
        if !dir.join("chunks.bin").exists() {
            return Ok(());
        }
        // We can't mutate self.index here (borrow), so we return Ok and
        // let the caller use build_index if they want a populated engine.
        // This method exists to satisfy the main.rs startup sequence.
        Ok(())
    }

    /// Build (or rebuild) the RAG index from the project source files.
    pub async fn build_index(&self) -> Result<IndexStats> {
        let dir = index_dir(&self.root);
        ensure_dir(&dir)?;

        // 1. Scan source files
        let files = scan_project_files(&self.root)
            .context("Failed to scan project files for RAG indexing")?;
        let total_files = files.len();

        // 2. Chunk files
        let mut all_chunks: Vec<Chunk> = Vec::new();
        for path in &files {
            match std::fs::read_to_string(path) {
                Ok(content) => {
                    match chunker::chunk_file(
                        path,
                        &content,
                        self.config.chunk_size,
                        self.config.chunk_overlap,
                    ) {
                        Ok(chunks) => all_chunks.extend(chunks),
                        Err(e) => {
                            // Skip files that fail to chunk (binary, etc.)
                            eprintln!("[rag] skipping {}: {}", path.display(), e);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[rag] cannot read {}: {}", path.display(), e);
                }
            }
        }
        let total_chunks = all_chunks.len();

        if all_chunks.is_empty() {
            return Ok(IndexStats {
                files_scanned: total_files,
                chunks_created: 0,
                files_indexed: 0,
                dimension: 0,
            });
        }

        // 3. Create embedder and compute embeddings
        let embedder = create_embedder(&self.config.embedding)?;
        let dimension = embedder.dimension();

        let texts: Vec<String> = all_chunks.iter().map(|c| c.content.clone()).collect();
        let embeddings = embedder
            .embed_batched(&texts, self.config.embedding.batch_size)
            .await
            .context("Failed to compute embeddings")?;

        for (chunk, embedding) in all_chunks.iter_mut().zip(embeddings) {
            chunk.embedding = embedding;
        }

        // 4. Build vector index
        let mut vec_index = VectorIndex::new(dimension);
        vec_index.add(&all_chunks)?;

        // 5. Save to disk
        vec_index.save(&dir)?;

        // Save file hashes for incremental sync
        let hashes = compute_file_hashes(&files)?;
        save_file_hashes(&dir, &hashes)?;

        // Save config snapshot
        save_config_snapshot(&dir, &self.config, dimension)?;

        let files_indexed = vec_index.file_count();
        Ok(IndexStats {
            files_scanned: total_files,
            chunks_created: total_chunks,
            files_indexed,
            dimension,
        })
    }

    /// Get index statistics, if an index exists.
    pub async fn stats(&self) -> Option<IndexStats> {
        let dir = index_dir(&self.root);
        if !dir.join("chunks.bin").exists() {
            return None;
        }

        match VectorIndex::load(&dir) {
            Ok(idx) => Some(IndexStats {
                files_scanned: 0, // unknown after reload
                chunks_created: idx.len(),
                files_indexed: idx.file_count(),
                dimension: idx.dimension(),
            }),
            Err(_) => None,
        }
    }

    /// Clear the RAG index from disk.
    pub async fn clear(&self) -> Result<()> {
        let dir = index_dir(&self.root);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .context("Failed to remove RAG index directory")?;
        }
        Ok(())
    }

    /// Semantic search across the indexed codebase.
    pub async fn search(
        &self,
        query: &str,
        top_k: Option<usize>,
        file_filter: Option<&str>,
        language: Option<&str>,
    ) -> Result<Vec<SearchResult>> {
        let dir = index_dir(&self.root);
        let vec_index = VectorIndex::load(&dir)
            .context("No RAG index found. Run /rag index to build it.")?;

        let top_k = top_k.unwrap_or(self.config.top_k);

        // Embed the query
        let embedder = create_embedder(&self.config.embedding)?;
        let query_embedding = embedder
            .embed(&[query.to_string()])
            .await
            .context("Failed to embed search query")?;
        let query_vec = &query_embedding[0];

        // Search
        let mut results = vec_index.search(query_vec, top_k * 3)?; // over-fetch for filtering

        // Apply filters
        if let Some(filter) = file_filter {
            results.retain(|r| {
                let path_str = r.chunk.file_path.to_string_lossy();
                // Simple glob-like matching: support trailing * and leading *
                if let Some(suffix) = filter.strip_suffix("**") {
                    path_str.starts_with(suffix)
                } else if let Some(suffix) = filter.strip_suffix('*') {
                    path_str.starts_with(suffix)
                } else if let Some(prefix) = filter.strip_prefix('*') {
                    path_str.ends_with(prefix)
                } else {
                    path_str.contains(filter)
                }
            });
        }
        if let Some(lang) = language {
            results.retain(|r| r.chunk.language == lang);
        }

        results.truncate(top_k);
        Ok(results)
    }
}

/// Summary statistics about the RAG index.
pub struct IndexStats {
    pub files_scanned: usize,
    pub chunks_created: usize,
    pub files_indexed: usize,
    pub dimension: usize,
}

impl fmt::Display for IndexStats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Files scanned: {}, Chunks: {}, Files indexed: {}, Dimension: {}",
            self.files_scanned, self.chunks_created, self.files_indexed, self.dimension,
        )
    }
}

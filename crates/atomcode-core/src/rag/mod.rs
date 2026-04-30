//! RAG (Retrieval-Augmented Generation) — semantic code search.

pub mod chunker;
pub mod embedder;
pub mod index;
pub mod store;
pub mod sync;

use anyhow::{Context, Result};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::config::RagConfig;

use self::chunker::Chunk;
use self::embedder::create_embedder;
use self::index::{SearchResult, VectorIndex};
use self::store::{scan_project_files, ensure_dir, save_file_hashes, load_file_hashes, save_config_snapshot};
use self::sync::{compute_file_hashes, find_dirty_files};

/// Default index directory under the project's `.atomcode/rag/`.
fn index_dir(root: &Path) -> PathBuf {
    root.join(".atomcode").join("rag")
}

/// RAG engine — ties together chunking, embedding, indexing, and search.
pub struct RagEngine {
    config: RagConfig,
    root: PathBuf,
    /// In-memory cached index. Loaded on demand, populated after build.
    index: Arc<RwLock<Option<VectorIndex>>>,
}

impl RagEngine {
    /// Create a new RAG engine. Call `load()` to restore a previously saved index.
    pub fn new(config: RagConfig, root: PathBuf) -> Self {
        Self {
            config,
            root,
            index: Arc::new(RwLock::new(None)),
        }
    }

    /// Load an existing index from disk into memory (if any).
    pub async fn load(&self) -> Result<bool> {
        let dir = index_dir(&self.root);
        if !dir.join("chunks.bin").exists() {
            return Ok(false);
        }
        let loaded = VectorIndex::load(&dir)?;
        let mut idx = self.index.write().await;
        *idx = Some(loaded);
        Ok(true)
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

        let hashes = compute_file_hashes(&files)?;
        save_file_hashes(&dir, &hashes)?;
        save_config_snapshot(&dir, &self.config, dimension)?;

        // 6. Cache in memory
        let files_indexed = vec_index.file_count();
        let mut idx = self.index.write().await;
        *idx = Some(vec_index);

        Ok(IndexStats {
            files_scanned: total_files,
            chunks_created: total_chunks,
            files_indexed,
            dimension,
        })
    }

    /// Incremental sync: re-index only files that changed since last build.
    pub async fn sync_dirty(&self) -> Result<usize> {
        let dir = index_dir(&self.root);

        // Load stored hashes
        let stored_hashes = load_file_hashes(&dir)?;
        if stored_hashes.is_empty() {
            return Ok(0);
        }

        // Scan current files
        let current_files = scan_project_files(&self.root)?;
        let (dirty, deleted) = find_dirty_files(&current_files, &stored_hashes);

        if dirty.is_empty() && deleted.is_empty() {
            return Ok(0);
        }

        // Need index loaded to remove old chunks
        let mut idx_guard = self.index.write().await;
        let idx = match idx_guard.as_mut() {
            Some(idx) => idx,
            None => {
                // Load from disk first
                let loaded = VectorIndex::load(&dir)?;
                *idx_guard = Some(loaded);
                idx_guard.as_mut().unwrap()
            }
        };

        // Remove chunks for deleted and dirty files
        let affected: std::collections::HashSet<&PathBuf> =
            dirty.iter().chain(deleted.iter()).collect();
        let old_ids: Vec<String> = idx
            .chunks()
            .filter(|c| affected.contains(&c.file_path))
            .map(|c| c.id.clone())
            .collect();
        idx.remove(&old_ids)?;

        // Re-chunk and embed only dirty files
        let mut new_chunks = Vec::new();
        for path in &dirty {
            if !path.exists() {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(chunks) = chunker::chunk_file(
                    path,
                    &content,
                    self.config.chunk_size,
                    self.config.chunk_overlap,
                ) {
                    new_chunks.extend(chunks);
                }
            }
        }

        let count = new_chunks.len();
        if !new_chunks.is_empty() {
            let embedder = create_embedder(&self.config.embedding)?;
            let texts: Vec<String> = new_chunks.iter().map(|c| c.content.clone()).collect();
            let embeddings = embedder
                .embed_batched(&texts, self.config.embedding.batch_size)
                .await?;

            for (chunk, embedding) in new_chunks.iter_mut().zip(embeddings) {
                chunk.embedding = embedding;
            }

            idx.add(&new_chunks)?;
        }

        // Save updated index and hashes
        idx.save(&dir)?;
        let all_files = scan_project_files(&self.root)?;
        let new_hashes = compute_file_hashes(&all_files)?;
        save_file_hashes(&dir, &new_hashes)?;

        Ok(count)
    }

    /// Get index statistics from the in-memory cache.
    pub async fn stats(&self) -> Option<IndexStats> {
        let idx = self.index.read().await;
        idx.as_ref().map(|idx| IndexStats {
            files_scanned: 0,
            chunks_created: idx.len(),
            files_indexed: idx.file_count(),
            dimension: idx.dimension(),
        })
    }

    /// Clear the RAG index from disk and memory.
    pub async fn clear(&self) -> Result<()> {
        let dir = index_dir(&self.root);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .context("Failed to remove RAG index directory")?;
        }
        let mut idx = self.index.write().await;
        *idx = None;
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
        // Get index from cache, or load from disk
        let idx_guard = self.index.read().await;
        let needs_load = idx_guard.is_none();
        drop(idx_guard);

        if needs_load {
            self.load().await?;
        }

        let idx_guard = self.index.read().await;
        let vec_index = idx_guard
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No RAG index found. Run /rag index to build it."))?;

        let top_k = top_k.unwrap_or(self.config.top_k);

        // Embed the query
        let embedder = create_embedder(&self.config.embedding)?;
        let query_embedding = embedder
            .embed(&[query.to_string()])
            .await
            .context("Failed to embed search query")?;
        let query_vec = &query_embedding[0];

        // Search
        let mut results = vec_index.search(query_vec, top_k * 3)?;

        // Apply filters
        if let Some(filter) = file_filter {
            let pattern = glob::Pattern::new(filter)
                .unwrap_or_else(|_| glob::Pattern::new("*").unwrap());
            results.retain(|r| pattern.matches_path(&r.chunk.file_path));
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

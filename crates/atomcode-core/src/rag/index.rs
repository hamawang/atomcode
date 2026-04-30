//! HNSW vector index wrapper — add, search, remove, save, load.

use anyhow::{Context, Result};
use hnsw_rs::prelude::*;
use std::collections::HashMap;
use std::path::Path;

use super::chunker::Chunk;

/// Search result with similarity score.
#[derive(Debug)]
pub struct SearchResult {
    pub chunk: Chunk,
    pub score: f32,
}

/// HNSW vector index backed by `hnsw_rs`.
pub struct VectorIndex {
    hnsw: Hnsw<'static, f32, DistCosine>,
    dimension: usize,
    chunks: HashMap<String, Chunk>,
    id_map: Vec<String>,
}

impl VectorIndex {
    /// Create a new empty index.
    pub fn new(dimension: usize) -> Self {
        Self::with_capacity(dimension, 10_000)
    }

    /// Create a new empty index with a capacity hint for better allocation.
    pub fn with_capacity(dimension: usize, expected_elements: usize) -> Self {
        let hnsw = Hnsw::new(16, expected_elements.max(1000), 16, 200, DistCosine {});

        Self {
            hnsw,
            dimension,
            chunks: HashMap::new(),
            id_map: Vec::new(),
        }
    }

    /// Add chunks to the index.
    pub fn add(&mut self, chunks: &[Chunk]) -> Result<()> {
        for chunk in chunks {
            if chunk.embedding.len() != self.dimension {
                anyhow::bail!(
                    "Chunk '{}' embedding dimension {} doesn't match index dimension {}",
                    chunk.id,
                    chunk.embedding.len(),
                    self.dimension
                );
            }
            let hnsw_id = self.id_map.len();
            self.hnsw.insert((chunk.embedding.as_slice(), hnsw_id));
            self.chunks.insert(chunk.id.clone(), chunk.clone());
            self.id_map.push(chunk.id.clone());
        }
        Ok(())
    }

    /// Search for nearest neighbors.
    pub fn search(&self, query: &[f32], top_k: usize) -> Result<Vec<SearchResult>> {
        if query.len() != self.dimension {
            anyhow::bail!(
                "Query dimension {} doesn't match index dimension {}",
                query.len(),
                self.dimension
            );
        }

        let ef_search = (top_k * 2).max(50);
        let neighbors = self.hnsw.search(query, top_k, ef_search);

        let mut results = Vec::new();
        for neighbor in neighbors {
            let idx = neighbor.d_id;
            if idx < self.id_map.len() {
                let chunk_id = &self.id_map[idx];
                if let Some(chunk) = self.chunks.get(chunk_id) {
                    results.push(SearchResult {
                        chunk: chunk.clone(),
                        score: 1.0 - neighbor.distance,
                    });
                }
            }
        }

        Ok(results)
    }

    /// Remove chunks by ID.
    pub fn remove(&mut self, chunk_ids: &[String]) -> Result<()> {
        for id in chunk_ids {
            self.chunks.remove(id);
        }
        Ok(())
    }

    /// Get all chunk IDs.
    pub fn all_chunk_ids(&self) -> Vec<String> {
        self.chunks.keys().cloned().collect()
    }

    /// Number of chunks in the index.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// Whether the index is empty.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Number of unique files represented.
    pub fn file_count(&self) -> usize {
        let mut files: std::collections::HashSet<&std::path::Path> = std::collections::HashSet::new();
        for chunk in self.chunks.values() {
            files.insert(&chunk.file_path);
        }
        files.len()
    }

    /// Index dimension.
    pub fn dimension(&self) -> usize {
        self.dimension
    }

    /// Iterate over all chunks.
    pub fn chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks.values()
    }

    /// Save index to a directory.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let chunks_path = dir.join("chunks.bin");
        let data = bincode::serialize(&(&self.chunks, &self.id_map))
            .context("Failed to serialize chunks")?;
        std::fs::write(&chunks_path, &data)?;
        Ok(())
    }

    /// Load index from a directory.
    /// Rebuilds HNSW graph from stored embeddings.
    pub fn load(dir: &Path) -> Result<Self> {
        let chunks_path = dir.join("chunks.bin");
        let data = std::fs::read(&chunks_path).context("Failed to read chunks.bin")?;
        let (chunks, id_map): (HashMap<String, Chunk>, Vec<String>) =
            bincode::deserialize(&data).context("Failed to deserialize chunks")?;

        let dimension = chunks
            .values()
            .next()
            .map(|c| c.embedding.len())
            .unwrap_or(768);

        let hnsw = Hnsw::new(16, 100, 16, 200, DistCosine {});
        for (idx, chunk_id) in id_map.iter().enumerate() {
            if let Some(chunk) = chunks.get(chunk_id) {
                if chunk.embedding.len() == dimension {
                    hnsw.insert((chunk.embedding.as_slice(), idx));
                }
            }
        }

        Ok(Self {
            hnsw,
            dimension,
            chunks,
            id_map,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_test_chunk(id: &str, embedding: Vec<f32>) -> Chunk {
        Chunk {
            id: id.to_string(),
            file_path: PathBuf::from("test.rs"),
            symbol_name: Some(format!("fn_{}", id)),
            language: "rust".to_string(),
            line_start: 1,
            line_end: 10,
            content: format!("fn fn_{}() {{}}", id),
            embedding,
            token_count: 10,
            last_modified: 0,
        }
    }

    #[test]
    fn add_and_search() {
        let mut idx = VectorIndex::new(4);
        let c1 = make_test_chunk("a", vec![1.0, 0.0, 0.0, 0.0]);
        let c2 = make_test_chunk("b", vec![0.0, 1.0, 0.0, 0.0]);
        let c3 = make_test_chunk("c", vec![0.9, 0.1, 0.0, 0.0]);
        idx.add(&[c1, c2, c3]).unwrap();

        let results = idx.search(&[1.0, 0.0, 0.0, 0.0], 2).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].chunk.id, "a");
    }

    #[test]
    fn remove_chunks() {
        let mut idx = VectorIndex::new(4);
        let c1 = make_test_chunk("a", vec![1.0, 0.0, 0.0, 0.0]);
        idx.add(&[c1]).unwrap();
        assert_eq!(idx.len(), 1);

        idx.remove(&["a".to_string()]).unwrap();
        assert_eq!(idx.len(), 0);
    }

    #[test]
    fn save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut idx = VectorIndex::new(4);
        let c1 = make_test_chunk("a", vec![1.0, 0.0, 0.0, 0.0]);
        let c2 = make_test_chunk("b", vec![0.0, 1.0, 0.0, 0.0]);
        idx.add(&[c1, c2]).unwrap();
        idx.save(dir.path()).unwrap();

        let loaded = VectorIndex::load(dir.path()).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.dimension(), 4);

        let results = loaded.search(&[1.0, 0.0, 0.0, 0.0], 1).unwrap();
        assert_eq!(results[0].chunk.id, "a");
    }

    #[test]
    fn dimension_mismatch_rejected() {
        let mut idx = VectorIndex::new(4);
        let c = make_test_chunk("a", vec![1.0, 0.0]);
        assert!(idx.add(&[c]).is_err());
    }
}

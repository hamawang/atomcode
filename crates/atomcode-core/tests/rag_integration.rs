//! Integration test for RAG end-to-end flow.
//! Tests chunking + index + search without real embedding (uses mock).

use atomcode_core::rag::chunker::{self, Chunk};
use atomcode_core::rag::index::VectorIndex;

/// Mock: create deterministic embeddings for testing.
fn mock_embed(text: &str) -> Vec<f32> {
    let hash = blake3::hash(text.as_bytes());
    let bytes = hash.as_bytes();
    bytes[..32]
        .iter()
        .map(|&b| (b as f32) / 255.0)
        .collect()
}

#[test]
fn end_to_end_chunk_index_search() {
    // 1. Create a temporary Rust file
    let dir = tempfile::tempdir().unwrap();
    let file_path = dir.path().join("auth.rs");
    std::fs::write(
        &file_path,
        r#"use std::collections::HashMap;

fn validate_token(token: &str) -> bool {
    !token.is_empty()
}

fn authenticate(user: &str, password: &str) -> Result<String, String> {
    if validate_token(password) {
        Ok(format!("Welcome, {}", user))
    } else {
        Err("Invalid credentials".to_string())
    }
}

struct Session {
    user: String,
    token: String,
}

impl Session {
    fn new(user: &str) -> Self {
        Self {
            user: user.to_string(),
            token: String::new(),
        }
    }

    fn is_valid(&self) -> bool {
        !self.token.is_empty()
    }
}
"#,
    )
    .unwrap();

    // 2. Chunk the file
    let content = std::fs::read_to_string(&file_path).unwrap();
    let chunks = chunker::chunk_file(&file_path, &content, 512, 64).unwrap();
    assert!(chunks.len() >= 3, "Expected at least 3 chunks, got {}", chunks.len());

    // 3. Add mock embeddings
    let chunks_with_embed: Vec<Chunk> = chunks
        .into_iter()
        .map(|mut c| {
            c.embedding = mock_embed(&c.content);
            c
        })
        .collect();

    // 4. Build index
    let mut idx = VectorIndex::new(32);
    idx.add(&chunks_with_embed).unwrap();
    assert_eq!(idx.len(), chunks_with_embed.len());

    // 5. Search
    let query = mock_embed("authenticate user with password");
    let results = idx.search(&query, 3).unwrap();
    assert!(!results.is_empty(), "Search should return results");
    assert!(results[0].score > 0.0, "Score should be positive");

    // 6. Save and reload
    let db_path = dir.path().join("vectordb");
    std::fs::create_dir_all(&db_path).unwrap();
    idx.save(&db_path).unwrap();

    let loaded = VectorIndex::load(&db_path).unwrap();
    assert_eq!(loaded.len(), chunks_with_embed.len());

    let results2 = loaded.search(&query, 3).unwrap();
    assert_eq!(results.len(), results2.len());
}

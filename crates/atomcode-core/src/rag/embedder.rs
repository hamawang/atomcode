//! Embedding backends — trait + Ollama/OpenAI/Cohere implementations.

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::config::RagEmbeddingConfig;

/// Unified trait for text embedding.
#[async_trait::async_trait]
pub trait Embedder: Send + Sync {
    /// Embed a batch of texts into vectors.
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;

    /// Embed with batching (splits into chunks of `batch_size`).
    async fn embed_batched(&self, texts: &[String], batch_size: usize) -> Result<Vec<Vec<f32>>> {
        let mut all_embeddings = Vec::with_capacity(texts.len());
        for batch in texts.chunks(batch_size) {
            let embeddings = self.embed(batch).await?;
            all_embeddings.extend(embeddings);
        }
        Ok(all_embeddings)
    }

    /// Vector dimension for this embedder.
    fn dimension(&self) -> usize;

    /// Backend name (e.g. "ollama", "openai").
    fn name(&self) -> &str;
}

/// Create an embedder from config.
pub fn create_embedder(config: &RagEmbeddingConfig) -> Result<Box<dyn Embedder>> {
    match config.backend.as_str() {
        "ollama" => Ok(Box::new(OllamaEmbedder::new(
            config.base_url.as_deref().unwrap_or("http://localhost:11434"),
            &config.model,
        ))),
        "openai" => {
            let api_key = config
                .api_key
                .as_deref()
                .context("OpenAI embedding requires api_key in [rag.embedding]")?;
            Ok(Box::new(OpenAIEmbedder::new(
                api_key,
                config.base_url.as_deref().unwrap_or("https://api.openai.com"),
                &config.model,
            )))
        }
        "cohere" => {
            let api_key = config
                .api_key
                .as_deref()
                .context("Cohere embedding requires api_key in [rag.embedding]")?;
            Ok(Box::new(CohereEmbedder::new(
                api_key,
                config.base_url.as_deref().unwrap_or("https://api.cohere.com"),
                &config.model,
            )))
        }
        other => anyhow::bail!("Unknown embedding backend: '{}'. Use ollama/openai/cohere.", other),
    }
}

// ─── Ollama ───

pub struct OllamaEmbedder {
    base_url: String,
    model: String,
    client: reqwest::Client,
}

impl OllamaEmbedder {
    pub fn new(base_url: &str, model: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model: model.to_string(),
            client: reqwest::Client::new(),
        }
    }
}

#[derive(Deserialize)]
struct OllamaEmbedResponse {
    embeddings: Vec<Vec<f32>>,
}

#[async_trait::async_trait]
impl Embedder for OllamaEmbedder {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let url = format!("{}/api/embed", self.base_url);
        let body = serde_json::json!({
            "model": self.model,
            "input": texts,
        });

        let resp = self
            .client
            .post(&url)
            .json(&body)
            .send()
            .await
            .context("Failed to connect to Ollama. Is it running? (ollama serve)")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Ollama API error {}: {}", status, body_text);
        }

        let parsed: OllamaEmbedResponse = resp
            .json()
            .await
            .context("Failed to parse Ollama embed response")?;

        Ok(parsed.embeddings)
    }

    fn dimension(&self) -> usize {
        768
    }

    fn name(&self) -> &str {
        "ollama"
    }
}

// ─── OpenAI ───

pub struct OpenAIEmbedder {
    api_key: String,
    base_url: String,
    model: String,
    client: reqwest::Client,
}

impl OpenAIEmbedder {
    pub fn new(api_key: &str, base_url: &str, model: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            model: model.to_string(),
            client: reqwest::Client::new(),
        }
    }
}

#[derive(Deserialize)]
struct OpenAIEmbeddingData {
    embedding: Vec<f32>,
}

#[derive(Deserialize)]
struct OpenAIEmbedResponse {
    data: Vec<OpenAIEmbeddingData>,
}

#[async_trait::async_trait]
impl Embedder for OpenAIEmbedder {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let url = format!("{}/v1/embeddings", self.base_url);
        let body = serde_json::json!({
            "model": self.model,
            "input": texts,
        });

        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .context("Failed to call OpenAI embedding API")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("OpenAI API error {}: {}", status, body_text);
        }

        let parsed: OpenAIEmbedResponse = resp
            .json()
            .await
            .context("Failed to parse OpenAI embed response")?;

        Ok(parsed.data.into_iter().map(|d| d.embedding).collect())
    }

    fn dimension(&self) -> usize {
        1536
    }

    fn name(&self) -> &str {
        "openai"
    }
}

// ─── Cohere ───

pub struct CohereEmbedder {
    api_key: String,
    base_url: String,
    model: String,
    client: reqwest::Client,
}

impl CohereEmbedder {
    pub fn new(api_key: &str, base_url: &str, model: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            model: model.to_string(),
            client: reqwest::Client::new(),
        }
    }
}

#[derive(Deserialize)]
struct CohereEmbedResponse {
    embeddings: Vec<Vec<f32>>,
}

#[async_trait::async_trait]
impl Embedder for CohereEmbedder {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let url = format!("{}/v1/embed", self.base_url);
        let body = serde_json::json!({
            "model": self.model,
            "texts": texts,
            "input_type": "search_document",
        });

        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .context("Failed to call Cohere embedding API")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            anyhow::bail!("Cohere API error {}: {}", status, body_text);
        }

        let parsed: CohereEmbedResponse = resp
            .json()
            .await
            .context("Failed to parse Cohere embed response")?;

        Ok(parsed.embeddings)
    }

    fn dimension(&self) -> usize {
        1024
    }

    fn name(&self) -> &str {
        "cohere"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_ollama_embedder() {
        let config = RagEmbeddingConfig {
            backend: "ollama".to_string(),
            model: "nomic-embed-text".to_string(),
            ..Default::default()
        };
        let embedder = create_embedder(&config).unwrap();
        assert_eq!(embedder.dimension(), 768);
        assert_eq!(embedder.name(), "ollama");
    }

    #[test]
    fn create_openai_embedder_requires_key() {
        let config = RagEmbeddingConfig {
            backend: "openai".to_string(),
            ..Default::default()
        };
        assert!(create_embedder(&config).is_err());
    }

    #[test]
    fn create_unknown_backend_fails() {
        let config = RagEmbeddingConfig {
            backend: "unknown".to_string(),
            ..Default::default()
        };
        assert!(create_embedder(&config).is_err());
    }
}

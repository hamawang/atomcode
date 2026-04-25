use std::pin::Pin;

use anyhow::Result;
use async_trait::async_trait;
use futures::stream::StreamExt;
use futures::Stream;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use crate::config::provider::ProviderConfig;
use crate::conversation::message::{Message, MessageContent, Role};
use crate::stream::StreamEvent;
use crate::tool::ToolDef;

use super::LlmProvider;

pub struct OllamaProvider {
    client: Client,
    model: String,
    base_url: String,
}

impl OllamaProvider {
    pub fn new(config: &ProviderConfig) -> Result<Self> {
        Ok(Self {
            client: super::build_http_client(config.user_agent.as_deref()),
            model: config.model.clone(),
            base_url: config
                .base_url
                .clone()
                .unwrap_or_else(|| "http://localhost:11434".to_string()),
        })
    }

    fn format_messages(messages: &[Message]) -> Vec<serde_json::Value> {
        messages
            .iter()
            .map(|m| {
                json!({
                    "role": match m.role {
                        Role::System => "system",
                        Role::User => "user",
                        Role::Assistant => "assistant",
                        Role::Tool => "tool",
                    },
                    "content": match &m.content {
                        MessageContent::Text(s) => s.as_str(),
                        MessageContent::AssistantWithToolCalls { text, .. } => text.as_deref().unwrap_or(""),
                        MessageContent::ToolResult(r) => &r.output,
                        MessageContent::ToolResultRef(r) => &r.summary,
                    },
                })
            })
            .collect()
    }

    fn build_request_body(model: &str, messages: &[Message]) -> serde_json::Value {
        json!({
            "model": model,
            "messages": Self::format_messages(messages),
            "stream": true,
        })
    }
}

#[derive(Deserialize)]
struct OllamaChunk {
    message: Option<OllamaMessage>,
    done: bool,
    #[serde(default)]
    prompt_eval_count: usize,
    #[serde(default)]
    eval_count: usize,
}

#[derive(Deserialize)]
struct OllamaMessage {
    content: String,
}

#[async_trait]
impl LlmProvider for OllamaProvider {
    fn chat_stream(
        &self,
        messages: &[Message],
        _tools: Option<&[ToolDef]>,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
        let url = normalize_base_url(&self.base_url);
        let body = Self::build_request_body(&self.model, messages);

        let request = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);

        let policy = crate::provider::retry::RetryPolicy::default_policy();

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        tokio::spawn(async move {
            let response = match crate::provider::retry::send_with_retry(request, &policy).await {
                Ok(resp) => resp,
                Err(e) => {
                    let _ = tx.send(Ok(StreamEvent::Error(format!("Connection failed: {}", e))));
                    return;
                }
            };

            if !response.status().is_success() {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let _ = tx.send(Ok(StreamEvent::Error(format!(
                    "Ollama error ({}): {}",
                    status, body
                ))));
                return;
            }

            let mut buffer = String::new();
            let mut byte_stream = response.bytes_stream();

            while let Some(chunk) = byte_stream.next().await {
                let text = match chunk {
                    Ok(bytes) => String::from_utf8_lossy(&bytes).to_string(),
                    Err(e) => {
                        let _ = tx.send(Ok(StreamEvent::Error(e.to_string())));
                        return;
                    }
                };

                buffer.push_str(&text);

                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line.is_empty() {
                        continue;
                    }

                    if let Ok(chunk) = serde_json::from_str::<OllamaChunk>(&line) {
                        if chunk.done {
                            if chunk.eval_count > 0 || chunk.prompt_eval_count > 0 {
                                let _ =
                                    tx.send(Ok(StreamEvent::Usage(crate::stream::TokenUsage {
                                        prompt_tokens: chunk.prompt_eval_count,
                                        completion_tokens: chunk.eval_count,
                                        cached_tokens: 0,
                                    })));
                            }
                            let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                            return;
                        } else if let Some(msg) = chunk.message {
                            if !msg.content.is_empty() {
                                let _ = tx.send(Ok(StreamEvent::Delta(msg.content)));
                            }
                        }
                    }
                }
            }

            let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
        });

        Ok(Box::pin(
            tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        ))
    }

    fn model_name(&self) -> &str {
        &self.model
    }
}

fn normalize_base_url(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if base.ends_with("/api/chat") {
        base.to_string()
    } else {
        format!("{}/api/chat", base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::result_store::ToolResultRef;
    use crate::tool::{ToolCall, ToolResult};
    use serde_json::json;

    #[test]
    fn normalize_base_url_bare_host() {
        assert_eq!(
            normalize_base_url("http://localhost:11434"),
            "http://localhost:11434/api/chat"
        );
    }

    #[test]
    fn normalize_base_url_trailing_slash() {
        assert_eq!(
            normalize_base_url("http://localhost:11434/"),
            "http://localhost:11434/api/chat"
        );
    }

    #[test]
    fn normalize_base_url_full_path_preserved() {
        assert_eq!(
            normalize_base_url("http://localhost:11434/api/chat"),
            "http://localhost:11434/api/chat"
        );
    }

    #[test]
    fn format_messages_maps_all_supported_message_variants() {
        let messages = vec![
            Message::new(Role::System, "system"),
            Message::new(Role::User, "hello"),
            Message {
                role: Role::Assistant,
                content: MessageContent::AssistantWithToolCalls {
                    text: Some("thinking".into()),
                    tool_calls: vec![ToolCall {
                        id: "call_1".into(),
                        name: "grep".into(),
                        arguments: "{\"pattern\":\"foo\"}".into(),
                    }],
                    reasoning_content: None,
                },
            },
            Message {
                role: Role::Tool,
                content: MessageContent::ToolResult(ToolResult {
                    call_id: "call_1".into(),
                    output: "done".into(),
                    success: true,
                }),
            },
        ];

        let formatted = OllamaProvider::format_messages(&messages);

        assert_eq!(
            formatted,
            vec![
                json!({"role": "system", "content": "system"}),
                json!({"role": "user", "content": "hello"}),
                json!({"role": "assistant", "content": "thinking"}),
                json!({"role": "tool", "content": "done"}),
            ]
        );
    }

    #[test]
    fn format_messages_tool_result_ref_maps_to_summary() {
        let messages = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResultRef(ToolResultRef {
                call_id: "call_1".into(),
                hash: "abc123".into(),
                summary: "short summary".into(),
                byte_size: 2048,
                success: true,
            }),
        }];

        let formatted = OllamaProvider::format_messages(&messages);

        assert_eq!(
            formatted,
            vec![json!({"role": "tool", "content": "short summary"})]
        );
    }

    #[test]
    fn format_messages_assistant_with_tool_calls_text_none() {
        let messages = vec![Message {
            role: Role::Assistant,
            content: MessageContent::AssistantWithToolCalls {
                text: None,
                tool_calls: vec![ToolCall {
                    id: "call_1".into(),
                    name: "read_file".into(),
                    arguments: "{\"path\":\"src/main.rs\"}".into(),
                }],
                reasoning_content: None,
            },
        }];

        let formatted = OllamaProvider::format_messages(&messages);

        assert_eq!(formatted.len(), 1);
        assert_eq!(formatted[0]["role"], "assistant");
        assert_eq!(formatted[0]["content"], "");
    }

    #[test]
    fn format_messages_preserves_empty_and_plain_tool_text() {
        let messages = vec![
            Message::new(Role::User, "   "),
            Message {
                role: Role::Tool,
                content: MessageContent::Text("plain".into()),
            },
        ];

        let formatted = OllamaProvider::format_messages(&messages);

        assert_eq!(formatted.len(), 2);
        assert_eq!(formatted[0]["content"], "   ");
        assert_eq!(formatted[1]["content"], "plain");
    }

    #[test]
    fn build_request_body_has_expected_shape() {
        let messages = vec![Message::new(Role::User, "hello")];
        let body = OllamaProvider::build_request_body("qwen3:8b", &messages);

        assert_eq!(body["model"], "qwen3:8b");
        assert_eq!(body["stream"], true);
        assert_eq!(
            body["messages"],
            json!([{"role": "user", "content": "hello"}])
        );
    }
}

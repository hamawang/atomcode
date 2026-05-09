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
use crate::tool::{ToolCall, ToolDef};

use super::retry::RetryPolicy;
use super::LlmProvider;

pub struct GeminiProvider {
    client: Client,
    model: String,
    api_key: String,
    base_url: String,
    max_tokens: Option<i32>,
    config: ProviderConfig,
}

impl GeminiProvider {
    pub fn new(config: &ProviderConfig) -> Result<Self> {
        let api_key = match &config.api_key {
            Some(k) if !k.trim().is_empty() => k.clone(),
            _ => anyhow::bail!("API key required for Gemini provider"),
        };

        let base_url = config
            .base_url
            .clone()
            .unwrap_or_else(|| "https://generativelanguage.googleapis.com".to_string());

        if !base_url.starts_with("https://") {
            anyhow::bail!("Gemini API requires HTTPS base URL");
        }

        Ok(Self {
            client: super::build_http_client(config.user_agent.as_deref(), config.skip_tls_verify),
            model: config.model.clone(),
            api_key,
            base_url,
            max_tokens: config.max_tokens.map(|m| m as i32),
            config: config.clone(),
        })
    }

    fn build_url(&self) -> String {
        let url = if self.base_url.contains(":generateContent")
            || self.base_url.contains(":streamGenerateContent")
        {
            self.base_url.clone()
        } else if self.base_url.contains("/models/") {
            format!(
                "{}:streamGenerateContent",
                self.base_url.trim_end_matches('/')
            )
        } else {
            format!(
                "{}/v1beta/models/{}:streamGenerateContent",
                self.base_url.trim_end_matches('/'),
                self.model
            )
        };
        if url.contains('?') {
            format!("{}&key={}", url, self.api_key)
        } else {
            format!("{}?key={}", url, self.api_key)
        }
    }

    fn format_messages(&self, messages: &[Message]) -> Vec<serde_json::Value> {
        let mut contents = Vec::new();

        // 1. 先收集 call_id -> tool_name 映射（用于 ToolResult 关联）
        let mut call_id_to_name: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for msg in messages {
            if let MessageContent::AssistantWithToolCalls { tool_calls, .. } = &msg.content {
                for tc in tool_calls {
                    call_id_to_name.insert(tc.id.clone(), tc.name.clone());
                }
            }
        }

        for msg in messages {
            match &msg.content {
                MessageContent::Text(s) => {
                    if s.trim().is_empty() {
                        continue;
                    }
                    let role = match msg.role {
                        // System messages are handled by build_system_parts() via systemInstruction field.
                        // Skip them here to avoid duplication.
                        Role::System => continue,
                        Role::User => "user",
                        Role::Assistant => "model",
                        Role::Tool => "user",
                    };
                    contents.push(json!({
                        "role": role,
                        "parts": [{"text": s}]
                    }));
                }
                MessageContent::AssistantWithToolCalls {
                    text,
                    tool_calls,
                    reasoning_content,
                } => {
                    let mut parts = Vec::new();
                    if let Some(rc) = reasoning_content.as_ref().filter(|s| !s.is_empty()) {
                        parts.push(json!({"text": rc}));
                    }
                    if let Some(t) = text.as_ref().filter(|s| !s.is_empty()) {
                        parts.push(json!({"text": t}));
                    }
                    for tc in tool_calls {
                        let args: serde_json::Value =
                            serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
                        parts.push(json!({
                            "functionCall": {
                                "name": tc.name,
                                "args": args
                            }
                        }));
                    }
                    if !parts.is_empty() {
                        contents.push(json!({
                            "role": "model",
                            "parts": parts
                        }));
                    }
                }
                MessageContent::ToolResult(r) => {
                    let output = if r.output.is_empty() {
                        "(empty)".to_string()
                    } else if r.output.chars().count() > 200 {
                        let truncated: String = r.output.chars().take(200).collect();
                        format!("{}...", truncated)
                    } else {
                        r.output.clone()
                    };
                    // Use tool name (not call_id) so Gemini can match the response
                    let tool_name = call_id_to_name.get(&r.call_id).cloned()
                        .unwrap_or_else(|| {
                            eprintln!("WARN: tool name not found for call_id={}, using call_id as fallback", r.call_id);
                            r.call_id.clone()
                        });
                    contents.push(json!({
                        "role": "user",
                        "parts": [{
                            "functionResponse": {
                                "name": tool_name,
                                "response": {
                                    "content": output
                                }
                            }
                        }]
                    }));
                }
                MessageContent::ToolResultRef(r) => {
                    let summary = if r.summary.is_empty() {
                        "(empty)".to_string()
                    } else if r.summary.chars().count() > 200 {
                        let truncated: String = r.summary.chars().take(200).collect();
                        format!("{}...", truncated)
                    } else {
                        r.summary.clone()
                    };
                    // Use call_id_to_name mapping to get the correct tool name,
                    // matching how ToolResult handles it (fixes functionResponse.name bug).
                    let tool_name = call_id_to_name
                        .get(&r.call_id)
                        .cloned()
                        .unwrap_or_else(|| "tool_result".to_string());
                    contents.push(json!({
                        "role": "user",
                        "parts": [{
                            "functionResponse": {
                                "name": tool_name,
                                "response": {
                                    "content": summary
                                }
                            }
                        }]
                    }));
                }
            }
        }

        contents
    }

    fn build_request_body(
        &self,
        messages: &[Message],
        tools: Option<&[ToolDef]>,
    ) -> serde_json::Value {
        let contents = self.format_messages(messages);

        let mut body = json!({
            "contents": contents,
        });

        // System instruction - Gemini native support
        let system_parts = self.build_system_parts(messages);
        if !system_parts.is_empty() {
            body["systemInstruction"] = json!({
                "parts": system_parts
            });
        }

        // Map AtomCode tool defs to Gemini function declarations
        if let Some(tool_defs) = tools {
            if !tool_defs.is_empty() {
                let functions: Vec<serde_json::Value> = tool_defs
                    .iter()
                    .map(|td| {
                        let params = if td.parameters.get("type") == Some(&json!("object"))
                            && td.parameters.get("properties").is_some()
                        {
                            td.parameters.clone()
                        } else {
                            json!({
                                "type": "object",
                                "properties": {},
                                "required": []
                            })
                        };

                        json!({
                            "name": td.name,
                            "description": td.description,
                            "parameters": params
                        })
                    })
                    .collect();

                body["tools"] = json!([{
                    "function_declarations": functions
                }]);
            }
        }

        // Generation config
        let mut generation_config = serde_json::Map::new();

        if let Some(max_tokens) = self.max_tokens {
            generation_config.insert("maxOutputTokens".to_string(), json!(max_tokens));
        }

        if let Some(temp) = self.config.temperature {
            generation_config.insert("temperature".to_string(), json!(temp));
        }

        if let Some(p) = self.config.top_p {
            generation_config.insert("topP".to_string(), json!(p));
        }

        if let Some(k) = self.config.top_k {
            generation_config.insert("topK".to_string(), json!(k));
        }

        if let Some(seqs) = self.config.stop_sequences.as_ref() {
            if !seqs.is_empty() {
                generation_config.insert("stopSequences".to_string(), json!(seqs));
            }
        }

        // Thinking config
        if let Some(thinking_enabled) = self.config.thinking_enabled {
            if thinking_enabled {
                generation_config.insert("thinkingType".to_string(), json!("enabled"));
                if let Some(budget) = self.config.thinking_budget {
                    generation_config.insert("thinkingBudget".to_string(), json!(budget as i32));
                }
            }
        }

        // Response modalities — only restrict when thinking is enabled
        if generation_config.contains_key("thinkingType") {
            generation_config.insert("responseModalities".to_string(), json!(["text"]));
        }

        body["generationConfig"] = json!(generation_config);

        // Safety settings
        body["safetySettings"] = json!([
            {
                "category": "HARM_CATEGORY_HARASSMENT",
                "threshold": "BLOCK_ONLY_HIGH"
            },
            {
                "category": "HARM_CATEGORY_HATE_SPEECH",
                "threshold": "BLOCK_ONLY_HIGH"
            },
            {
                "category": "HARM_CATEGORY_SEXUALLY_EXPLICIT",
                "threshold": "BLOCK_ONLY_HIGH"
            },
            {
                "category": "HARM_CATEGORY_DANGEROUS_CONTENT",
                "threshold": "BLOCK_ONLY_HIGH"
            }
        ]);

        body
    }

    fn build_system_parts(&self, messages: &[Message]) -> Vec<serde_json::Value> {
        let mut parts = Vec::new();
        for msg in messages {
            if let MessageContent::Text(s) = &msg.content {
                if msg.role == Role::System && !s.trim().is_empty() {
                    parts.push(json!({"text": s}));
                }
            }
        }
        parts
    }
}

// ── SSE deserialization ──────────────────────────────────────────────────────

#[derive(Deserialize)]
#[allow(dead_code)]
struct GeminiSSE {
    candidates: Option<Vec<GeminiCandidate>>,
    #[serde(default)]
    usage_metadata: Option<GeminiUsage>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GeminiCandidate {
    #[serde(default)]
    content: Option<GeminiContent>,
    #[serde(default)]
    finish_reason: Option<String>,
    #[serde(default)]
    token_count: Option<usize>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GeminiContent {
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    parts: Option<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GeminiUsage {
    #[serde(default)]
    prompt_token_count: usize,
    #[serde(default)]
    candidates_token_count: usize,
    #[serde(default)]
    total_token_count: usize,
}

#[async_trait]
impl LlmProvider for GeminiProvider {
    fn chat_stream(
        &self,
        messages: &[Message],
        tools: Option<&[ToolDef]>,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
        let body = self.build_request_body(messages, tools);
        let url = self.build_url();

        let request = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        tokio::spawn(async move {
            let policy = RetryPolicy::default_policy();
            let response = match crate::provider::retry::send_with_retry(request, &policy).await {
                Ok(resp) => resp,
                Err(e) => {
                    let _ = tx.send(Err(anyhow::anyhow!(
                        "Connection failed: {}",
                        e
                    )));
                    return;
                }
            };

            if !response.status().is_success() {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let _ = tx.send(Err(anyhow::anyhow!(
                    "Gemini API error ({}): {}",
                    status,
                    body
                )));
                return;
            }

            let mut stream = response.bytes_stream();
            // Persistent SSE buffer — accumulates partial data across HTTP chunk boundaries.
            // A single SSE JSON object may be split across multiple chunks.
            let mut sse_buffer = String::new();
            const SSE_BUFFER_MAX: usize = 512 * 1024; // 512KB safety cap
            let mut in_tool_call = false;
            let mut current_tool_name: Option<String> = None;
            let mut current_tool_args = String::new();
            let mut current_tool_args_json = String::new();
            let mut current_tool_id: Option<String> = None;
            let mut last_usage: Option<GeminiUsage> = None;

            while let Some(chunk_result) = stream.next().await {
                let chunk = match chunk_result {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        let _ = tx.send(Err(anyhow::anyhow!("Stream error: {}", e)));
                        break;
                    }
                };

                let text = match String::from_utf8(chunk.to_vec()) {
                    Ok(t) => t,
                    Err(_) => continue,
                };

                // SSE buffer: accumulate partial data across chunk boundaries.
                sse_buffer.push_str(&text);

                // Safety cap: prevent unbounded memory growth from malformed SSE (no newline).
                if sse_buffer.len() > SSE_BUFFER_MAX {
                    sse_buffer.clear();
                    let _ = tx.send(Err(anyhow::anyhow!(
                        "SSE buffer overflow (>{}) — dropping stream",
                        SSE_BUFFER_MAX
                    )));
                    break;
                }

                // Process complete SSE lines from the buffer
                while let Some(newline_pos) = sse_buffer.find('\n') {
                    let line = sse_buffer[..newline_pos].to_string();
                    sse_buffer = sse_buffer[newline_pos + 1..].to_string();
                    if !line.starts_with("data: ") {
                        continue;
                    }
                    let json_str = &line[6..];
                    let trimmed = json_str.trim();
                    if trimmed.is_empty() || trimmed == "{}" {
                        continue;
                    }

                    let parsed: Result<GeminiSSE, _> = serde_json::from_str(trimmed);
                    let sse = match parsed {
                        Ok(s) => s,
                        Err(_) => continue,
                    };

                    // Capture usage metadata
                    if let Some(usage) = sse.usage_metadata {
                        last_usage = Some(usage);
                        continue;
                    }

                    let candidates = match sse.candidates {
                        Some(c) => c,
                        None => continue,
                    };

                    for candidate in candidates {
                        if let Some(finish_reason) = candidate.finish_reason {
                            if finish_reason == "STOP" {
                                // Normal completion — flush any pending tool call
                                if in_tool_call {
                                    if let Some(id) = current_tool_id.clone() {
                                        let _ = tx.send(Ok(StreamEvent::ToolCallDelta(
                                            current_tool_args.clone(),
                                        )));
                                        let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                            ToolCall {
                                                id,
                                                name: current_tool_name
                                                    .clone()
                                                    .unwrap_or_default(),
                                                arguments: current_tool_args.clone(),
                                            },
                                        )));
                                    }
                                    in_tool_call = false;
                                }

                                // Send usage
                                if let Some(ref usage) = last_usage {
                                    let _ = tx.send(Ok(StreamEvent::Usage(
                                        crate::stream::TokenUsage {
                                            prompt_tokens: usage.prompt_token_count,
                                            completion_tokens: usage.candidates_token_count,
                                            cached_tokens: 0,
                                        },
                                    )));
                                }

                                let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                                return;
                            }

                            if finish_reason == "MAX_TOKENS" {
                                // Truncated — flush pending tool call, report truncation
                                if in_tool_call {
                                    if let Some(id) = current_tool_id.clone() {
                                        let _ = tx.send(Ok(StreamEvent::ToolCallDelta(
                                            current_tool_args.clone(),
                                        )));
                                        let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                            ToolCall {
                                                id,
                                                name: current_tool_name
                                                    .clone()
                                                    .unwrap_or_default(),
                                                arguments: current_tool_args.clone(),
                                            },
                                        )));
                                    }
                                }

                                if let Some(ref usage) = last_usage {
                                    let _ = tx.send(Ok(StreamEvent::Usage(
                                        crate::stream::TokenUsage {
                                            prompt_tokens: usage.prompt_token_count,
                                            completion_tokens: usage.candidates_token_count,
                                            cached_tokens: 0,
                                        },
                                    )));
                                }

                                let _ = tx.send(Ok(StreamEvent::Done { truncated: true }));
                                return;
                            }

                            // SAFETY, RECITATION, BLOCKLIST, OTHER — report as error
                            let _ = tx.send(Err(anyhow::anyhow!(
                                "Gemini blocked response: finish_reason={}",
                                finish_reason
                            )));
                            return;
                        }

                        if let Some(content) = candidate.content {
                            if let Some(parts) = content.parts {
                                for part in parts {
                                    if let Some(text_val) = part.get("text").and_then(|t| t.as_str()) {
                                        // If we were in a tool call and now see text, flush it
                                        if in_tool_call {
                                            if let Some(ref id) = current_tool_id {
                                                let _ = tx.send(Ok(StreamEvent::ToolCallDelta(
                                                    current_tool_args.clone(),
                                                )));
                                                let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                                    ToolCall {
                                                        id: id.clone(),
                                                        name: current_tool_name
                                                            .clone()
                                                            .unwrap_or_default(),
                                                        arguments: current_tool_args.clone(),
                                                    },
                                                )));
                                            }
                                            in_tool_call = false;
                                        }

                                        let _ = tx.send(Ok(StreamEvent::Delta(text_val.to_string())));
                                    }

                                if let Some(fc) = part.get("functionCall").or_else(|| part.get("function_call")) {
                                        // Starting a new tool call or continuing
                                        if let Some(name) = fc
                                            .get("name")
                                            .and_then(|n| n.as_str())
                                        {
                                            if !in_tool_call {
                                                // New tool call

                                                let call_id =
                                                    format!("gc_{}", uuid::Uuid::new_v4().simple());
                                                current_tool_id = Some(call_id.clone());
                                                current_tool_name = Some(name.to_string());
                                                current_tool_args = String::new();
                                                current_tool_args_json = String::new();
                                                in_tool_call = true;

                                                let _ = tx.send(Ok(StreamEvent::ToolCallStart {
                                                    id: call_id,
                                                    name: name.to_string(),
                                                }));
                                            }
                                        }

                                        // Accumulate args — track only the delta to handle
                                        // Gemini's streaming where each chunk sends the full
                                        // JSON object but with progressively more characters.
                                        if in_tool_call {
                                            if let Some(args) = fc.get("args") {
                                                let args_str = args.to_string();
                                                let new_len = args_str.len();
                                                let old_len = current_tool_args_json.len();
                                                if new_len > old_len {
                                                    let delta = &args_str[old_len..];
                                                    current_tool_args_json.push_str(delta);
                                                    current_tool_args = current_tool_args_json.clone();
                                                    let _ = tx.send(Ok(StreamEvent::ToolCallDelta(
                                                        current_tool_args.clone(),
                                                    )));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Flush any pending tool call on stream end
            if in_tool_call {
                if let Some(ref id) = current_tool_id {
                    let _ = tx.send(Ok(StreamEvent::ToolCallDelta(
                        current_tool_args.clone(),
                    )));
                    let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                        ToolCall {
                            id: id.clone(),
                            name: current_tool_name
                                .clone()
                                .unwrap_or_default(),
                            arguments: current_tool_args.clone(),
                        },
                    )));
                }
            }

            // Send usage
            if let Some(usage) = last_usage {
                let _ = tx.send(Ok(StreamEvent::Usage(
                    crate::stream::TokenUsage {
                        prompt_tokens: usage.prompt_token_count,
                        completion_tokens: usage.candidates_token_count,
                        cached_tokens: 0,
                    },
                )));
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

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::provider::ProviderConfig;
    use crate::tool::result_store::ToolResultRef;
    use crate::tool::ToolResult;

    fn sample_config() -> ProviderConfig {
        ProviderConfig {
            provider_type: "gemini".to_string(),
            model: "gemini-2.0-flash".to_string(),
            api_key: Some("test-key".to_string()),
            base_url: None,
            system_prompt: None,
            max_tokens: Some(8192),
            context_window: 1_000_000,
            user_agent: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            thinking_enabled: None,
            thinking_budget: None,
            temperature: None,
            top_p: None,
            top_k: None,
            stop_sequences: None,
            skip_tls_verify: false,
            ephemeral: false,
        }
    }

    #[test]
    fn new_with_valid_config() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg);
        assert!(prov.is_ok());
    }

    #[test]
    fn new_with_missing_api_key() {
        let cfg = ProviderConfig {
            api_key: None,
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg);
        assert!(prov.is_err());
    }

    #[test]
    fn new_with_empty_api_key() {
        let cfg = ProviderConfig {
            api_key: Some("   ".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg);
        assert!(prov.is_err());
    }

    #[test]
    fn build_url_default() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_custom_base_with_models_path() {
        let cfg = ProviderConfig {
            base_url: Some("https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_full_generate_content() {
        let cfg = ProviderConfig {
            base_url: Some("https://api.example.com/v1/models/gemini-2.0-flash:generateContent".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://api.example.com/v1/models/gemini-2.0-flash:generateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_with_existing_query_params() {
        let cfg = ProviderConfig {
            base_url: Some("https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_with_existing_query_params_and_fallback() {
        let cfg = ProviderConfig {
            base_url: Some("https://api.example.com/v1beta/models/gemini-2.0-flash:generateContent".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://api.example.com/v1beta/models/gemini-2.0-flash:generateContent?key=test-key"
        );
    }

    #[test]
    fn format_messages_user_text() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::User,
            content: MessageContent::Text("Hello".to_string()),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "user");
        assert_eq!(result[0]["parts"][0]["text"], "Hello");
    }

    #[test]
    fn format_messages_system_prompt() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![
            Message {
                role: Role::System,
                content: MessageContent::Text("You are helpful".to_string()),
            },
            Message {
                role: Role::User,
                content: MessageContent::Text("Hi".to_string()),
            },
        ];
        let result = prov.format_messages(&msgs);
        // System is merged into first user message, so only 1 result
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "user");
        assert_eq!(result[0]["parts"][0]["text"], "Hi");
    }

    #[test]
    fn format_messages_empty_text_skipped() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![
            Message {
                role: Role::User,
                content: MessageContent::Text("  ".to_string()),
            },
        ];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn format_messages_assistant_with_tool_calls() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![
            Message {
                role: Role::User,
                content: MessageContent::Text("Run ls".to_string()),
            },
            Message {
                role: Role::Assistant,
                content: MessageContent::AssistantWithToolCalls {
                    text: Some("Let me run ls".to_string()),
                    tool_calls: vec![ToolCall {
                        id: "call_1".to_string(),
                        name: "bash".to_string(),
                        arguments: "{\"command\": \"ls\"}".to_string(),
                    }],
                    reasoning_content: None,
                },
            },
        ];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 2);
        // Assistant message with tool calls
        assert_eq!(result[1]["role"], "model");
        assert_eq!(result[1]["parts"][0]["text"], "Let me run ls");
        assert_eq!(result[1]["parts"][1]["functionCall"]["name"], "bash");
        assert_eq!(result[1]["parts"][1]["functionCall"]["args"]["command"], "ls");
    }

    #[test]
    fn format_messages_tool_result() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResult(ToolResult {
                call_id: "call_1".to_string(),
                output: "file1.txt\nfile2.txt".to_string(),
                success: true,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "user");
        assert_eq!(result[0]["parts"][0]["functionResponse"]["name"], "call_1");
        assert_eq!(result[0]["parts"][0]["functionResponse"]["response"]["content"], "file1.txt\nfile2.txt");
    }

    #[test]
    fn format_messages_tool_result_ref() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResultRef(ToolResultRef {
                call_id: "call_1".to_string(),
                hash: "abc123".to_string(),
                summary: "Output too large".to_string(),
                byte_size: 1000,
                success: true,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["parts"][0]["functionResponse"]["response"]["content"], "Output too large");
    }

    #[test]
    fn build_request_body_with_tools() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::User,
            content: MessageContent::Text("Hello".to_string()),
        }];
        let tools = vec![ToolDef {
            name: "read_file",
            description: "Read a file".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"}
                },
                "required": ["path"]
            }),
        }];
        let body = prov.build_request_body(&msgs, Some(&tools));
        assert!(body["tools"].is_array());
        assert!(body["tools"][0]["function_declarations"].is_array());
        assert_eq!(body["tools"][0]["function_declarations"][0]["name"], "read_file");
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 8192);
        // responseModalities is only set when thinking is enabled
        assert!(body["generationConfig"].get("responseModalities").is_none());
    }

    #[test]
    fn build_request_body_without_tools() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::User,
            content: MessageContent::Text("Hello".to_string()),
        }];
        let body = prov.build_request_body(&msgs, None);
        assert!(!body.as_object().unwrap().contains_key("tools"));
    }

    #[test]
    fn model_name() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        assert_eq!(prov.model_name(), "gemini-2.0-flash");
    }

    #[test]
    fn format_messages_multiple_turns() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![
            Message {
                role: Role::User,
                content: MessageContent::Text("Hello".to_string()),
            },
            Message {
                role: Role::Assistant,
                content: MessageContent::Text("Hi there!".to_string()),
            },
            Message {
                role: Role::User,
                content: MessageContent::Text("How are you?".to_string()),
            },
        ];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0]["role"], "user");
        assert_eq!(result[1]["role"], "model");
        assert_eq!(result[2]["role"], "user");
    }

    #[test]
    fn format_messages_system_role() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![
            Message {
                role: Role::System,
                content: MessageContent::Text("You are helpful".to_string()),
            },
            Message {
                role: Role::User,
                content: MessageContent::Text("Hello".to_string()),
            },
        ];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "user");
        assert!(result[0]["parts"][0]["text"].is_string());
    }

    #[test]
    fn format_messages_assistant_with_reasoning() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Assistant,
            content: MessageContent::AssistantWithToolCalls {
                text: Some("Answer".to_string()),
                tool_calls: vec![],
                reasoning_content: Some("Let me think...".to_string()),
            },
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "model");
    }

    #[test]
    fn format_messages_tool_calls() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Assistant,
            content: MessageContent::AssistantWithToolCalls {
                text: None,
                tool_calls: vec![ToolCall {
                    id: "call_1".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "test.txt"}).to_string(),
                }],
                reasoning_content: None,
            },
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "model");
    }

    #[test]
    fn build_request_body_max_tokens() {
        let cfg = ProviderConfig {
            max_tokens: Some(4096),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::User,
            content: MessageContent::Text("Test".to_string()),
        }];
        let body = prov.build_request_body(&msgs, None);
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 4096);
    }

    #[test]
    fn build_request_body_no_max_tokens() {
        let cfg = ProviderConfig {
            max_tokens: None,
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::User,
            content: MessageContent::Text("Test".to_string()),
        }];
        let body = prov.build_request_body(&msgs, None);
        // maxOutputTokens should not be set when config has None
        assert!(!body["generationConfig"].as_object().unwrap().contains_key("maxOutputTokens"));
    }

    #[test]
    fn format_messages_tool_result_with_error() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResult(ToolResult {
                call_id: "call_err".to_string(),
                output: "Error: file not found".to_string(),
                success: false,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["role"], "user");
        assert_eq!(
            result[0]["parts"][0]["functionResponse"]["response"]["content"],
            "Error: file not found"
        );
    }

    #[test]
    fn format_messages_long_output_truncated() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let long_output = "x".repeat(800);
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResult(ToolResult {
                call_id: "call_long".to_string(),
                output: long_output,
                success: true,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        // Output is truncated: 200 chars + "..." = 203 chars
        assert_eq!(result[0]["parts"][0]["functionResponse"]["response"]["content"].as_str().unwrap().len(), 203);
    }

    #[test]
    fn format_messages_empty_output_truncated() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResult(ToolResult {
                call_id: "call_empty".to_string(),
                output: "".to_string(),
                success: true,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["parts"][0]["functionResponse"]["response"]["content"].as_str().unwrap(), "(empty)");
    }

    #[test]
    fn build_url_with_base_url_trailing_slash() {
        let cfg = ProviderConfig {
            base_url: Some("https://api.example.com/".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_with_base_url_containing_trailing_slash_and_model() {
        let cfg = ProviderConfig {
            base_url: Some("https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro/".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn build_url_custom_base_without_models() {
        let cfg = ProviderConfig {
            base_url: Some("https://custom.api.com/v1".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://custom.api.com/v1/v1beta/models/gemini-2.0-flash:streamGenerateContent?key=test-key"
        );
    }

    #[test]
    fn new_with_whitespace_api_key() {
        let cfg = ProviderConfig {
            api_key: Some("  \n  ".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg);
        assert!(prov.is_err());
    }

    #[test]
    fn build_url_https_required() {
        let cfg = ProviderConfig {
            base_url: Some("http://insecure.com".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg);
        assert!(prov.is_err());
    }
}

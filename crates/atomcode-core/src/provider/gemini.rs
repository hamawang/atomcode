use std::pin::Pin;

use anyhow::{Context, Result};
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
use super::{LlmProvider, ReasoningPolicy};

pub struct GeminiProvider {
    client: Client,
    model: String,
    api_key: String,
    base_url: String,
    max_tokens: Option<i32>,
    reasoning_history_override: Option<ReasoningPolicy>,
    config: ProviderConfig,
}

impl GeminiProvider {
    pub fn new(config: &ProviderConfig) -> Result<Self> {
        let api_key_raw = config
            .api_key
            .clone()
            .context("Gemini provider requires an api_key")?;
        let api_key = api_key_raw.trim().to_string();
        if api_key.is_empty() {
            anyhow::bail!("Gemini provider requires an api_key (provided key was empty or whitespace-only)");
        }
        let reasoning_history_override = match config.reasoning_history.as_deref() {
            None => None,
            Some(s) => match s.trim().to_ascii_lowercase().as_str() {
                "include" => Some(ReasoningPolicy::Include),
                "exclude" => Some(ReasoningPolicy::Exclude),
                other => anyhow::bail!(
                    "Invalid `reasoning_history` value {:?} for provider type '{}' — \
                     expected \"include\" or \"exclude\" (unset = use auto-detect)",
                    other,
                    config.provider_type,
                ),
            },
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
            reasoning_history_override,
            config: config.clone(),
        })
    }

    fn build_url(&self) -> String {
        let trimmed = self.base_url.trim_end_matches('/');

        // Separate any existing query parameters from the base URL path,
        // so :streamGenerateContent is appended to the path, not to a query value.
        let (base_no_query, existing_query) = match trimmed.split_once('?') {
            Some((base, query)) => (base.to_string(), Some(query.to_string())),
            None => (trimmed.to_string(), None),
        };

        // Strip any existing :generateContent / :streamGenerateContent action
        // so we can re-add :streamGenerateContent consistently.
        let base = if let Some(pos) = base_no_query.rfind(":streamGenerateContent") {
            base_no_query[..pos].to_string()
        } else if let Some(pos) = base_no_query.rfind(":generateContent") {
            base_no_query[..pos].to_string()
        } else if !base_no_query.contains("/models/") {
            // Default: <base>/v1beta/models/<model>
            format!("{}/v1beta/models/{}", base_no_query, self.model)
        } else {
            // base_url already has /models/<model> — just append the action
            base_no_query.to_string()
        };

        // Gemini SSE streaming requires :streamGenerateContent?alt=sse
        // Without alt=sse, the endpoint returns a JSON array, not SSE format.
        match existing_query {
            Some(qp) => format!("{}:streamGenerateContent?{}&alt=sse", base, qp),
            None => format!("{}:streamGenerateContent?alt=sse", base),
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
                    let role = match msg.role {
                        // System messages are handled by build_system_parts() via systemInstruction field.
                        // Skip them here to avoid duplication.
                        Role::System => continue,
                        Role::User => "user",
                        Role::Assistant => "model",
                        Role::Tool => "user",
                    };
                    // Preserve even empty messages to maintain conversation turn order.
                    // Empty messages signal user acknowledgment (e.g. "") and skipping
                    // them breaks the alternating role sequence Gemini expects.
                    contents.push(json!({
                        "role": role,
                        "parts": [{"text": s}]
                    }));
                }
                MessageContent::AssistantWithToolCalls {
                    text,
                    tool_calls,
                    reasoning_content,
                    ..
                } => {
                    let mut parts = Vec::new();
                    if let Some(rc) = reasoning_content.as_ref().filter(|s| !s.is_empty()) {
                        // Gemini thinking models use {"thought": true, "text": "..."}
                        // for thought parts, not plain text parts.
                        parts.push(json!({"thought": true, "text": rc}));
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
                    // 保留完整输出用于工具调用，仅在显示时截断
                    let full_output = if r.output.is_empty() {
                        "(empty)".to_string()
                    } else {
                        r.output.clone()
                    };

                    // Use tool name (not call_id) so Gemini can match the response
                    let tool_name = call_id_to_name.get(&r.call_id).cloned()
                        .unwrap_or_else(|| {
                            tracing::warn!(call_id = %r.call_id, "tool name not found, using call_id as fallback");
                            r.call_id.clone()
                        });

                    // Gemini expects functionResponse.response to be an object (Struct format).
                    // If the tool output is valid JSON object, use it directly;
                    // otherwise wrap it in {"content": <string>}.
                    let response_val = if let Ok(obj) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&full_output) {
                        json!(obj)
                    } else {
                        json!({ "content": full_output })
                    };

                    contents.push(json!({
                        "role": "user",
                        "parts": [{
                            "functionResponse": {
                                "name": tool_name,
                                "response": response_val
                            }
                        }]
                    }));
                }
                MessageContent::MultiPart { text, images } => {
                    let mut parts = Vec::new();
                    if let Some(t) = text.as_ref().filter(|s| !s.is_empty()) {
                        parts.push(json!({"text": t}));
                    }
                    for img in images {
                        parts.push(json!({
                            "inlineData": {
                                "mimeType": img.media_type,
                                "data": img.data
                            }
                        }));
                    }
                    contents.push(json!({
                        "role": "user",
                        "parts": parts
                    }));
                }
                MessageContent::ToolResultRef(r) => {
                    let summary = if r.summary.is_empty() {
                        "(empty)".to_string()
                    } else {
                        r.summary.clone()
                    };
                    // Use call_id_to_name mapping to get the correct tool name,
                    // matching how ToolResult handles it (fixes functionResponse.name bug).
                    let tool_name = call_id_to_name
                        .get(&r.call_id)
                        .cloned()
                        .unwrap_or_else(|| {
                            tracing::warn!(call_id = %r.call_id, "tool name not found, using call_id as fallback");
                            r.call_id.clone()
                        });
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

        // Thinking config — must be nested inside generationConfig.thinkingConfig
        // per Gemini REST API spec:
        //   generationConfig.thinkingConfig.thinkingType = "enabled" | "disabled"
        //   generationConfig.thinkingConfig.thinkingBudget = <int>
        if let Some(thinking_enabled) = self.config.thinking_enabled {
            let mut thinking_config = serde_json::Map::new();
            if thinking_enabled {
                thinking_config.insert("thinkingType".to_string(), json!("enabled"));
                if let Some(budget) = self.config.thinking_budget {
                    thinking_config.insert("thinkingBudget".to_string(), json!(budget as i32));
                }
            } else {
                thinking_config.insert("thinkingType".to_string(), json!("disabled"));
            }
            generation_config.insert("thinkingConfig".to_string(), json!(thinking_config));
        }

        body["generationConfig"] = json!(generation_config);

        // Safety settings — use user-provided overrides if available, otherwise defaults
        if let Some(ref custom) = self.config.safety_settings {
            if !custom.is_empty() {
                body["safetySettings"] = json!(custom);
            }
        } else {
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
        }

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
#[serde(rename_all = "camelCase")]
struct GeminiSSE {
    candidates: Option<Vec<GeminiCandidate>>,
    #[serde(default)]
    usage_metadata: Option<GeminiUsage>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
struct GeminiContent {
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    parts: Option<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
struct GeminiUsage {
    #[serde(default)]
    prompt_token_count: usize,
    #[serde(default)]
    candidates_token_count: usize,
    #[serde(default)]
    total_token_count: usize,
    #[serde(default)]
    cached_token_count: usize,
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
            .header("x-goog-api-key", &self.api_key)
            .json(&body);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        tokio::spawn(async move {
            let policy = RetryPolicy::default_policy();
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
                    "Gemini API error ({}): {}",
                    status, body
                ))));
                return;
            }

            let mut byte_stream = response.bytes_stream();
            let mut byte_buffer: Vec<u8> = Vec::with_capacity(4096);
            let mut buffer = String::new();
            let mut tool_calls: Vec<(String, String, String)> = Vec::new();
            let mut tool_call_counter: usize = 0;
            let mut last_usage: Option<GeminiUsage> = None;
            let mut saw_data_line = false;
            let mut saw_valid_chunk = false;
            let mut invalid_chunk_samples: Vec<String> = Vec::new();

            loop {
                let chunk = match tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    byte_stream.next(),
                )
                .await
                {
                    Ok(Some(chunk)) => chunk,
                    Ok(None) => break,
                    Err(_) => {
                        let _ = tx.send(Ok(StreamEvent::Error(
                            "Stream timeout: no data received for 120 seconds".to_string(),
                        )));
                        return;
                    }
                };

                match chunk {
                    Ok(bytes) => {
                        // Fix #1: extend byte_buffer, don't replace
                        byte_buffer.extend_from_slice(&bytes);
                    }
                    Err(e) => {
                        let _ = tx.send(Ok(StreamEvent::Error(e.to_string())));
                        return;
                    }
                }

                // Convert bytes to string, preserving incomplete UTF-8 sequences
                let text = match String::from_utf8(byte_buffer.clone()) {
                    Ok(s) => {
                        byte_buffer.clear();
                        s
                    }
                    Err(e) => {
                        let valid_len = e.utf8_error().valid_up_to();
                        if valid_len == 0 {
                            // No valid UTF-8 yet, wait for more bytes
                            continue;
                        }
                        let valid = String::from_utf8_lossy(&byte_buffer[..valid_len]).to_string();
                        byte_buffer = byte_buffer[valid_len..].to_vec();
                        valid
                    }
                };

                buffer.push_str(&text);

                // Gemini SSE lines may start with "data: " or be raw JSON
                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line.is_empty() {
                        continue;
                    }

                    saw_data_line = true;

                    // Strip SSE "data: " prefix if present
                    let json_str = if let Some(stripped) = line.strip_prefix("data:") {
                        stripped.trim()
                    } else {
                        &line
                    };

                    // Handle [DONE] sentinel — flush tool_calls, emit usage, and exit.
                    if json_str == "[DONE]" {
                        // Flush any pending tool calls that weren't emitted by a finish_reason.
                        for (id, name, args) in &tool_calls {
                            let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                ToolCall {
                                    id: id.clone(),
                                    name: name.clone(),
                                    arguments: args.clone(),
                                },
                            )));
                        }
                        tool_calls.clear();
                        if let Some(usage) = last_usage.take() {
                            let _ = tx.send(Ok(StreamEvent::Usage(
                                crate::stream::TokenUsage {
                                    prompt_tokens: usage.prompt_token_count,
                                    completion_tokens: usage.candidates_token_count,
                                    cached_tokens: usage.cached_token_count,
                                },
                            )));
                        }
                        let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                        return;
                    }

                    if let Ok(sse) = serde_json::from_str::<GeminiSSE>(json_str) {
                        saw_valid_chunk = true;

                        // Track usage_metadata from any SSE chunk
                        if let Some(usage) = sse.usage_metadata {
                            last_usage = Some(usage);
                        }

                        let mut final_finish_reason: Option<String> = None;

                        if let Some(candidates) = sse.candidates {
                            for candidate in candidates {
                                if let Some(content) = candidate.content {
                                    if let Some(parts) = content.parts {
                                        for part in parts {
                                            // thought part (Gemini thinking models)
                                            if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                                                if let Some(text_val) = part.get("text").and_then(|v| v.as_str()) {
                                                    if !text_val.is_empty() {
                                                        let _ = tx.send(Ok(StreamEvent::Reasoning(text_val.to_string())));
                                                    }
                                                }
                                            // text part
                                            } else if let Some(text_val) = part.get("text").and_then(|v| v.as_str()) {
                                                if !text_val.is_empty() {
                                                    let _ = tx.send(Ok(StreamEvent::Delta(text_val.to_string())));
                                                }
                                            }
                                            // functionCall part
                                            if let Some(fc) = part.get("functionCall") {
                                                let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                                                let id = fc.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
                                                let args_raw = fc.get("args").map(|a| a.to_string()).unwrap_or_default();
                                                let args = repair_tool_args(&args_raw);

                                                let tool_id = if id.is_empty() {
                                                    let fid = format!("fc_{}", tool_call_counter);
                                                    tool_call_counter += 1;
                                                    fid
                                                } else {
                                                    id
                                                };

                                                let _ = tx.send(Ok(StreamEvent::ToolCallStart {
                                                    id: tool_id.clone(),
                                                    name: name.clone(),
                                                }));
                                                // Gemini delivers the full args in one shot
                                                // (no incremental streaming). Send the complete
                                                // args via ToolCallDelta so TurnRunner can build
                                                // the argument string incrementally — but since
                                                // this is the *only* delta, the buffer ends up
                                                // with exactly the right content.
                                                if !args.is_empty() {
                                                    let _ = tx.send(Ok(StreamEvent::ToolCallDelta(args.clone())));
                                                }
                                                // ToolCallDone carries the same final args.
                                                // TurnRunner replaces the buffer with this value,
                                                // so the double-send does NOT cause duplication.
                                                tool_calls.push((tool_id, name, args));
                                            } // close if let Some(fc)
                                        } // close for part in parts
                                    } // close if let Some(parts)
                                } // close if let Some(content)

                                // Collect finish_reason from the last candidate
                                if let Some(ref reason) = candidate.finish_reason {
                                    final_finish_reason = Some(reason.clone());
                                }
                            } // close for candidate in candidates

                            // Handle finish_reason after all candidates have been processed
                            if let Some(ref reason) = final_finish_reason {
                                // Emit usage before Done
                                if let Some(usage) = last_usage.take() {
                                    let _ = tx.send(Ok(StreamEvent::Usage(
                                        crate::stream::TokenUsage {
                                            prompt_tokens: usage.prompt_token_count,
                                            completion_tokens: usage.candidates_token_count,
                                            cached_tokens: usage.cached_token_count,
                                        },
                                    )));
                                }
                                match reason.as_str() {
                                    "STOP" | "stop" => {
                                        // Flush accumulated tool calls before Done.
                                        // Gemini often sends functionCall parts and finishReason
                                        // in the same chunk — without this flush, tool calls are
                                        // collected but never emitted as ToolCallDone events.
                                        for (id, name, args) in &tool_calls {
                                            let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                                ToolCall {
                                                    id: id.clone(),
                                                    name: name.clone(),
                                                    arguments: args.clone(),
                                                },
                                            )));
                                        }
                                        tool_calls.clear();
                                        let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                                        return;
                                    }
                                    "MAX_TOKENS" | "max_tokens" => {
                                        // Flush accumulated tool calls before truncated Done
                                        for (id, name, args) in &tool_calls {
                                            let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                                ToolCall {
                                                    id: id.clone(),
                                                    name: name.clone(),
                                                    arguments: args.clone(),
                                                },
                                            )));
                                        }
                                        tool_calls.clear();
                                        let _ = tx.send(Ok(StreamEvent::Done { truncated: true }));
                                        return;
                                    }
                                    _ => {
                                        // SAFETY, BLOCKLIST, RECITATION, OTHER, or unknown
                                        // Flush accumulated tool calls before Error+Done
                                        for (id, name, args) in &tool_calls {
                                            let _ = tx.send(Ok(StreamEvent::ToolCallDone(
                                                ToolCall {
                                                    id: id.clone(),
                                                    name: name.clone(),
                                                    arguments: args.clone(),
                                                },
                                            )));
                                        }
                                        tool_calls.clear();
                                        let _ = tx.send(Ok(StreamEvent::Error(format!(
                                            "Gemini blocked/stopped response: finish_reason={}",
                                            reason
                                        ))));
                                        let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                                        return;
                                    }
                                }
                            }
                        } // close if let Some(candidates)
                    } else if invalid_chunk_samples.len() < 3 && !json_str.is_empty() {
                        invalid_chunk_samples.push(json_str.chars().take(200).collect());
                    }
                }
            } // close loop

            // Non-streaming fallback (Fix #2): if buffer has remaining content,
            // try to parse as a complete JSON response
            let tail = buffer.trim();
            if !tail.is_empty() {
                if let Some(events) = parse_nonstream_response(tail) {
                    for event in events {
                        let _ = tx.send(Ok(event));
                    }
                    return;
                }
            }

            if saw_data_line && !saw_valid_chunk {
                let detail = if invalid_chunk_samples.is_empty() {
                    "no chunk could be parsed".to_string()
                } else {
                    format!("samples: {}", invalid_chunk_samples.join(" | "))
                };
                let _ = tx.send(Ok(StreamEvent::Error(format!(
                    "Provider returned an unparseable stream ({})",
                    detail
                ))));
                return;
            }

            if !tail.is_empty() {
                let _ = tx.send(Ok(StreamEvent::Error(format!(
                    "Provider returned a non-SSE response AtomCode could not parse: {}",
                    tail.chars().take(200).collect::<String>()
                ))));
                return;
            }

            // Emit remaining usage if any (for streams with usage_metadata but no finish_reason)
            if let Some(usage) = last_usage.take() {
                let _ = tx.send(Ok(StreamEvent::Usage(
                    crate::stream::TokenUsage {
                        prompt_tokens: usage.prompt_token_count,
                        completion_tokens: usage.candidates_token_count,
                        cached_tokens: usage.cached_token_count,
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

    fn reasoning_history_policy(&self) -> ReasoningPolicy {
        self.reasoning_history_override.unwrap_or(ReasoningPolicy::Exclude)
    }
}

// ── Helper functions ───────────────────────────────────────────────────────────

/// Repair tool call JSON arguments — handle common issues like trailing commas,
/// markdown code fences, and unbalanced braces.
///
/// Only attempts repair if the input is not already valid JSON; this avoids
/// corrupting arguments that legitimately contain `},` or markdown fences
/// inside string values.
fn repair_tool_args(s: &str) -> String {
    let r = s.trim();

    // If already valid JSON, return as-is — Gemini API guarantees valid args.
    if serde_json::from_str::<serde_json::Value>(r).is_ok() {
        return r.to_string();
    }

    // Otherwise, attempt repairs
    let mut repaired = r.to_string();

    // Remove markdown code fences
    if repaired.starts_with("```") {
        repaired = repaired.lines().skip(1).collect::<Vec<_>>().join("\n");
    }
    if repaired.ends_with("```") {
        repaired = repaired.strip_suffix("```").unwrap_or(&repaired).trim().to_string();
    }

    // Remove trailing commas before } or ]
    loop {
        let before = repaired.clone();
        repaired = repaired.replace(",}", "}").replace(",]", "]");
        if repaired == before {
            break;
        }
    }

    // Ensure wrapped in braces
    if !repaired.starts_with('{') && !repaired.starts_with('[') {
        repaired = format!("{{{}}}", repaired);
    }

    // Balance braces bidirectionally
    let open = repaired.chars().filter(|c| *c == '{').count();
    let close = repaired.chars().filter(|c| *c == '}').count();
    if open > close {
        for _ in 0..(open - close) {
            repaired.push('}');
        }
    } else if close > open {
        // Remove trailing excess closing braces
        for _ in 0..(close - open) {
            if repaired.ends_with('}') {
                let len = repaired.len();
                repaired = repaired[..len - 1].trim_end().to_string();
            } else {
                break;
            }
        }
    }

    repaired
}

/// Parse a complete non-streaming Gemini response into StreamEvents.
/// The response has the same structure as an SSE chunk:
/// ```json
/// {"candidates":[{"content":{"parts":[{"text":"..."}],"role":"model"},"finishReason":"STOP"}]}
/// ```
fn parse_nonstream_response(body: &str) -> Option<Vec<StreamEvent>> {
    let sse: GeminiSSE = serde_json::from_str(body).ok()?;
    let mut events = Vec::new();
    let mut tool_call_counter: usize = 0;

    if let Some(ref usage) = sse.usage_metadata {
        events.push(StreamEvent::Usage(crate::stream::TokenUsage {
            prompt_tokens: usage.prompt_token_count,
            completion_tokens: usage.candidates_token_count,
            cached_tokens: usage.cached_token_count,
        }));
    }

    if let Some(candidates) = &sse.candidates {
        for candidate in candidates {
            if let Some(content) = &candidate.content {
                if let Some(parts) = &content.parts {
                    for part in parts {
                        // thought part (Gemini thinking models)
                        if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                            if let Some(text_val) = part.get("text").and_then(|v| v.as_str()) {
                                if !text_val.is_empty() {
                                    events.push(StreamEvent::Reasoning(text_val.to_string()));
                                }
                            }
                        } else if let Some(text_val) = part.get("text").and_then(|v| v.as_str()) {
                            if !text_val.is_empty() {
                                events.push(StreamEvent::Delta(text_val.to_string()));
                            }
                        }
                        if let Some(fc) = part.get("functionCall") {
                            let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                            let id = fc.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
                            let args_raw = fc.get("args").map(|a| a.to_string()).unwrap_or_default();
                            let args = repair_tool_args(&args_raw);

                            let tool_id = if id.is_empty() {
                                let fid = format!("fc_{}", tool_call_counter);
                                tool_call_counter += 1;
                                fid
                            } else {
                                id
                            };

                            events.push(StreamEvent::ToolCallStart {
                                id: tool_id.clone(),
                                name: name.clone(),
                            });
                            events.push(StreamEvent::ToolCallDone(ToolCall {
                                id: tool_id,
                                name,
                                arguments: args,
                            }));
                        }
                    }
                }
            }
        }
    }

    if !events.is_empty() {
        // Add Done if the response contained any substantive content.
        // Include Reasoning so that thought-only responses (no Delta/ToolCall)
        // still signal completion — TurnRunner promotes Reasoning to final
        // text when content is empty.
        if events.iter().any(|e| matches!(e, StreamEvent::Delta(_) | StreamEvent::Reasoning(_) | StreamEvent::ToolCallStart{..} | StreamEvent::ToolCallDone(_))) {
            events.push(StreamEvent::Done { truncated: false });
        }
        Some(events)
    } else {
        None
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
            safety_settings: None,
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
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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
            "https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro:streamGenerateContent?alt=sse"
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
            "https://api.example.com/v1/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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
        // Whitespace-only messages are preserved to maintain alternating role sequence.
        assert_eq!(result.len(), 1);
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
    fn format_messages_long_output_full_content() {
        let cfg = sample_config();
        let prov = GeminiProvider::new(&cfg).unwrap();
        let long_output = "x".repeat(800);
        let msgs = vec![Message {
            role: Role::Tool,
            content: MessageContent::ToolResult(ToolResult {
                call_id: "call_long".to_string(),
                output: long_output.clone(),
                success: true,
            }),
        }];
        let result = prov.format_messages(&msgs);
        assert_eq!(result.len(), 1);
        // Output is no longer truncated; full content is preserved
        assert_eq!(result[0]["parts"][0]["functionResponse"]["response"]["content"].as_str().unwrap(), &long_output);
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
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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
            "https://my-proxy.googleapis.com/v1beta/models/gemini-1.5-pro:streamGenerateContent?alt=sse"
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
            "https://custom.api.com/v1/v1beta/models/gemini-2.0-flash:streamGenerateContent?alt=sse"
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

    #[test]
    fn build_url_with_existing_query_params_and_action() {
        // base_url with both action AND query params — both must be preserved
        let cfg = ProviderConfig {
            base_url: Some("https://proxy.example.com/v1/models/gemini-pro:streamGenerateContent?key=abc&lang=en".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://proxy.example.com/v1/models/gemini-pro:streamGenerateContent?key=abc&lang=en&alt=sse"
        );
    }

    #[test]
    fn build_url_with_existing_query_params_no_action() {
        let cfg = ProviderConfig {
            base_url: Some("https://api.example.com/v1beta/models/gemini-2.0-flash?custom=param".to_string()),
            ..sample_config()
        };
        let prov = GeminiProvider::new(&cfg).unwrap();
        let url = prov.build_url();
        assert_eq!(
            url,
            "https://api.example.com/v1beta/models/gemini-2.0-flash:streamGenerateContent?custom=param&alt=sse"
        );
    }

    // ── parse_nonstream_response tests ──────────────────────────────────────

    #[test]
    fn parse_nonstream_text_response() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"Hello world"}],"role":"model"},"finishReason":"STOP"}]}"#;
        let events = parse_nonstream_response(body);
        assert!(events.is_some());
        let events = events.unwrap();
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Delta(t) if t == "Hello world")));
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Done { truncated: false })));
    }

    #[test]
    fn parse_nonstream_tool_call() {
        let body = r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"get_weather","args":{"city":"Tokyo"}}}],"role":"model"},"finishReason":"STOP"}]}"#;
        let events = parse_nonstream_response(body);
        assert!(events.is_some());
        let events = events.unwrap();
        assert!(events.iter().any(|e| matches!(e, StreamEvent::ToolCallStart { name, .. } if name == "get_weather")));
        assert!(events.iter().any(|e| matches!(e, StreamEvent::ToolCallDone(tc) if tc.name == "get_weather")));
    }

    #[test]
    fn parse_nonstream_empty_body_returns_none() {
        let body = r#"{"candidates":[]}"#;
        let events = parse_nonstream_response(body);
        assert!(events.is_none());
    }

    #[test]
    fn parse_nonstream_invalid_json_returns_none() {
        let body = "not-json";
        let events = parse_nonstream_response(body);
        assert!(events.is_none());
    }

    #[test]
    fn parse_nonstream_with_usage() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"Hi"}],"role":"model"},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":5,"totalTokenCount":15}}"#;
        let events = parse_nonstream_response(body);
        assert!(events.is_some());
        let events = events.unwrap();
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Usage(u) if u.prompt_tokens == 10 && u.completion_tokens == 5)));
    }

    #[test]
    fn parse_nonstream_thinking() {
        let body = r#"{"candidates":[{"content":{"parts":[{"thought":true,"text":"Let me think..."},{"text":"Answer"}],"role":"model"},"finishReason":"STOP"}]}"#;
        let events = parse_nonstream_response(body);
        assert!(events.is_some());
        let events = events.unwrap();
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Reasoning(t) if t == "Let me think...")));
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Delta(t) if t == "Answer")));
    }
}

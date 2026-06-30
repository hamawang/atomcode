use std::collections::BTreeMap;
use std::pin::Pin;

use anyhow::{Context, Result};
use async_trait::async_trait;
use futures::Stream;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::config::provider::ProviderConfig;
use crate::conversation::message::{Message, MessageContent, Role};
use crate::stream::{StreamEvent, TokenUsage};
use crate::tool::{ToolCall, ToolDef};

use super::{LlmProvider, ReasoningPolicy, build_http_client, extract_error_message, format_http_error};

type HmacSha256 = Hmac<Sha256>;

const CHAT_API_BASE: &str = "https://snap-access.cn-north-4.myhuaweicloud.com/api/v2";

pub static CODEARTS_DEFAULT_MODELS: &[(&str, &str)] = &[
    ("GLM-5.1", "GLM-5.1"),
    ("Glm-5-internal", "GLM-5"),
    ("deepseek-v3.2", "DeepSeek V3.2"),
];

const CODEARTS_HIDDEN_MODELS: &[&str] = &[
    "Glm-4.7-internal",
];

fn codearts_model_display_name(id: &str) -> String {
    match id {
        "GLM-4.7-SFT-Harmony" => "GLM-4.7-ArkTS-SPARK".to_string(),
        other => other.to_string(),
    }
}

pub fn load_codearts_models_from_kernel_jsonc() -> Option<Vec<crate::provider::codearts::CodeArtsModelInfo>> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let path = std::path::PathBuf::from(&home)
        .join(".codeartsdoer/kernel.jsonc");
    if !path.exists() { return None; }
    let content = std::fs::read_to_string(&path).ok()?;
    let json_str: String = content.lines()
        .filter(|l| !l.trim().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let data: serde_json::Value = serde_json::from_str(&json_str).ok()?;
    let models_obj = data.get("provider")
        .and_then(|p| p.get("inferhub-provider"))
        .and_then(|p| p.get("models"))
        .and_then(|m| m.as_object())?;
    let mut models = Vec::new();
    for (id, _val) in models_obj {
        if CODEARTS_HIDDEN_MODELS.contains(&id.as_str()) { continue; }
        models.push(CodeArtsModelInfo {
            id: id.clone(),
            name: codearts_model_display_name(id),
        });
    }
    if models.is_empty() { None } else { Some(models) }
}

pub struct CodeArtsModelInfo {
    pub id: String,
    pub name: String,
}

pub struct CodeArtsProvider {
    client: reqwest::Client,
    access_key_id: String,
    secret_access_key: String,
    security_token: String,
    expires_at: String,
    model: String,
    chat_id: String,
    session_id: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CodeArtsCredential {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub security_token: String,
    pub expires_at: String,
    #[serde(default)]
    pub domain_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn sign_hmac_sha256(key: &[u8], data: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key length");
    mac.update(data);
    hex::encode(mac.finalize().into_bytes())
}

fn build_canonical_request(
    method: &str,
    uri: &str,
    query: &str,
    headers: &BTreeMap<String, String>,
    payload_hash: &str,
) -> String {
    let signed_headers: Vec<String> = headers.keys().cloned().collect();
    let signed_headers_str = signed_headers.join(";");
    let header_lines: Vec<String> = headers
        .iter()
        .map(|(k, v)| format!("{}:{}", k.to_lowercase(), v))
        .collect();
    vec![
        method.to_string(),
        uri.to_string(),
        query.to_string(),
        header_lines.join("\n"),
        String::new(),
        signed_headers_str,
        payload_hash.to_string(),
    ]
    .join("\n")
}

fn sign_request_huawei(
    ak: &str,
    sk: &str,
    security_token: &str,
    method: &str,
    url_str: &str,
    body: &[u8],
    extra_headers: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let url = url::Url::parse(url_str).expect("invalid URL");
    let host = url.host_str().unwrap_or("");
    let uri = url.path();
    let signing_uri = if !uri.ends_with('/') {
        format!("{}/", uri)
    } else {
        uri.to_string()
    };
    let query = url.query().unwrap_or("");

    let now = chrono::Utc::now();
    let date_stamp = now.format("%Y%m%dT%H%M%SZ").to_string();

    let payload_hash = sha256_hex(body);

    let mut headers = BTreeMap::new();
    headers.insert("host".to_string(), host.to_string());
    headers.insert("x-sdk-date".to_string(), date_stamp.clone());
    headers.insert("x-sdk-content-sha256".to_string(), payload_hash.clone());
    headers.insert("x-security-token".to_string(), security_token.to_string());
    for (k, v) in extra_headers {
        headers.insert(k.clone(), v.clone());
    }

    let signed_headers: Vec<String> = headers.keys().cloned().collect();
    let signed_headers_str = signed_headers.join(";");

    let canonical_request = build_canonical_request(method, &signing_uri, query, &headers, &payload_hash);
    let canonical_hash = sha256_hex(canonical_request.as_bytes());

    let string_to_sign = format!("SDK-HMAC-SHA256\n{}\n{}", date_stamp, canonical_hash);

    let signature = sign_hmac_sha256(sk.as_bytes(), string_to_sign.as_bytes());

    let auth_header = format!(
        "SDK-HMAC-SHA256 Access={},SignedHeaders={},Signature={}",
        ak, signed_headers_str, signature
    );

    headers.insert("Authorization".to_string(), auth_header);
    headers
}

impl CodeArtsProvider {
    pub fn new(config: &ProviderConfig) -> Result<Self> {
        let credential_json = config.api_key.as_deref().unwrap_or("");
        let cred: CodeArtsCredential = serde_json::from_str(credential_json)
            .with_context(|| "CodeArts provider requires a valid credential JSON as api_key. Use /connect codearts to login.")?;

        Ok(Self {
            client: build_http_client(config.user_agent.as_deref(), config.skip_tls_verify),
            access_key_id: cred.access_key_id,
            secret_access_key: cred.secret_access_key,
            security_token: cred.security_token,
            expires_at: cred.expires_at,
            model: config.model.clone(),
            chat_id: uuid::Uuid::new_v4().to_string().replace("-", ""),
            session_id: uuid::Uuid::new_v4().to_string().replace("-", ""),
        })
    }

    pub fn default_model() -> &'static str {
        CODEARTS_DEFAULT_MODELS[0].0
    }

    pub fn available_models() -> Vec<CodeArtsModelInfo> {
        load_codearts_models_from_kernel_jsonc()
            .unwrap_or_else(|| {
                CODEARTS_DEFAULT_MODELS
                    .iter()
                    .map(|(id, name)| CodeArtsModelInfo {
                        id: id.to_string(),
                        name: name.to_string(),
                    })
                    .collect()
            })
    }

    fn format_messages(messages: &[Message]) -> Vec<serde_json::Value> {
        messages
            .iter()
            .filter_map(|m| {
                match &m.content {
                    MessageContent::Text(s) => {
                        let role = match m.role {
                            Role::System => "system",
                            Role::User => "user",
                            Role::Assistant => "assistant",
                            Role::Tool => return None,
                        };
                        if s.trim().is_empty() {
                            return None;
                        }
                        Some(json!({"role": role, "content": s}))
                    }
                    MessageContent::AssistantWithToolCalls {
                        text,
                        tool_calls,
                        reasoning_content,
                        thinking_blocks: _,
                    } => {
                        if tool_calls.is_empty() {
                            let t = text.as_deref().unwrap_or("");
                            if t.is_empty() {
                                return None;
                            }
                            let mut obj = json!({"role": "assistant", "content": t});
                            if let Some(rc) = reasoning_content {
                                if !rc.is_empty() {
                                    obj["reasoning_content"] = json!(rc);
                                }
                            }
                            return Some(obj);
                        }
                        let mut msg = json!({"role": "assistant"});
                        msg["content"] = json!(text.as_deref().unwrap_or(""));
                        if let Some(rc) = reasoning_content {
                            if !rc.is_empty() {
                                msg["reasoning_content"] = json!(rc);
                            }
                        }
                        msg["tool_calls"] = json!(tool_calls
                            .iter()
                            .map(|tc| {
                                json!({
                                    "id": tc.id,
                                    "type": "function",
                                    "function": {
                                        "name": tc.name,
                                        "arguments": tc.arguments,
                                    }
                                })
                            })
                            .collect::<Vec<_>>());
                        Some(msg)
                    }
                    MessageContent::MultiPart { text, images: _ } => {
                        let content = text.as_deref().unwrap_or("");
                        if content.is_empty() {
                            return None;
                        }
                        Some(json!({"role": "user", "content": content}))
                    }
                    MessageContent::ToolResult(r) => {
                        if r.call_id.is_empty() {
                            return None;
                        }
                        Some(json!({
                            "role": "tool",
                            "tool_call_id": r.call_id,
                            "content": r.output,
                        }))
                    }
                    MessageContent::ToolResultRef(r) => {
                        if r.call_id.is_empty() {
                            return None;
                        }
                        Some(json!({
                            "role": "tool",
                            "tool_call_id": r.call_id,
                            "content": r.summary,
                        }))
                    }
                }
            })
            .collect()
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CodeArtsExtraFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    include: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<String>,
}

#[derive(Deserialize)]
struct ChatChunk {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
    usage: Option<ChunkUsage>,
}

#[derive(Deserialize)]
struct ChunkUsage {
    prompt_tokens: Option<usize>,
    completion_tokens: Option<usize>,
}

#[derive(Deserialize)]
struct ChunkChoice {
    delta: ChunkDelta,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChunkDelta {
    content: Option<String>,
    reasoning_content: Option<String>,
    tool_calls: Option<Vec<DeltaToolCall>>,
}

#[derive(Deserialize)]
struct DeltaToolCall {
    index: Option<usize>,
    id: Option<String>,
    function: Option<DeltaFunction>,
}

#[derive(Deserialize)]
struct DeltaFunction {
    name: Option<String>,
    arguments: Option<String>,
}

#[async_trait]
impl LlmProvider for CodeArtsProvider {
    fn chat_stream(
        &self,
        messages: &[Message],
        tools: Option<&[ToolDef]>,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
        let url = format!("{}/chat/completions", CHAT_API_BASE.trim_end_matches('/'));

        let mut body = json!({
            "model": self.model,
            "messages": Self::format_messages(messages),
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": 32000,
        });

        if let Some(tool_defs) = tools {
            if !tool_defs.is_empty() {
                body["tools"] = json!(tool_defs
                    .iter()
                    .map(|td| json!({
                        "type": "function",
                        "function": {
                            "name": td.name,
                            "description": td.description,
                            "parameters": td.parameters,
                        }
                    }))
                    .collect::<Vec<_>>());
            }
        }

        let extra = CodeArtsExtraFields {
            include: Some(vec!["reasoning.encrypted_content".to_string()]),
            reasoning_summary: Some("auto".to_string()),
            prompt_cache_key: Some(self.session_id.clone()),
        };
        if let Ok(extra_val) = serde_json::to_value(&extra) {
            if let Some(obj) = extra_val.as_object() {
                for (k, v) in obj {
                    body[k] = v.clone();
                }
            }
        }

        let ak = self.access_key_id.clone();
        let sk = self.secret_access_key.clone();
        let st = self.security_token.clone();
        let chat_id = self.chat_id.clone();
        let session_id = self.session_id.clone();
        let client = self.client.clone();
        let model_label = self.model.clone();

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        tokio::spawn(async move {
            let body_bytes = match serde_json::to_vec(&body) {
                Ok(b) => b,
                Err(e) => {
                    let _ = tx.send(Ok(StreamEvent::Error(format!("Failed to serialize body: {e}"))));
                    return;
                }
            };

            let mut extra_headers = BTreeMap::new();
            extra_headers.insert("content-type".to_string(), "application/json".to_string());
            let signed = sign_request_huawei(&ak, &sk, &st, "POST", &url, &body_bytes, &extra_headers);

            let mut req = client
                .post(&url)
                .body(body_bytes);

            for (k, v) in &signed {
                if k == "content-type" { continue; }
                req = req.header(k.as_str(), v.as_str());
            }
            req = req.header("Chat-Id", chat_id.as_str());
            req = req.header("Session-Id", session_id.as_str());
            req = req.header("lang", "en");

            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Ok(StreamEvent::Error(format!("Request failed: {e}"))));
                    return;
                }
            };

            let status = resp.status();
            if !status.is_success() {
                let body_text = resp.text().await.unwrap_or_default();
                let msg = extract_error_message(&body_text);
                let _ = tx.send(Ok(StreamEvent::Error(format_http_error(status, &url, &msg))));
                return;
            }

            let byte_stream = resp.bytes_stream();
            use futures::StreamExt;

            let mut tool_call_buffers: std::collections::HashMap<usize, (String, String, String)> = std::collections::HashMap::new();
            let mut buffer = String::new();
            let mut stream = byte_stream;
            let mut saw_data = false;

            while let Some(chunk_result) = stream.next().await {
                let chunk = match chunk_result {
                    Ok(c) => c,
                    Err(e) => {
                        if saw_data {
                            let _ = tx.send(Ok(StreamEvent::Error(format!("Stream error: {e}"))));
                        } else {
                            let _ = tx.send(Ok(StreamEvent::Error(format!("Connection lost: {e}"))));
                        }
                        break;
                    }
                };

                buffer.push_str(&String::from_utf8_lossy(&chunk));

                while let Some(pos) = buffer.find("\n\n") {
                    let event_text = buffer[..pos].to_string();
                    buffer = buffer[pos + 2..].to_string();

                    for line in event_text.lines() {
                        if let Some(data) = line.strip_prefix("data: ") {
                            let data = data.trim();
                            if data == "[DONE]" {
                                for (_idx, (id, name, args)) in tool_call_buffers.drain() {
                                    let _ = tx.send(Ok(StreamEvent::ToolCallDone(ToolCall {
                                        id,
                                        name,
                                        arguments: args,
                                    })));
                                }
                                let _ = tx.send(Ok(StreamEvent::Done { truncated: false }));
                                return;
                            }

                            saw_data = true;
                            let chunk: ChatChunk = match serde_json::from_str(data) {
                                Ok(c) => c,
                                Err(_) => continue,
                            };

                            if let Some(usage) = &chunk.usage {
                                let _ = tx.send(Ok(StreamEvent::Usage(TokenUsage {
                                    prompt_tokens: usage.prompt_tokens.unwrap_or(0),
                                    completion_tokens: usage.completion_tokens.unwrap_or(0),
                                    cached_tokens: 0,
                                })));
                            }

                            for choice in &chunk.choices {
                                if let Some(content) = &choice.delta.content {
                                    if !content.is_empty() {
                                        let _ = tx.send(Ok(StreamEvent::Delta(content.clone())));
                                    }
                                }
                                if let Some(rc) = &choice.delta.reasoning_content {
                                    if !rc.is_empty() {
                                        let _ = tx.send(Ok(StreamEvent::Reasoning(rc.clone())));
                                    }
                                }
                                if let Some(tcs) = &choice.delta.tool_calls {
                                    for tc in tcs {
                                        let idx = tc.index.unwrap_or(0);
                                        let entry = tool_call_buffers.entry(idx).or_insert_with(|| (String::new(), String::new(), String::new()));
                                        if let Some(id) = &tc.id {
                                            entry.0 = id.clone();
                                        }
                                        if let Some(func) = &tc.function {
                                            if let Some(name) = &func.name {
                                                if !name.is_empty() {
                                                    entry.1 = name.clone();
                                                }
                                            }
                                            if let Some(args) = &func.arguments {
                                                entry.2.push_str(args);
                                                let _ = tx.send(Ok(StreamEvent::ToolCallDelta(args.clone())));
                                            }
                                        }
                                        if !entry.0.is_empty() && !entry.1.is_empty() {
                                            let _ = tx.send(Ok(StreamEvent::ToolCallStart {
                                                id: entry.0.clone(),
                                                name: entry.1.clone(),
                                            }));
                                        }
                                    }
                                }

                                if let Some(fr) = &choice.finish_reason {
                                    if fr == "stop" || fr == "length" {
                                        for (_idx, (id, name, args)) in tool_call_buffers.drain() {
                                            let _ = tx.send(Ok(StreamEvent::ToolCallDone(ToolCall {
                                                id,
                                                name,
                                                arguments: args,
                                            })));
                                        }
                                        let truncated = fr == "length";
                                        let _ = tx.send(Ok(StreamEvent::Done { truncated }));
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if !saw_data {
                let _ = tx.send(Ok(StreamEvent::Error(format!("Empty response from CodeArts (model: {model_label})"))));
            }
        });

        Ok(Box::pin(tokio_stream::wrappers::UnboundedReceiverStream::new(rx)))
    }

    fn model_name(&self) -> &str {
        &self.model
    }

    fn availability_error(&self) -> Option<&str> {
        if self.access_key_id.is_empty() || self.secret_access_key.is_empty() || self.security_token.is_empty() {
            return Some("CodeArts credentials not configured — use /connect codearts to login");
        }
        if !self.expires_at.is_empty() {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&self.expires_at) {
                if dt < chrono::Utc::now() {
                    return Some("CodeArts credentials expired — use /connect codearts to re-login");
                }
            }
        }
        None
    }

    fn reasoning_history_policy(&self) -> ReasoningPolicy {
        let m = self.model.to_ascii_lowercase();
        if m.contains("deepseek-reasoner") || m.contains("deepseek-r1") {
            ReasoningPolicy::Exclude
        } else if m.contains("deepseek-v4") {
            ReasoningPolicy::Include
        } else {
            ReasoningPolicy::Exclude
        }
    }

    fn set_session_id(&self, _session_id: &str) {
    }
}

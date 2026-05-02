use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

// Like Java: @Data + @JsonProperty — JSON-RPC 2.0 request DTO (id, method, optional params)
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    // Like Java: String — "2.0" literal per JSON-RPC spec
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    // Like Java: Optional<JsonNode> — params are optional, skipped during serialization if None
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

// Like Java: @Data — JSON-RPC 2.0 notification DTO (no id field, fire-and-forget)
#[derive(Debug, Serialize, Deserialize)]
pub struct Notification {
    pub jsonrpc: String,
    pub method: String,
    // Like Java: Optional<JsonNode> — notification params, skipped during serialization if None
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

// Like Java: byte[] toMessageFrame(byte[] body) — prepends Content-Length header for LSP framing
pub fn encode(body: &[u8]) -> Vec<u8> {
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut msg = header.into_bytes();
    msg.extend_from_slice(body);
    msg
}

// Like Java: CompletableFuture<JsonNode> readMessage(BufferedReader) — parses LSP header + body from stream
pub async fn read_message<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> anyhow::Result<Value> {
    let mut content_length: usize = 0;
    // Like Java: new StringBuilder() — reusable line buffer, cleared each iteration
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            anyhow::bail!("EOF while reading LSP header");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        // Like Java: line.startsWith("Content-Length:") → parse remainder — extract header value
        if let Some(len_str) = trimmed.strip_prefix("Content-Length:") {
            content_length = len_str.trim().parse()?;
        }
    }
    if content_length == 0 {
        anyhow::bail!("No Content-Length in LSP message");
    }
    // Like Java: new byte[contentLength] — pre-allocate exact-size buffer to read full message body
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).await?;
    // Like Java: ObjectMapper.readValue(body, JsonNode.class) — Jackson deserialization from byte array
    Ok(serde_json::from_slice(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_format() {
        let body = b"{\"jsonrpc\":\"2.0\"}";
        let encoded = encode(body);
        let expected = format!(
            "Content-Length: {}\r\n\r\n{}",
            body.len(),
            "{\"jsonrpc\":\"2.0\"}"
        );
        assert_eq!(encoded, expected.as_bytes());
    }

    #[tokio::test]
    async fn read_message_parses() {
        let body = b"{\"jsonrpc\":\"2.0\",\"id\":1}";
        let raw = format!(
            "Content-Length: {}\r\n\r\n{}",
            body.len(),
            std::str::from_utf8(body).unwrap()
        );
        let cursor = std::io::Cursor::new(raw.into_bytes());
        let mut reader = BufReader::new(cursor);
        let msg = read_message(&mut reader).await.unwrap();
        assert_eq!(msg["jsonrpc"], "2.0");
        assert_eq!(msg["id"], 1);
    }

    #[tokio::test]
    async fn read_message_eof_error() {
        let cursor = std::io::Cursor::new(Vec::<u8>::new());
        let mut reader = BufReader::new(cursor);
        let result = read_message(&mut reader).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("EOF"));
    }
}

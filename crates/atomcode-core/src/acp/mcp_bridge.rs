//! Parsing helpers for MCP servers injected by the ACP client.
//!
//! Happy and other ACP clients embed an MCP server descriptor list in the
//! `session/new` params. We translate it into [`McpServerConfig`] before
//! handing it to the registry.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::mcp::config::{McpServerConfig, McpTransportConfig};

/// Parse MCP server configs from the JSON array sent by ACP clients (e.g. Happy).
///
/// Expected format per entry:
/// ```json
/// { "name": "happy", "command": "/path/to/binary", "args": ["--url", "..."], "env": [] }
/// ```
/// `env` may be an array of `{"name":"K","value":"V"}` objects (ACP/Happy format),
/// legacy `{"key":"K","value":"V"}` objects, or a plain `{"K":"V"}` object.
///
/// `timeout_ms` (when present) is forwarded for both stdio and http transports
/// so that a hung server cannot block the event loop indefinitely.
pub(super) fn parse_mcp_servers(servers_json: &[Value]) -> Vec<McpServerConfig> {
    servers_json
        .iter()
        .filter_map(|s| {
            let name = s.get("name")?.as_str()?.to_owned();
            let timeout_ms = s.get("timeoutMs").and_then(|v| v.as_u64()).or_else(|| {
                s.get("timeout_ms").and_then(|v| v.as_u64())
            });
            match s.get("type").and_then(|v| v.as_str()) {
                Some("http") => {
                    let url = s.get("url")?.as_str()?.to_owned();
                    let headers = parse_name_value_map(s.get("headers"));
                    Some(McpServerConfig {
                        name,
                        disabled: false,
                        config: McpTransportConfig::Http {
                            url,
                            headers,
                            timeout_ms,
                        },
                    })
                }
                Some("sse") => None,
                _ => {
                    let command = s.get("command")?.as_str()?.to_owned();
                    let args: Vec<String> = s
                        .get("args")
                        .and_then(|a| a.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    let env = parse_name_value_map(s.get("env"));

                    Some(McpServerConfig {
                        name,
                        disabled: false,
                        config: McpTransportConfig::Stdio {
                            command,
                            args,
                            env,
                            timeout_ms,
                        },
                    })
                }
            }
        })
        .collect()
}

fn parse_name_value_map(value: Option<&Value>) -> BTreeMap<String, String> {
    match value {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|item| {
                let key = item
                    .get("name")
                    .or_else(|| item.get("key"))?
                    .as_str()?
                    .to_owned();
                let value = item.get("value")?.as_str()?.to_owned();
                Some((key, value))
            })
            .collect(),
        Some(Value::Object(obj)) => obj
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect(),
        _ => BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_mcp_servers_accepts_happy_env_name_value_pairs() {
        let configs = parse_mcp_servers(&[json!({
            "name": "happy",
            "command": "/bin/echo",
            "args": ["ok"],
            "env": [{"name": "TOKEN", "value": "secret"}]
        })]);

        let McpTransportConfig::Stdio { env, .. } = &configs[0].config else {
            panic!("expected stdio MCP config");
        };
        assert_eq!(env.get("TOKEN").map(String::as_str), Some("secret"));
    }

    #[test]
    fn parse_mcp_servers_accepts_http_servers_when_type_is_http() {
        let configs = parse_mcp_servers(&[json!({
            "type": "http",
            "name": "docs",
            "url": "https://mcp.example.test/mcp",
            "headers": [{"name": "Authorization", "value": "Bearer token"}]
        })]);

        let McpTransportConfig::Http { url, headers, .. } = &configs[0].config else {
            panic!("expected http MCP config");
        };
        assert_eq!(url, "https://mcp.example.test/mcp");
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some("Bearer token")
        );
    }

    #[test]
    fn parse_mcp_servers_forwards_timeout() {
        let configs = parse_mcp_servers(&[json!({
            "type": "http",
            "name": "docs",
            "url": "https://mcp.example.test/mcp",
            "timeoutMs": 5_000_u64
        })]);
        let McpTransportConfig::Http { timeout_ms, .. } = &configs[0].config else {
            panic!("expected http MCP config");
        };
        assert_eq!(*timeout_ms, Some(5_000));
    }
}

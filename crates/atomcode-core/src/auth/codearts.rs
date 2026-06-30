use anyhow::Result;
use std::collections::HashMap;

use super::write_auth_file_secure;

const CODEARTS_AUTH_DIR_NAME: &str = "codearts";

pub fn codearts_auth_dir() -> std::path::PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    std::path::PathBuf::from(home).join(".atomcode").join(CODEARTS_AUTH_DIR_NAME)
}

pub fn codearts_credential_path() -> std::path::PathBuf {
    codearts_auth_dir().join("credential.json")
}

pub fn save_codearts_credential(credential_json: &str) -> Result<()> {
    let dir = codearts_auth_dir();
    std::fs::create_dir_all(&dir)?;
    let path = codearts_credential_path();
    write_auth_file_secure(&path, credential_json)?;
    Ok(())
}

pub fn load_codearts_credential() -> Option<String> {
    let path = codearts_credential_path();
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(&path).ok()?;
    let cred: serde_json::Value = serde_json::from_str(&content).ok()?;

    if let Some(expires_at) = cred.get("expires_at").and_then(|e| e.as_str()) {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(expires_at) {
            if dt < chrono::Utc::now() {
                return None;
            }
        }
    }

    Some(content)
}

pub fn is_codearts_logged_in() -> bool {
    load_codearts_credential().is_some()
}

pub fn logout_codearts() -> Result<()> {
    let path = codearts_credential_path();
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

fn open_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
    }
    Ok(())
}

fn parse_http_request(request: &str) -> (String, String, String) {
    let mut lines = request.lines();
    let request_line = lines.next().unwrap_or("");
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    let method = parts.first().map(|s| s.to_string()).unwrap_or_default();
    let path = parts.get(1).map(|s| s.to_string()).unwrap_or_default();

    let body = if let Some(idx) = request.find("\r\n\r\n") {
        request[idx + 4..].to_string()
    } else {
        String::new()
    };

    (method, path, body)
}

fn parse_params(input: &str) -> HashMap<String, String> {
    input
        .split('&')
        .filter_map(|pair| {
            let mut kv = pair.splitn(2, '=');
            let k = kv.next()?.to_string();
            let v = urlencoding::decode(kv.next().unwrap_or(""))
                .ok()?
                .to_string();
            Some((k, v))
        })
        .collect()
}

fn base64_decode(input: &str) -> Result<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|e| anyhow::anyhow!("Base64 decode error: {}", e))
}

pub async fn run_codearts_login() -> Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let ticket_id = uuid::Uuid::new_v4().to_string();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let callback_url = format!("http://127.0.0.1:{}/authentication", port);

    let redirect_url = format!(
        "https://devcloud.cn-north-4.huaweicloud.com/doer/redirect?IdeaType=jetbrains&auth_callback_url={}&plugin-name=snap_jetbrains&plugin-version=26.3.3&ticket_id={}",
        urlencoding::encode(&callback_url),
        urlencoding::encode(&ticket_id)
    );

    let login_url = format!(
        "https://auth.huaweicloud.com/authui/login.html?service={}",
        urlencoding::encode(&redirect_url)
    );

    open_browser(&login_url)?;

    let access_token = loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = vec![0u8; 65536];
        let n = stream.read(&mut buf).await?;
        let request = String::from_utf8_lossy(&buf[..n]).to_string();

        let (method, path, body) = parse_http_request(&request);

        let params = if method == "POST" && !body.is_empty() {
            parse_params(&body)
        } else {
            path.split('?').nth(1).map(parse_params).unwrap_or_default()
        };

        let req_path = path.split('?').next().unwrap_or("");
        if req_path != "/authentication" && !req_path.starts_with("/authentication") {
            let response = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            continue;
        }

        if method == "OPTIONS" {
            let response = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Requested-With\r\nAccess-Control-Max-Age: 86400\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;
            continue;
        }

        let secret = params.get("secret").cloned();

        let token = params.get("token").cloned()
            .or_else(|| params.get("access_token").cloned())
            .or_else(|| params.get("accessToken").cloned())
            .or_else(|| params.get("authCode").cloned());

        let _refresh = params.get("refresh_token").cloned()
            .or_else(|| params.get("refreshToken").cloned());

        if let Some(at) = token {
            let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Requested-With\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;
            break at;
        }

        let fingerprint = params.get("fingerprint").cloned();
        if let Some(fp) = fingerprint {
            if let Ok(decoded) = base64_decode(&fp) {
                if let Ok(fp_url) = String::from_utf8(decoded) {
                    let fp_params: HashMap<String, String> = fp_url.split('?')
                        .nth(1)
                        .map(parse_params)
                        .unwrap_or_default();

                    if let Some(at) = fp_params.get("token").cloned()
                        .or_else(|| fp_params.get("access_token").cloned())
                        .or_else(|| fp_params.get("accessToken").cloned())
                        .or_else(|| fp_params.get("authCode").cloned())
                    {
                        let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Requested-With\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.flush().await;
                        break at;
                    }
                }
            }
        }

        if let Some(s) = secret {
            let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Requested-With\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;

            let client = reqwest::Client::new();
            let cloudide_url = format!(
                "https://snap-access.cn-north-4.myhuaweicloud.com/snap-manager/v1/login/ticket?ticket_id={}&secret={}",
                urlencoding::encode(&ticket_id),
                urlencoding::encode(&s)
            );

            let mut attempts = 0;
            let max_attempts = 120;

            loop {
                if attempts >= max_attempts {
                    return Err(anyhow::anyhow!("CodeArts login timed out"));
                }

                if attempts > 0 {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                attempts += 1;

                let resp = match client.get(&cloudide_url)
                    .header("Content-Type", "application/json;charset=UTF-8")
                    .header("plugin-name", "snap_jetbrains")
                    .header("plugin-version", "26.3.3")
                    .send().await
                {
                    Ok(r) => r,
                    Err(_) => continue,
                };

                let body_text = match resp.text().await {
                    Ok(t) => t,
                    Err(_) => continue,
                };

                let data: serde_json::Value = match serde_json::from_str(&body_text) {
                    Ok(d) => d,
                    Err(_) => continue,
                };

                if let Some(cred) = data.get("credential") {
                    let access = cred.get("access").and_then(|v| v.as_str()).unwrap_or("");
                    let secret_key = cred.get("secret").and_then(|v| v.as_str()).unwrap_or("");
                    let security_token = cred.get("securitytoken").and_then(|v| v.as_str())
                        .or_else(|| cred.get("securityToken").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    let expires_at = cred.get("expires_at").and_then(|v| v.as_str())
                        .or_else(|| cred.get("expiresAt").and_then(|v| v.as_str()))
                        .unwrap_or("");

                    if !access.is_empty() && !security_token.is_empty() {
                        let token_data = serde_json::json!({
                            "access_key_id": access,
                            "secret_access_key": secret_key,
                            "security_token": security_token,
                            "expires_at": expires_at,
                            "domain_id": data.get("domain_id").and_then(|v| v.as_str()).unwrap_or(""),
                            "user_id": data.get("user_id").and_then(|v| v.as_str()).unwrap_or(""),
                            "user_name": data.get("user_name").and_then(|v| v.as_str()).unwrap_or(""),
                        });
                        return Ok(serde_json::to_string(&token_data).unwrap_or_default());
                    }
                }

                if let Some(result) = data.get("result") {
                    if let Some(ak) = result.get("accessKeyId").and_then(|v| v.as_str()) {
                        let sk = result.get("secretAccessKey").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let st = result.get("securityToken").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let expires = result.get("expiration").or_else(|| result.get("expiresAt")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let token_data = serde_json::json!({
                            "access_key_id": ak,
                            "secret_access_key": sk,
                            "security_token": st,
                            "expires_at": expires,
                        });
                        return Ok(serde_json::to_string(&token_data).unwrap_or_default());
                    }
                }
            }
        }

        let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Requested-With\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.flush().await;
    };

    Ok(access_token)
}

use atomcode_capabilities::provider::{RequestSigner, SignedAuth};
use std::collections::BTreeMap;

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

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

pub struct CodeArtsSigner {
    access_key_id: String,
    secret_access_key: String,
    security_token: String,
}

impl CodeArtsSigner {
    pub fn new(credential_json: &str) -> Self {
        let cred: serde_json::Value = serde_json::from_str(credential_json).unwrap_or_default();
        Self {
            access_key_id: cred.get("access_key_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            secret_access_key: cred.get("secret_access_key").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            security_token: cred.get("security_token").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }
    }
}

impl RequestSigner for CodeArtsSigner {
    fn sign(&self, body: &[u8]) -> SignedAuth {
        let base_url = "https://snap-access.cn-north-4.myhuaweicloud.com/api/v2/chat/completions";
        let url = url::Url::parse(base_url).unwrap_or_else(|_| url::Url::parse("https://localhost/").unwrap());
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
        let payload_hash_for_header = payload_hash.clone();

        let mut headers = BTreeMap::new();
        headers.insert("host".to_string(), host.to_string());
        headers.insert("x-sdk-date".to_string(), date_stamp.clone());
        headers.insert("x-sdk-content-sha256".to_string(), payload_hash.clone());
        headers.insert("x-security-token".to_string(), self.security_token.clone());
        headers.insert("content-type".to_string(), "application/json".to_string());

        let signed_headers: Vec<String> = headers.keys().cloned().collect();
        let signed_headers_str = signed_headers.join(";");

        let header_lines: Vec<String> = headers
            .iter()
            .map(|(k, v)| format!("{}:{}", k.to_lowercase(), v))
            .collect();

        let canonical_request = vec![
            "POST".to_string(),
            signing_uri,
            query.to_string(),
            header_lines.join("\n"),
            String::new(),
            signed_headers_str.clone(),
            payload_hash,
        ]
        .join("\n");

        let canonical_hash = sha256_hex(canonical_request.as_bytes());
        let string_to_sign = format!("SDK-HMAC-SHA256\n{}\n{}", date_stamp, canonical_hash);
        let signature = sign_hmac_sha256(self.secret_access_key.as_bytes(), string_to_sign.as_bytes());

        let auth_header = format!(
            "SDK-HMAC-SHA256 Access={},SignedHeaders={},Signature={}",
            self.access_key_id, signed_headers_str, signature
        );

        let mut extra_headers = Vec::new();
        extra_headers.push(("Authorization".to_string(), auth_header));
        extra_headers.push(("host".to_string(), host.to_string()));
        extra_headers.push(("x-sdk-date".to_string(), date_stamp));
        extra_headers.push(("x-sdk-content-sha256".to_string(), payload_hash_for_header));
        extra_headers.push(("x-security-token".to_string(), self.security_token.clone()));

        SignedAuth {
            bearer: None,
            headers: extra_headers,
        }
    }
}

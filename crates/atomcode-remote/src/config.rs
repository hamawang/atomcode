use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub auth: AuthConfig,
    pub sessions: SessionsConfig,
    pub security: SecurityConfig,
    pub database: DatabaseConfig,
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub workers: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    pub enabled: bool,
    pub jwt_secret: String,
    pub token_expiry_hours: u64,
    pub refresh_token_expiry_days: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionsConfig {
    pub max_sessions: usize,
    pub spawn_mode: SpawnMode,
    pub timeout_minutes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SpawnMode {
    SameDir,
    Worktree,
    Session,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    pub cors_origins: Vec<String>,
    pub rate_limit: u32,
    pub ssl_enabled: bool,
    pub ssl_cert_path: Option<String>,
    pub ssl_key_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    pub path: String,
    pub max_connections: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    pub level: String,
    pub file: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig {
                host: "0.0.0.0".to_string(),
                port: 13456,
                workers: 4,
            },
            auth: AuthConfig {
                enabled: true,
                jwt_secret: "change-me-in-production".to_string(),
                token_expiry_hours: 24,
                refresh_token_expiry_days: 7,
            },
            sessions: SessionsConfig {
                max_sessions: 32,
                spawn_mode: SpawnMode::SameDir,
                timeout_minutes: 30,
            },
            security: SecurityConfig {
                cors_origins: vec!["http://localhost:3000".to_string()],
                rate_limit: 100,
                ssl_enabled: false,
                ssl_cert_path: None,
                ssl_key_path: None,
            },
            database: DatabaseConfig {
                path: "~/.atomcode/remote.db".to_string(),
                max_connections: 10,
            },
            logging: LoggingConfig {
                level: "info".to_string(),
                file: None,
            },
        }
    }
}

impl Config {
    pub fn load(path: Option<&str>) -> Result<Self> {
        match path {
            Some(path) => {
                let content = std::fs::read_to_string(Path::new(path))?;
                let config: Config = toml::from_str(&content)?;
                Ok(config)
            }
            None => Ok(Config::default()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_load_default_config() {
        let config = Config::default();
        assert_eq!(config.server.host, "0.0.0.0");
        assert_eq!(config.server.port, 13456);
        assert_eq!(config.auth.token_expiry_hours, 24);
    }

    #[test]
    fn test_load_from_file() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        writeln!(
            file,
            r#"
[server]
host = "127.0.0.1"
port = 8080
workers = 4

[auth]
enabled = true
jwt_secret = "test-secret"
token_expiry_hours = 48
refresh_token_expiry_days = 7

[sessions]
max_sessions = 32
spawn_mode = "SameDir"
timeout_minutes = 30

[security]
cors_origins = ["http://localhost:3000"]
rate_limit = 100
ssl_enabled = false

[database]
path = ":memory:"
max_connections = 10

[logging]
level = "info"
"#
        )?;

        let config = Config::load(Some(file.path().to_str().unwrap()))?;
        assert_eq!(config.server.host, "127.0.0.1");
        assert_eq!(config.server.port, 8080);
        assert_eq!(config.auth.token_expiry_hours, 48);

        Ok(())
    }
}

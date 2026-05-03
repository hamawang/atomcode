use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::auth::jwt;
use crate::auth::password;
use crate::config::Config;
use crate::db::DatabasePool;
use crate::error::AppError;

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub success: bool,
    pub data: LoginData,
}

#[derive(Debug, Serialize)]
pub struct LoginData {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub user: UserInfo,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub role: String,
}

pub async fn login(
    State((db, config)): State<(Arc<DatabasePool>, Arc<Config>)>,
    Json(request): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, AppError> {
    let conn = db.get()?;

    // Find user by username
    let user = conn.query_row(
        "SELECT id, username, password_hash, role FROM users WHERE username = ?1 AND is_active = 1",
        [&request.username],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    ).map_err(|_| AppError::AuthError("Invalid credentials".to_string()))?;

    // Verify password
    if !password::verify_password(&request.password, &user.2)? {
        return Err(AppError::AuthError("Invalid credentials".to_string()));
    }

    // Load JWT secret from config
    let secret = &config.auth.jwt_secret;

    // Validate secret is not default
    if secret == "change-me-in-production" {
        tracing::warn!("JWT secret is using default value. Please configure jwt_secret in config.");
        return Err(AppError::InternalError(anyhow::anyhow!(
            "JWT secret not configured. Please set jwt_secret in config"
        )));
    }

    // Generate tokens with different expiry
    let access_token = jwt::generate_access_token_with_expiry(&user.0, &user.3, secret, config.auth.token_expiry_hours as i64)?;
    let refresh_token = jwt::generate_refresh_token(&user.0, &user.3, secret)?;

    // Update last login
    conn.execute(
        "UPDATE users SET last_login = datetime('now') WHERE id = ?1",
        [&user.0],
    )?;

    Ok(Json(LoginResponse {
        success: true,
        data: LoginData {
            access_token,
            refresh_token,
            expires_in: config.auth.token_expiry_hours * 3600,
            user: UserInfo {
                id: user.0,
                username: user.1,
                role: user.3,
            },
        },
    }))
}

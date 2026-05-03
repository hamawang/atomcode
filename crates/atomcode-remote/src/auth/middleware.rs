use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use std::sync::Arc;

use crate::auth::jwt;
use crate::config::Config;

/// Authentication middleware
/// Validates JWT token from Authorization header
pub async fn auth_middleware(
    axum::extract::State(config): axum::extract::State<Arc<Config>>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    // Get token from Authorization header
    let token = request
        .headers()
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)?;

    // Validate token
    let claims = jwt::validate_token(token, &config.auth.jwt_secret)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    // Add user_id to request extensions
    let mut request = request;
    request.extensions_mut().insert(claims.sub);

    Ok(next.run(request).await)
}

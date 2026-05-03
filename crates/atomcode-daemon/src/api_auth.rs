use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};

use atomcode_core::auth;

use crate::{api_config::cleanup_expired_sessions, json_error, AppState, LoginSessionEntry};

// Like Java enum: represents the outcome of polling an OAuth login session
pub(crate) enum LoginPollStep {
    Pending,
    Authorized(auth::UserInfo), // Like Java enum variant with payload (like sealed class in Java 17+)
}

// Like Java private enum: internal poll result (never exposed via API)
enum BlockingLoginPollStep {
    Pending(LoginSessionEntry),
    Authorized(auth::UserInfo),
}

// ============================================================================
// Response DTOs — Like Java Spring @ResponseBody JSON POJOs
// ============================================================================

// Like Java Lombok @Data: auto-generates Debug, Serialize
#[derive(Debug, Serialize)]
struct AuthStatusResponse {
    logged_in: bool,
    auth_path: String,
    user: Option<auth::UserInfo>,
    token: Option<TokenInfo>,
}

#[derive(Debug, Serialize)]
struct TokenInfo {
    token_type: String,
    expires_in: Option<i64>,
    created_at: i64,
    has_refresh_token: bool,
}

#[derive(Debug, Serialize)]
struct LoginStartResponse {
    login_id: String,
    url: String,
    expires_in_seconds: u64,
}

#[derive(Debug, Serialize)]
struct LoginPollResponse {
    status: String,
    user: Option<auth::UserInfo>, // Like Java Optional<UserInfo> — null when pending
}

#[derive(Debug, Deserialize)]
pub(crate) struct LoginStartRequest {
    #[serde(default = "default_true")]
    open_browser: bool,
}

fn default_true() -> bool {
    true
}

// ============================================================================
// Handlers — Like Java Spring @RestController authentication endpoints
// ============================================================================

// Like Java: Spring @GetMapping("/auth/status") — returns login state
/// GET /auth/status - Returns whether the user is signed in.
pub(crate) async fn auth_status() -> impl IntoResponse {
    let auth_path = auth::auth_file_path();
    let auth_path_str = auth_path.to_string_lossy().to_string();

    match auth::get_stored_auth() {
        Some(info) => {
            let has_refresh = info.refresh_token.is_some();
            Json(AuthStatusResponse {
                logged_in: true,
                auth_path: auth_path_str,
                user: Some(info.user),
                token: Some(TokenInfo {
                    token_type: info.token_type,
                    expires_in: info.expires_in,
                    created_at: info.created_at,
                    has_refresh_token: has_refresh,
                }),
            })
            .into_response()
        }
        None => Json(AuthStatusResponse {
            logged_in: false,
            auth_path: auth_path_str,
            user: None,
            token: None,
        })
        .into_response(),
    }
}

// Like Java: Spring @PostMapping("/auth/login/start") — initiates OAuth flow
/// POST /auth/login/start - Starts OAuth login and returns URL + login_id.
pub(crate) async fn auth_login_start(
    State(state): State<AppState>,
    Json(req): Json<LoginStartRequest>,
) -> impl IntoResponse {
    // Clean up expired sessions first
    cleanup_expired_sessions(&state.login_sessions).await; // Like Java: await CompletableFuture

    // Like Java: ExecutorService.submit(Callable) — auth::start_login() blocks on HTTP
    let start_result =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(auth::LoginSession, String)> {
            let session = auth::start_login()?;
            let url = session.url().to_string();
            if req.open_browser {
                session.open_browser_best_effort();
            }
            Ok((session, url))
        })
        .await; // Like Java: await the Future result // Like Java: await the Future from ExecutorService.submit

    let (session, url) = match start_result {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to start login: {:#}", e),
            )
            .into_response()
        }
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Login task failed: {:#}", e),
            )
            .into_response()
        }
    };

    let login_id = uuid::Uuid::new_v4().to_string();
    let entry = LoginSessionEntry {
        session,
        created_at: std::time::Instant::now(),
    };

    // Like Java synchronized: write lock on the HashMap of login sessions
    state
        .login_sessions
        .write()
        .await // Like Java: await CompletableFuture from the RwLock
        .insert(login_id.clone(), entry);

    Json(LoginStartResponse {
        login_id,
        url,
        expires_in_seconds: 600,
    })
    .into_response()
}

// Like Java: Spring @PostMapping("/auth/login/:login_id/poll") — checks OAuth completion
/// POST /auth/login/:login_id/poll - Polls one OAuth login session.
pub(crate) async fn auth_login_poll(
    State(state): State<AppState>,
    Path(login_id): Path<String>,
) -> impl IntoResponse {
    match poll_login_session(&state, &login_id).await {
        Ok(LoginPollStep::Pending) => Json(LoginPollResponse {
            status: "pending".to_string(),
            user: None,
        })
        .into_response(),
        Ok(LoginPollStep::Authorized(user)) => Json(LoginPollResponse {
            status: "authorized".to_string(),
            user: Some(user),
        })
        .into_response(),
        Err((status, message)) => json_error(status, message).into_response(),
    }
}

// Like Java: Spring @DeleteMapping("/auth/login/:login_id") — cancels in-flight OAuth
/// DELETE /auth/login/:login_id - Cancels and removes an in-flight login session.
pub(crate) async fn auth_login_cancel(
    State(state): State<AppState>,
    Path(login_id): Path<String>,
) -> impl IntoResponse {
    let removed = state.login_sessions.write().await.remove(&login_id);
    if removed.is_some() {
        Json(serde_json::json!({"success": true})).into_response()
    } else {
        json_error(StatusCode::NOT_FOUND, "Login session not found").into_response()
    }
}

// Like Java: Spring @PostMapping("/auth/logout") — clears stored auth
/// POST /auth/logout - Logs out (removes stored auth).
pub(crate) async fn auth_logout() -> impl IntoResponse {
    match auth::logout() {
        Ok(()) => {
            // Return auth status after logout
            let auth_path = auth::auth_file_path();
            Json(AuthStatusResponse {
                logged_in: false,
                auth_path: auth_path.to_string_lossy().to_string(),
                user: None,
                token: None,
            })
            .into_response()
        }
        Err(e) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Logout failed: {:#}", e),
        )
        .into_response(),
    }
}

// Like Java: package-private utility — polls an OAuth session (blocking HTTP on spawn_blocking)
// Returns Result<LoginPollStep, (StatusCode, String)> = checked exception with HTTP-aware error
pub(crate) async fn poll_login_session(
    state: &AppState,
    login_id: &str,
) -> Result<LoginPollStep, (StatusCode, String)> {
    cleanup_expired_sessions(&state.login_sessions).await;

    let entry = {
        let mut sessions = state.login_sessions.write().await;
        let entry = sessions.remove(login_id).ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                "Login session not found or expired".to_string(),
            )
        })?;
        if entry.created_at.elapsed().as_secs() >= 600 {
            return Err((StatusCode::NOT_FOUND, "Login session expired".to_string()));
        }
        entry
    };

    // Like Java: ExecutorService.submit(Callable) — poll_once() does blocking HTTP
    let poll_result =
        tokio::task::spawn_blocking(move || -> anyhow::Result<BlockingLoginPollStep> {
            // Like Java switch expression (exhaustive match on PollOutcome)
            match entry.session.poll_once()? { // Like Java: throw on error
                auth::PollOutcome::Pending => Ok(BlockingLoginPollStep::Pending(entry)),
                auth::PollOutcome::Authorized => {
                    let auth_info = entry.session.finish(None)?;
                    auth::save_auth(&auth_info)?;
                    Ok(BlockingLoginPollStep::Authorized(auth_info.user))
                }
            }
        })
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Login task failed: {:#}", e),
            )
        })?;

    match poll_result {
        Ok(BlockingLoginPollStep::Pending(entry)) => {
            state
                .login_sessions
                .write()
                .await
                .insert(login_id.to_string(), entry);
            Ok(LoginPollStep::Pending)
        }
        Ok(BlockingLoginPollStep::Authorized(user)) => Ok(LoginPollStep::Authorized(user)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Login poll error: {:#}", e),
        )),
    }
}

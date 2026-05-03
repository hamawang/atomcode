use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::config::Config;
use crate::db::DatabasePool;
use crate::error::AppError;

#[derive(Debug, Deserialize)]
pub struct CreateSessionRequest {
    pub name: Option<String>,
    pub working_dir: Option<String>,
    pub spawn_mode: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SessionResponse {
    pub success: bool,
    pub data: SessionData,
}

#[derive(Debug, Serialize)]
pub struct SessionData {
    pub id: String,
    pub name: String,
    pub status: String,
    pub working_dir: String,
    pub created_at: String,
}

pub async fn list_sessions(
    State((db, _config)): State<(Arc<DatabasePool>, Arc<Config>)>,
    axum::Extension(user_id): axum::Extension<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let conn = db.get()?;

    let mut stmt = conn.prepare(
        "SELECT id, name, status, working_dir, created_at FROM remote_sessions WHERE user_id = ?1 ORDER BY last_activity DESC"
    )?;

    let sessions = stmt.query_map([], |row| {
        Ok(serde_json::json!({
            "id": row.get::<_, String>(0)?,
            "name": row.get::<_, String>(1)?,
            "status": row.get::<_, String>(2)?,
            "working_dir": row.get::<_, String>(3)?,
            "created_at": row.get::<_, String>(4)?,
        }))
    })?;

    let sessions: Vec<serde_json::Value> = sessions.collect::<Result<Vec<_>, _>>()?;

    Ok(Json(serde_json::json!({
        "success": true,
        "data": sessions
    })))
}

pub async fn create_session(
    State((db, _config)): State<(Arc<DatabasePool>, Arc<Config>)>,
    axum::Extension(user_id): axum::Extension<String>,
    Json(request): Json<CreateSessionRequest>,
) -> Result<Json<SessionResponse>, AppError> {
    let conn = db.get()?;
    let session_id = Uuid::new_v4().to_string();

    let name = request.name.unwrap_or_else(|| "New Session".to_string());
    let working_dir = request.working_dir.unwrap_or_else(|| ".".to_string());
    let spawn_mode = request.spawn_mode.unwrap_or_else(|| "same-dir".to_string());

    conn.execute(
        "INSERT INTO remote_sessions (id, name, user_id, working_dir, spawn_mode) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![session_id, name, user_id, working_dir, spawn_mode],
    )?;

    Ok(Json(SessionResponse {
        success: true,
        data: SessionData {
            id: session_id,
            name,
            status: "active".to_string(),
            working_dir,
            created_at: chrono::Utc::now().to_rfc3339(),
        },
    }))
}

pub async fn get_session(
    Path(id): Path<String>,
    State((db, _config)): State<(Arc<DatabasePool>, Arc<Config>)>,
    axum::Extension(user_id): axum::Extension<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let conn = db.get()?;

    let session = conn.query_row(
        "SELECT id, name, status, working_dir, created_at FROM remote_sessions WHERE id = ?1 AND user_id = ?2",
        rusqlite::params![id, user_id],
        |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "status": row.get::<_, String>(2)?,
                "working_dir": row.get::<_, String>(3)?,
                "created_at": row.get::<_, String>(4)?,
            }))
        },
    ).map_err(|_| AppError::NotFound("Session not found".to_string()))?;

    Ok(Json(serde_json::json!({
        "success": true,
        "data": session
    })))
}

pub async fn delete_session(
    Path(id): Path<String>,
    State((db, _config)): State<(Arc<DatabasePool>, Arc<Config>)>,
    axum::Extension(user_id): axum::Extension<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let conn = db.get()?;

    let rows_affected = conn.execute(
        "DELETE FROM remote_sessions WHERE id = ?1 AND user_id = ?2",
        rusqlite::params![id, user_id],
    )?;

    if rows_affected == 0 {
        return Err(AppError::NotFound("Session not found".to_string()));
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Session deleted successfully"
    })))
}

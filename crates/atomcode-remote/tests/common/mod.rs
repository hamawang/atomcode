use anyhow::Result;
use axum::Router;
use axum::routing::{get, post};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

use atomcode_remote::config::Config;
use atomcode_remote::db::DatabasePool;

pub async fn create_test_app() -> Result<Router> {
    let db = Arc::new(DatabasePool::new(":memory:")?);
    let config = Arc::new(Config::default());

    let app = Router::new()
        .route("/auth/login", post(atomcode_remote::api::auth::login))
        .route(
            "/sessions",
            get(atomcode_remote::api::sessions::list_sessions),
        )
        .route(
            "/sessions",
            post(atomcode_remote::api::sessions::create_session),
        )
        .route(
            "/sessions/:id",
            get(atomcode_remote::api::sessions::get_session),
        )
        .route(
            "/sessions/:id",
            axum::routing::delete(atomcode_remote::api::sessions::delete_session),
        )
        .route("/health", get(|| async { "OK" }))
        .with_state((db, config))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any));

    Ok(app)
}

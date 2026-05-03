use anyhow::Result;
use axum::Router;
use axum::middleware;
use axum::routing::{get, post};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

use atomcode_remote::auth;
use atomcode_remote::config::Config;
use atomcode_remote::db::DatabasePool;

pub async fn create_test_app() -> Result<Router> {
    let db = Arc::new(DatabasePool::new(":memory:")?);
    let config = Arc::new(Config::default());

    // Public routes
    let public_routes = Router::new()
        .route("/auth/login", post(atomcode_remote::api::auth::login))
        .route("/health", get(|| async { "OK" }));

    // Protected routes with auth middleware
    let protected_routes = Router::new()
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
        .layer(middleware::from_fn_with_state(
            config.clone(),
            auth::middleware::auth_middleware,
        ));

    let app = Router::new()
        .merge(public_routes)
        .merge(protected_routes)
        .with_state((db, config))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any));

    Ok(app)
}

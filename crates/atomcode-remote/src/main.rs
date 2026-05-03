use anyhow::Result;
use axum::Router;
use axum::http::Method;
use axum::middleware;
use axum::routing::{get, post};
use clap::Parser;
use std::sync::Arc;
use tower_http::cors::{CorsLayer, AllowOrigin};
use tracing::info;

mod config;
mod auth;
mod db;
mod api;
mod ws;
mod session;
mod error;

use config::Config;
use db::DatabasePool;

#[derive(Parser)]
#[command(name = "atomcode-remote")]
#[command(about = "AtomCode Remote Control Server")]
struct Cli {
    #[arg(short, long)]
    config: Option<String>,

    #[arg(long, default_value = "0.0.0.0")]
    host: String,

    #[arg(short, long, default_value = "13456")]
    port: u16,

    #[arg(short, long)]
    verbose: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(if cli.verbose {
                    tracing::Level::DEBUG.into()
                } else {
                    tracing::Level::INFO.into()
                }),
        )
        .init();

    info!("Starting AtomCode Remote Control Server");

    let config = Config::load(cli.config.as_deref())?;

    // Validate JWT secret is configured
    if config.auth.jwt_secret == "change-me-in-production" {
        tracing::warn!("JWT secret is using default value. Please configure jwt_secret in config.");
    }

    // Initialize database
    let db = Arc::new(DatabasePool::new(&config.database.path)?);
    let config = Arc::new(config);

    // Configure CORS (restricted)
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            config.security.cors_origins.iter().filter_map(|s| s.parse().ok()).collect::<Vec<_>>()
        ))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
        ])
        .allow_headers([
            axum::http::header::AUTHORIZATION,
            axum::http::header::CONTENT_TYPE,
        ])
        .max_age(std::time::Duration::from_secs(3600));

    // Build public routes (no auth required)
    let public_routes = Router::new()
        .route("/auth/login", post(api::auth::login))
        .route("/health", get(|| async { "OK" }));

    // Build protected routes (auth required)
    let protected_routes = Router::new()
        .route("/sessions", get(api::sessions::list_sessions))
        .route("/sessions", post(api::sessions::create_session))
        .route("/sessions/:id", get(api::sessions::get_session))
        .route("/sessions/:id", axum::routing::delete(api::sessions::delete_session))
        .layer(middleware::from_fn_with_state(
            config.clone(),
            auth::middleware::auth_middleware,
        ));

    // Build WebSocket route (auth handled in handler)
    let ws_routes = Router::new()
        .route("/ws/connect", get(ws::handler::ws_handler));

    // Combine all routes
    let app = Router::new()
        .merge(public_routes)
        .merge(protected_routes)
        .merge(ws_routes)
        .with_state((db, config.clone()))
        .layer(cors);

    let addr = format!("{}:{}", config.server.host, config.server.port);
    info!("Server listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

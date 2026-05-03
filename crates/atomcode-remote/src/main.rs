use anyhow::Result;
use axum::Router;
use axum::routing::{get, post};
use clap::Parser;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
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

    // Initialize database
    let db = Arc::new(DatabasePool::new(&config.database.path)?);

    // Build router
    let app = Router::new()
        // Auth routes
        .route("/auth/login", post(api::auth::login))
        // Session routes
        .route("/sessions", get(api::sessions::list_sessions))
        .route("/sessions", post(api::sessions::create_session))
        .route("/sessions/:id", get(api::sessions::get_session))
        .route("/sessions/:id", axum::routing::delete(api::sessions::delete_session))
        // WebSocket route
        .route("/ws/connect", get(ws::handler::ws_handler))
        // Health check
        .route("/health", get(|| async { "OK" }))
        .with_state(db)
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any));

    let addr = format!("{}:{}", cli.host, cli.port);
    info!("Server listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

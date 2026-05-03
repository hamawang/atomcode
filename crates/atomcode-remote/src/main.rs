use anyhow::Result;
use clap::Parser;
use tracing::info;

mod config;
mod auth;
mod db;
mod api;
mod ws;
mod session;
mod error;

use config::Config;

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
    let addr = format!("{}:{}", cli.host, cli.port);

    info!("Server listening on {}", addr);

    // TODO: Start server
    Ok(())
}

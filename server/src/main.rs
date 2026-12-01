use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tether_server::{admin, config::Config};

#[derive(Parser)]
#[command(version, about = "The Tether server")]
struct Cli {
    /// The settings file.
    #[arg(long, default_value = "tether.toml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server.
    Serve,
    /// Manage accounts and sign-ups.
    Admin {
        #[command(subcommand)]
        action: admin::Action,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let cli = Cli::parse();
    let config = Config::load(&cli.config)?;
    match cli.command {
        Command::Serve => {
            let listener = tokio::net::TcpListener::bind(config.listen).await?;
            tracing::info!("listening on {}", config.listen);
            let state = tether_server::state(config)?;
            tether_server::serve(state, listener).await
        }
        Command::Admin { action } => {
            let state = tether_server::state(config)?;
            admin::run(&state.db, &state.blob_dir(), action)
        }
    }
}

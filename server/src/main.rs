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

/// Until someone wants the server to stop. In a container it's the first
/// process, for which Linux ignores these unless they're asked for: it would
/// go on until it's killed in the middle of something.
async fn stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let (Ok(mut terminate), Ok(mut interrupt)) =
            (signal(SignalKind::terminate()), signal(SignalKind::interrupt()))
        {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
            return tracing::info!("stopping");
        }
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let config = Config::load(&cli.config)?;
    match cli.command {
        Command::Serve => {
            let listener = tokio::net::TcpListener::bind(config.listen).await?;
            tracing::info!("listening on {}", config.listen);
            let state = tether_server::state(config)?;
            tether_server::serve_until(state, listener, stop()).await
        }
        Command::Admin { action } => {
            let state = tether_server::state(config)?;
            admin::run(&state.db, &state.blob_dir(), action)
        }
    }
}

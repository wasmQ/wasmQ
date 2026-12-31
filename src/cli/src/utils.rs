use std::env::home_dir;
use std::path::PathBuf;

use anyhow::{Context, Result};
use tokio::signal;
use tracing::debug;

/// Directory where wasmq keeps its data
pub fn wasmq_home() -> Result<PathBuf> {
    let home = home_dir().context("Failed to get home directory")?;

    Ok(home.join(".wasmq"))
}

/// Waits for a shutdown signal (Ctrl+C or termination signal on Unix).
pub async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            debug!("Received Ctrl+C Signal");
        },
        _ = terminate => {
            debug!("Received termination signal");
        },
    }
}

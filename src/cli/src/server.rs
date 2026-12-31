mod api;
mod state;

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use tokio::net::TcpListener;
use wasmq_repository::TaskRepository;

use wasmq_config::Config;

use crate::process::hub::Hub;
use crate::server::api::routes;
use crate::server::state::Services;
use crate::utils::shutdown_signal;

const ADDRESS: &str = "0.0.0.0:6283";

pub async fn bind() -> Result<TcpListener> {
    TcpListener::bind(ADDRESS)
        .await
        .with_context(|| format!("Failed to listen on {ADDRESS}"))
}

pub async fn run_server(
    listener: TcpListener,
    config: Arc<Config>,
    hub: Arc<Hub>,
    repo: Arc<TaskRepository>,
) -> Result<()> {
    let services = Arc::new(Services::new(hub, repo));
    let app = Router::new().merge(routes(services));

    println!("Server listening. {}", config.hub.api_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

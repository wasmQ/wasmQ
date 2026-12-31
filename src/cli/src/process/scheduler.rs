use std::path::Path;

use anyhow::Result;

use wasmq_ipc::client::StorageClient;
use wasmq_ipc::transport::{Server, listen};
use wasmq_scheduler::Scheduler;

pub async fn run(socket_dir: &Path) -> Result<()> {
    let scheduler = Scheduler::new(StorageClient::new(socket_dir)?);
    let incoming = listen(socket_dir, Server::Scheduler)?;

    scheduler.run(incoming).await
}

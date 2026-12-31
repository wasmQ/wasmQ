use std::path::{Path, PathBuf};

use anyhow::Result;

use wasmq_ipc::transport::{Server, listen};
use wasmq_storage::Storage;

pub async fn run(socket_dir: &Path, home: PathBuf) -> Result<()> {
    let storage = Storage::new(home).await?;
    let incoming = listen(socket_dir, Server::Storage)?;

    storage.run(incoming).await
}

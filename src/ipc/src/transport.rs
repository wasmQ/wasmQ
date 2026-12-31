use std::fs::{create_dir_all, remove_file};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use tokio::net::UnixListener;
use tokio_stream::wrappers::UnixListenerStream;
use tonic::transport::{Channel, Endpoint};

/// How long a call may take to respond. Doesn't limit how long a stream stays open.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Components which expose a gRPC service
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Server {
    Storage,
    Scheduler,
}

impl Server {
    fn socket_path(self, base_path: &Path) -> PathBuf {
        base_path.join(match self {
            Server::Storage => "storage.sock",
            Server::Scheduler => "scheduler.sock",
        })
    }
}

/// Binds the socket for `server`, replacing the one left by a previous run.
///
/// Clients take a bound socket as a sign of readiness, so call this once the
/// component is able to handle requests.
pub fn listen(base_path: &Path, server: Server) -> Result<UnixListenerStream> {
    create_dir_all(base_path)?;

    let socket_path = server.socket_path(base_path);

    if socket_path.exists() {
        remove_file(&socket_path)?;
    }

    Ok(UnixListenerStream::new(UnixListener::bind(socket_path)?))
}

/// Creates a channel to `server`. It connects on first use, and again after the
/// connection is lost.
pub(crate) fn connect(base_path: &Path, server: Server) -> Result<Channel> {
    let socket_path = server.socket_path(base_path);
    let endpoint = Endpoint::from_shared(format!("unix://{}", socket_path.display()))?;

    Ok(endpoint.timeout(REQUEST_TIMEOUT).connect_lazy())
}

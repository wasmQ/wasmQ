use std::path::Path;

use wasmq_config::{Config, transport::TransportConfig};

/// Directory where components bind their sockets
pub fn socket_dir(config: &Config) -> &Path {
    match &config.transport {
        TransportConfig::UnixSocket { base_path } => base_path,
    }
}

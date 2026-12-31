//! wasmq's Inter Process Communication
//!
//! gRPC contracts between wasmq's components, served over Unix sockets.
//!
//! Storage and the Scheduler are servers. The Hub and Executors are only
//! clients, so they don't listen on anything.

pub mod client;
mod convert;
pub mod transport;

/// Types generated from `proto/wasmq/v1`
pub mod proto {
    tonic::include_proto!("wasmq.v1");
}

/// A Maximum Message Size of 10MB
pub const MAX_MESSAGE_SIZE: usize = 10_000_000;

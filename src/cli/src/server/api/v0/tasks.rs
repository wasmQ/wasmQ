mod create;
mod details;
mod retrieve;

use axum::extract::DefaultBodyLimit;
use axum::routing::{Router, get, post};

/// Axum's default of 2 MB is too small for many Tasks. Uploads are held in memory.
const MAX_TASK_BYTES: usize = 64 * 1024 * 1024;

pub fn routes() -> Router {
    Router::new()
        .route(
            "/{namespace}/{name}/{version}",
            post(create::handler)
                .layer(DefaultBodyLimit::max(MAX_TASK_BYTES))
                .get(details::handler),
        )
        .route("/", get(retrieve::handler))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Extension;
    use bytes::Bytes;
    use tokio::net::TcpListener;

    use wasmq::client::Client;
    use wasmq::proto::task::{TaskIdentifier, TaskSummary};
    use wasmq_config::Config;
    use wasmq_repository::TaskRepository;
    use wasmq_repository::backend::Backend;

    use super::*;
    use crate::process::hub::Hub;
    use crate::server::state::Services;

    /// Accepts every Task, and keeps none
    struct Discard;

    #[async_trait]
    impl Backend for Discard {
        async fn create(&self, _: &TaskIdentifier, _: Bytes) -> anyhow::Result<()> {
            Ok(())
        }

        async fn find(&self, _: &TaskIdentifier) -> anyhow::Result<Option<Bytes>> {
            Ok(None)
        }

        async fn list(&self) -> anyhow::Result<Vec<TaskSummary>> {
            Ok(Vec::new())
        }
    }

    #[tokio::test]
    async fn accepts_tasks_up_to_the_limit() {
        let services = Arc::new(Services::new(
            Arc::new(Hub::new(Config::default()).await.unwrap()),
            Arc::new(TaskRepository::new(Arc::new(Discard))),
        ));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .nest("/api/v0/tasks", routes())
            .layer(Extension(services));
        tokio::spawn(async move { axum::serve(listener, app).await });

        let client = Client::new(&url);
        let id = "demo/large@0.1.0".parse().unwrap();
        let upload = |size| client.api.v0.tasks.create(&id, vec![0; size]);

        // The same path answers GET, though this repository lists nothing
        let missing = client.api.v0.tasks.details(&id).await.unwrap_err();
        assert!(missing.to_string().contains("404"), "{missing}");

        upload(3 * 1024 * 1024).await.unwrap();
        assert!(upload(MAX_TASK_BYTES + 1).await.is_err());
    }
}

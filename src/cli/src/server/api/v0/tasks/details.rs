use axum::extract::Path;
use axum::http::StatusCode;
use axum::{Extension, Json};

use wasmq::proto::task::{TaskDetails, TaskIdentifier};
use wasmq_executor::network::NetworkGrants;

use crate::server::api::v0::ApiError;
use crate::server::state::SharedServices;
use crate::utils::wasmq_home;

pub async fn handler(
    Extension(services): Extension<SharedServices>,
    Path((namespace, name, version)): Path<(String, String, String)>,
) -> Result<Json<TaskDetails>, ApiError> {
    let id: TaskIdentifier = format!("{namespace}/{name}@{version}")
        .parse()
        .map_err(|err: anyhow::Error| ApiError::new(err.to_string(), StatusCode::BAD_REQUEST))?;
    // Only a listed Task is read, so the path can't lead out of the repository
    let tasks = services.repo.list().await.map_err(internal)?;
    if !tasks.iter().any(|task| task.id == id) {
        return Err(ApiError::new(
            format!("No task {id}"),
            StatusCode::NOT_FOUND,
        ));
    }

    let module = services.repo.find(&id).await.map_err(internal)?;
    let grant = wasmq_home()
        .and_then(|home| NetworkGrants::new(home).list())
        .map_err(internal)?
        .remove(&id.to_string());

    Ok(Json(TaskDetails {
        size_bytes: module.map_or(0, |module| module.len() as u64),
        network: grant
            .map(|grant| grant.endpoints.iter().map(ToString::to_string).collect())
            .unwrap_or_default(),
    }))
}

fn internal(err: anyhow::Error) -> ApiError {
    ApiError::new(err.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
}

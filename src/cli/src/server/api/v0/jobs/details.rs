use axum::extract::Path;
use axum::http::StatusCode;
use axum::{Extension, Json};
use ulid::Ulid;

use wasmq::proto::job::{JobDetails, JobQuery};
use wasmq_executor::network::NetworkGrants;

use crate::server::api::v0::ApiError;
use crate::server::state::SharedServices;
use crate::utils::wasmq_home;

pub async fn handler(
    Extension(services): Extension<SharedServices>,
    Path(id): Path<Ulid>,
) -> Result<Json<JobDetails>, ApiError> {
    let storage = services.hub.storage();
    let job = storage
        .query_jobs(JobQuery {
            status: None,
            max_time: None,
            min_time: None,
            limit: None,
            retryable: false,
        })
        .await
        .map_err(internal)?
        .into_iter()
        .find(|job| job.id == id)
        .ok_or_else(|| ApiError::new(format!("No job {id}"), StatusCode::NOT_FOUND))?;
    let telemetry = storage.get_telemetry(id).await.map_err(internal)?;
    let grant = wasmq_home()
        .and_then(|home| NetworkGrants::new(home).list())
        .map_err(internal)?
        .remove(&job.task.to_string());

    Ok(Json(JobDetails {
        telemetry: telemetry.unwrap_or_default(),
        network: grant
            .map(|grant| grant.endpoints.iter().map(ToString::to_string).collect())
            .unwrap_or_default(),
    }))
}

fn internal(err: anyhow::Error) -> ApiError {
    ApiError::new(err.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
}

use axum::extract::Query;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use ulid::Ulid;

use wasmq::proto::job::{Job, JobQuery, JobStatus};

use crate::server::api::v0::ApiError;
use crate::server::state::SharedServices;

#[derive(Deserialize)]
pub struct RetrieveJobsQuery {
    id: Option<Ulid>,
    status: Option<JobStatus>,
}

pub async fn handler(
    Extension(services): Extension<SharedServices>,
    Query(query): Query<RetrieveJobsQuery>,
) -> Result<Json<Vec<Job>>, ApiError> {
    let mut jobs = services
        .hub
        .storage()
        .query_jobs(JobQuery {
            status: query.status,
            max_time: None,
            min_time: None,
            limit: None,
            retryable: false,
        })
        .await
        .map_err(|e| ApiError {
            message: e.to_string(),
            status: StatusCode::INTERNAL_SERVER_ERROR,
        })?;

    if let Some(id) = query.id {
        jobs.retain(|job| job.id == id);
    }

    Ok(Json(jobs))
}

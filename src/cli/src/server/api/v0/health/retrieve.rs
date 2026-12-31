use axum::{Extension, Json};
use serde::Serialize;

use crate::server::api::v0::ApiError;
use crate::server::state::SharedServices;

#[derive(Serialize)]
pub struct HealthResponse {
    pub executors: usize,
    pub storage: bool,
    pub scheduler: bool,
}

pub async fn handler(
    Extension(services): Extension<SharedServices>,
) -> Result<Json<HealthResponse>, ApiError> {
    let storage = services.hub.storage().ping().await.is_ok();
    let executors = services.hub.scheduler().list_executors().await;

    Ok(Json(HealthResponse {
        storage,
        scheduler: executors.is_ok(),
        executors: executors.map_or(0, |ids| ids.len()),
    }))
}

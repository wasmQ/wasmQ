mod create;
mod details;
mod retrieve;

use axum::routing::{Router, get, post};

pub fn routes() -> Router {
    Router::new()
        .route("/", post(create::handler))
        .route("/", get(retrieve::handler))
        .route("/{id}/details", get(details::handler))
}

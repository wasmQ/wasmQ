use std::sync::Arc;

use anyhow::{Result, bail};
use serde::Deserialize;

use crate::client::HttpClient;

#[derive(Debug, Deserialize)]
pub struct Health {
    pub executors: usize,
    pub storage: bool,
    pub scheduler: bool,
}

#[derive(Clone)]
pub struct ApiV0Health {
    http_client: Arc<HttpClient>,
}

impl ApiV0Health {
    pub(super) fn new(http_client: Arc<HttpClient>) -> Self {
        Self { http_client }
    }

    pub async fn retrieve(&self) -> Result<Health> {
        let response = self
            .http_client
            .client
            .get(format!("{}/api/v0/health", self.http_client.base_url))
            .send()
            .await?;

        if response.status().is_success() {
            return Ok(response.json::<Health>().await?);
        }

        let status = response.status();
        let error_text = response.text().await?;

        bail!("Request failed with status {}: {}", status, error_text)
    }
}

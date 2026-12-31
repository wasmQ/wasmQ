use http_body_util::BodyExt;
use serde_json::Value;
use wasip3::http::client;
use wasip3::http_compat::{Request, http_from_wasi_response, http_into_wasi_request};

use wasmq_task::{wasmq_handler, wasmq_object};

#[wasmq_object]
struct Config {
    api_url: String,
    data: Value,
}

#[wasmq_object]
struct Response {
    status: u16,
    body: Value,
}

#[wasmq_handler]
async fn send_http_request(config: Config) -> Result<Response> {
    let payload = serde_json::to_string(&config.data)?;
    let request = Request::<()>::post(config.api_url).body(payload)?;
    let response = client::send(http_into_wasi_request(request)?).await?;
    let response = http_from_wasi_response(response)?;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await?.to_bytes();
    let body = serde_json::from_slice(&bytes)?;

    Ok(Response { status, body })
}

use axum::{Json, http::StatusCode};
use serde_json::{json, Value};

pub async fn health_check() -> Result<Json<Value>, StatusCode> {
    Ok(Json(json!({
        "status": "ok",
        "service": "cabinet-of-holdings"
    })))
}

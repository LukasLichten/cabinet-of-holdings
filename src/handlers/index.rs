use axum::Json;
use serde_json::json;

pub async fn index() -> Json<serde_json::Value> {
    Json(json!({
        "message": "Welcome to Cabinet of Holdings API",
        "version": "0.1.0"
    }))
}

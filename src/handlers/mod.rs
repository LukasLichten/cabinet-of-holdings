pub mod auth;
pub mod health;
pub mod static_assets;

pub use auth::*;
use axum::{Json, http::StatusCode, response::IntoResponse};
pub use health::*;
pub use static_assets::*;
use serde_json::json;

/// Errors that auth handlers can return, mapped to HTTP status codes.
pub enum ApiError {
    BadRequest(&'static str),
    Conflict(&'static str),
    Unauthorized,
    Forbidden(&'static str),
    Internal,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match self {
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m),
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "invalid username or password"),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            ApiError::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal server error"),
        };
        if matches!(self, ApiError::Internal) {
            tracing::error!("internal auth error");
        }
        (status, Json(json!({ "error": message }))).into_response()
    }
}

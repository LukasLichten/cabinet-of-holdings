use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

/// htmx is vendored under `static/` at build time and embedded into the
/// binary, so it is baked into the Docker image without any runtime fetch.
const HTMX_JS: &str = include_str!("../../static/htmx.min.js");

/// The base stylesheet, embedded the same way as htmx.
const STYLES_CSS: &str = include_str!("../../static/styles.css");

/// Serves the bundled htmx library.
///
/// `GET /static/htmx.min.js`
pub async fn htmx() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        HTMX_JS,
    )
        .into_response()
}

/// Serves the bundled base stylesheet.
///
/// `GET /static/styles.css`
pub async fn styles() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLES_CSS,
    )
        .into_response()
}

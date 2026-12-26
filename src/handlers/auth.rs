use std::sync::Arc;

use axum::{
    Extension,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Redirect},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_sessions::Session;
use uuid::Uuid;

use crate::AppState;
use crate::db::Role;
use crate::security_config::{AuthedUser, hash_password, login_user, verify_password};
use crate::handlers::ApiError;

#[derive(Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct UserOut {
    pub username: String,
    pub role: String,
}

/// Why a registration attempt failed.
pub enum RegisterError {
    /// The username is already taken.
    UsernameTaken,
    /// Registrations are currently closed by an admin.
    Closed,
    /// Something went wrong (already logged).
    Internal,
}

/// Shared registration core, used by both the JSON (`/auth/register`)
/// and the HTML form (`/register`) registration flows.
///
/// Checks whether registrations are open, verifies the username is free,
/// hashes the password and creates the user. The first user ever
/// registered automatically becomes an admin (see `DbHandle::register_user`).
pub async fn create_account(
    state: &Arc<AppState>,
    username: &str,
    password: &str,
) -> Result<(Uuid, Role), RegisterError> {
    let registration_enabled = state.db.registration_enabled().await.map_err(|e| {
        tracing::error!("registration setting lookup failed: {}", e);
        RegisterError::Internal
    })?;
    if !registration_enabled {
        return Err(RegisterError::Closed);
    }

    let existing = state
        .db
        .get_user_by_username(username)
        .await
        .map_err(|e| {
            tracing::error!("register lookup failed: {}", e);
            RegisterError::Internal
        })?;

    if existing.is_some() {
        return Err(RegisterError::UsernameTaken);
    }

    let password_hash = hash_password(password).map_err(|e| {
        tracing::error!("password hashing failed: {}", e);
        RegisterError::Internal
    })?;

    let id = Uuid::new_v4();
    state
        .db
        .register_user(id, username, &password_hash)
        .await
        .map_err(|e| {
            tracing::error!("user insert failed: {}", e);
            RegisterError::Internal
        })?;

    // The first user ever registered becomes an admin; read back the
    // role that was actually assigned.
    let role = state
        .db
        .get_user_by_id(id)
        .await
        .map_err(|e| {
            tracing::error!("user lookup failed: {}", e);
            RegisterError::Internal
        })?
        .map(|record| record.role)
        .unwrap_or(Role::User);

    Ok((id, role))
}

/// Registers a new user and logs them in.
///
/// NOTE: this endpoint is public — remove it from the router or gate it
/// if you don't want open sign-up. Admins can close registrations via
/// the settings page.
pub async fn register(
    State(state): State<Arc<AppState>>,
    session: Session,
    Json(Credentials { username, password }): Json<Credentials>,
) -> Result<impl IntoResponse, ApiError> {
    if username.trim().is_empty() || password.is_empty() {
        return Err(ApiError::BadRequest("username and password are required"));
    }

    let (id, role) = create_account(&state, &username, &password).await.map_err(|e| match e {
        RegisterError::UsernameTaken => ApiError::Conflict("username already taken"),
        RegisterError::Closed => ApiError::Forbidden("registrations are closed"),
        RegisterError::Internal => ApiError::Internal,
    })?;

    login_user(&session, id, &username, role).await.map_err(session_err)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "user": UserOut { username, role: role.as_str().to_string() } })),
    ))
}

/// Authenticates a user and creates a session cookie.
pub async fn login(
    State(state): State<Arc<AppState>>,
    session: Session,
    Json(Credentials { username, password }): Json<Credentials>,
) -> Result<impl IntoResponse, ApiError> {
    let user = state
        .db
        .get_user_by_username(&username)
        .await
        .map_err(|e| {
            tracing::error!("login lookup failed: {}", e);
            ApiError::Internal
        })?;

    let user = match user {
        Some(user) if verify_password(&password, &user.password_hash) => user,
        // Same error for unknown user and wrong password to avoid
        // leaking which usernames exist.
        _ => return Err(ApiError::Unauthorized),
    };
    let (id, stored_username) = (user.id, user.username);

    login_user(&session, id, &stored_username, user.role).await.map_err(session_err)?;

    Ok(Json(json!({
        "user": UserOut {
            username: stored_username,
            role: user.role.as_str().to_string(),
        }
    })))
}

/// Destroys the current session (logs out) and returns to the landing page.
pub async fn logout(session: Session) -> impl IntoResponse {
    session.delete().await.ok();
    Redirect::to("/")
}

/// Returns the authenticated principal (use behind `require_auth`).
pub async fn me(Extension(user): Extension<AuthedUser>) -> impl IntoResponse {
    let _ = user.id;
    Json(json!({
        "user": UserOut {
            username: user.username,
            role: user.role.as_str().to_string(),
        }
    }))
}

fn session_err(e: tower_sessions::session::Error) -> ApiError {
    tracing::error!("session write failed: {}", e);
    ApiError::Internal
}

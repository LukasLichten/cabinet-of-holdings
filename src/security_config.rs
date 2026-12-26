use argon2::{
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
    Argon2,
};
use std::sync::Arc;

use axum::{
    Json, extract::{Request, State}, http::StatusCode, middleware::Next, response::IntoResponse,
};
use serde_json::json;
use tower_sessions::Session;
use uuid::Uuid;

use crate::AppState;
use crate::db::Role;

/// Authenticated principal, inserted into request extensions by
/// [`require_auth`] and extractable with `Extension<AuthedUser>`.
#[derive(Clone, Debug)]
pub struct AuthedUser {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
}

/// Session keys used to store the authenticated principal.
pub const USER_ID_KEY: &str = "user_id";
pub const USERNAME_KEY: &str = "username";
pub const ROLE_KEY: &str = "role";

/// Returns the authenticated user for a session, if present.
///
/// The role is taken from the session and may be stale (e.g. after a
/// demotion); consumers that act on the role (`require_auth`,
/// `authed_page`) refresh it from the database.
pub async fn authed_user(session: &Session) -> Option<AuthedUser> {
    let id: Uuid = session.get(USER_ID_KEY).await.ok().flatten()?;
    let username: String = session.get(USERNAME_KEY).await.ok().flatten()?;
    // Sessions created before roles existed default to `User`.
    let role: String = session.get(ROLE_KEY).await.ok().flatten().unwrap_or_default();
    Some(AuthedUser {
        id,
        username,
        role: Role::parse(&role).unwrap_or(Role::User),
    })
}

/// Middleware that rejects requests without a valid session.
///
/// Also verifies that the user still exists in the database, so sessions
/// of deleted users are killed instead of lingering ("zombie sessions").
///
/// On success, inserts an [`AuthedUser`] into the request extensions so
/// handlers can pick it up with `Extension<AuthedUser>`.
pub async fn require_auth(
    State(state): State<Arc<AppState>>,
    session: Session,
    req: Request,
    next: Next,
) -> impl IntoResponse {
    let user = match authed_user(&session).await {
        Some(user) => user,
        None => return unauthorized_response(),
    };

    match state.db.get_user_by_id(user.id).await {
        Ok(Some(record)) => {
            // Use the fresh database record, so role changes and renames
            // take effect immediately instead of at the next login.
            let user = AuthedUser {
                id: record.id,
                username: record.username,
                role: record.role,
            };
            let mut req = req;
            req.extensions_mut().insert(user);
            next.run(req).await
        }
        // The user was deleted; drop the stale session so it can't be reused.
        Ok(None) => {
            session.delete().await.ok();
            unauthorized_response()
        }
        Err(e) => {
            tracing::error!("user lookup failed: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal server error" })),
            )
                .into_response()
        }
    }
}

fn unauthorized_response() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "authentication required" })),
    )
        .into_response()
}

pub async fn login_user(session: &Session, id: Uuid, username: &str, role: Role) 
    -> Result<(), tower_sessions::session::Error> {

    session.cycle_id().await?;
    session.insert(USER_ID_KEY, id).await?;
    session.insert(USERNAME_KEY, username).await?;
    session.insert(ROLE_KEY, role.as_str()).await?;
    Ok(())
}

/// Hashes a password with Argon2id (random salt, PHC string output).
pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let hash = Argon2::default().hash_password(password.as_bytes())?;
    Ok(hash.to_string())
}

/// Verifies a password against a stored PHC hash.
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .and_then(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .ok()
        })
        .is_some()
}

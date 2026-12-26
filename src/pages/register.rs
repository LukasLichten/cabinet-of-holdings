use axum::{
    Form,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use maud::{Markup, html};
use std::sync::Arc;
use tower_sessions::Session;

use crate::AppState;
use crate::components::base_page;
use crate::handlers::auth::{RegisterError, create_account};
use crate::security_config::{authed_user, login_user};
use crate::pages::login::sanitize_redirect;

/// Query parameters accepted by `GET /register`.
#[derive(serde::Deserialize, Default)]
pub struct RegisterQuery {
    pub redirect: Option<String>,
}

/// Form body of `POST /register`.
#[derive(serde::Deserialize)]
pub struct RegisterForm {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub redirect: Option<String>,
}

/// Renders the registration page form.
///
/// `GET /register`
pub async fn register_page(
    State(state): State<Arc<AppState>>,
    session: Session,
    Query(query): Query<RegisterQuery>,
) -> impl IntoResponse {
    // Already logged in? No need to register again.
    if authed_user(&session).await.is_some() {
        return Redirect::to("/room").into_response();
    }

    // Admins can close registrations; fail closed on database errors.
    let registrations_open = state.db.registration_enabled().await.unwrap_or(false);

    let content = if registrations_open {
        register_form(None, query.redirect.as_deref())
    } else {
        html! {
            header.hero {
                h1 { "Register" }
                p.tagline { "Create your cabinet account." }
            }

            section.card {
                p.error { "Registrations are currently closed. Please try again later." }
                p.muted {
                    "Already have an account? "
                    a href="/login" { "Login" }
                }
            }
        }
    };

    base_page("Register — Cabinet of Holdings", content).into_response()
}

/// Handles the registration form submission.
///
/// `POST /register`
pub async fn register_submit(
    State(state): State<Arc<AppState>>,
    session: Session,
    Form(form): Form<RegisterForm>,
) -> impl IntoResponse {
    let redirect =
        sanitize_redirect(form.redirect.as_deref()).unwrap_or("/room").to_string();

    let fail = |status: StatusCode, message: &'static str| {
        (
            status,
            base_page(
                "Register — Cabinet of Holdings",
                register_form(Some(message), form.redirect.as_deref()),
            ),
        )
            .into_response()
    };

    if form.username.trim().is_empty() || form.password.is_empty() {
        return fail(StatusCode::BAD_REQUEST, "Username and password are required.");
    }

    let (id, role) = match create_account(&state, &form.username, &form.password).await {
        Ok((id, role)) => (id, role),
        Err(RegisterError::UsernameTaken) => {
            return fail(StatusCode::CONFLICT, "That username is already taken.");
        }
        Err(RegisterError::Closed) => {
            return fail(
                StatusCode::FORBIDDEN,
                "Registrations are currently closed.",
            );
        }
        Err(RegisterError::Internal) => {
            return fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Something went wrong, please try again.",
            );
        }
    };

    if let Err(e) = login_user(&session, id, &form.username, role).await {
        tracing::error!("session write failed: {}", e);
        return fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong, please try again.",
        );
    }

    Redirect::to(&redirect).into_response()
}

/// The registration form markup, optionally showing an error message.
fn register_form(error: Option<&str>, redirect: Option<&str>) -> Markup {
    html! {
        header.hero {
            h1 { "Register" }
            p.tagline { "Create your cabinet account." }
        }

        section.card {
            @if let Some(error) = error {
                p.error { (error) }
            }

            form method="post" action="/register" {
                @if let Some(redirect) = sanitize_redirect(redirect) {
                    input type="hidden" name="redirect" value=(redirect);
                }

                label for="username" { "Username" }
                input id="username" type="text" name="username" required autocomplete="username";

                label for="password" { "Password" }
                input id="password" type="password" name="password" required autocomplete="new-password";

                button type="submit" { "Register" }
            }

            p.muted {
                "Already have an account? "
                a href="/login" { "Login" }
            }
        }
    }
}
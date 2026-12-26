use axum::{
    Form,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use maud::{Markup, html};
use std::sync::Arc;
use tower_sessions::Session;

use crate::AppState;
use crate::components::base_page;
use crate::security_config::{authed_user, login_user, verify_password};

/// Query parameters accepted by `GET /login`.
///
/// `redirect` holds the page the user was redirected away from.
#[derive(serde::Deserialize, Default)]
pub struct LoginQuery {
    pub redirect: Option<String>,
}

/// Form body of `POST /login`.
#[derive(serde::Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub redirect: Option<String>,
}

/// Validates a redirect target.
///
/// Only same-origin, absolute paths (`/...`) are allowed to avoid open
/// redirects; `None` means "no valid target given".
pub fn sanitize_redirect(redirect: Option<&str>) -> Option<&str> {
    let target = redirect?.trim();
    if target.starts_with('/') && !target.starts_with("//") {
        Some(target)
    } else {
        None
    }
}

/// Renders the login page form.
///
/// `GET /login`
pub async fn login_page(
    State(state): State<Arc<AppState>>,
    session: Session,
    Query(query): Query<LoginQuery>,
) -> impl IntoResponse {
    // Already logged in? No need to see the form again.
    if authed_user(&session).await.is_some() {
        return Redirect::to("/room").into_response();
    }

    // Fail closed on database errors: hide the register link then.
    let registrations_open = state.db.registration_enabled().await.unwrap_or(false);

    base_page(
        "Login — Cabinet of Holdings",
        login_form(None, query.redirect.as_deref(), registrations_open),
    )
    .into_response()
}

/// Handles the login form submission.
///
/// `POST /login`
pub async fn login_submit(
    State(state): State<Arc<AppState>>,
    session: Session,
    Form(form): Form<LoginForm>,
) -> impl IntoResponse {
    let redirect =
        sanitize_redirect(form.redirect.as_deref()).unwrap_or("/room").to_string();

    let user = match state.db.get_user_by_username(&form.username).await {
        Ok(user) => user,
        Err(e) => {
            tracing::error!("login lookup failed: {}", e);
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                base_page(
                    "Login — Cabinet of Holdings",
                    login_form(
                        Some("Something went wrong, please try again."),
                        form.redirect.as_deref(),
                        true,
                    ),
                ),
            )
                .into_response();
        }
    };

    let user = match user {
        Some(user) if verify_password(&form.password, &user.password_hash) => user,
        // Same error for unknown user and wrong password to avoid
        // leaking which usernames exist.
        _ => {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                base_page(
                    "Login — Cabinet of Holdings",
                    login_form(
                        Some("Invalid username or password."),
                        form.redirect.as_deref(),
                        true,
                    ),
                ),
            )
                .into_response();
        }
    };

    if let Err(e) = login_user(&session, user.id, &user.username, user.role).await {
        tracing::error!("session write failed: {}", e);
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            base_page(
                "Login — Cabinet of Holdings",
                login_form(
                    Some("Something went wrong, please try again."),
                    form.redirect.as_deref(),
                    true,
                ),
            ),
        )
            .into_response();
    }

    Redirect::to(&redirect).into_response()
}

/// The login form markup, optionally showing an error message.
///
/// The "register" link is only shown while registrations are open.
fn login_form(error: Option<&str>, redirect: Option<&str>, registrations_open: bool) -> Markup {
    html! {
        header.hero {
            h1 { "Login" }
            p.tagline { "Welcome back to your cabinet." }
        }

        section.card {
            @if let Some(error) = error {
                p.error { (error) }
            }

            form method="post" action="/login" {
                @if let Some(redirect) = sanitize_redirect(redirect) {
                    input type="hidden" name="redirect" value=(redirect);
                }

                label for="username" { "Username" }
                input id="username" type="text" name="username" required autocomplete="username";

                label for="password" { "Password" }
                input id="password" type="password" name="password" required autocomplete="current-password";

                button type="submit" { "Login" }
            }

            @if registrations_open {
                p.muted {
                    "No account yet? "
                    a href="/register" { "Register" }
                }
            }
        }
    }
}
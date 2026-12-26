use std::sync::Arc;

use maud::{DOCTYPE, Markup, html};
use crate::security_config::{AuthedUser, authed_user};
use tower_sessions::Session;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Redirect},
};

use crate::AppState;

/// Base HTML shell shared by all server-rendered pages.
///
/// `title` is the document title, `content` the markup inside the main
/// `.container` element.
pub fn base_page(title: &str, content: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (format!("{} - Cabinet of Holdings", title)) }
                link rel="stylesheet" href="/static/styles.css";
                script src="/static/htmx.min.js" defer { }
            }
            body {
                main.container {
                    (content)
                }
            }
        }
    }
}

/// The header bar shown on every authenticated page.
///
/// Contains a back button (to the page the caller considers "up";
/// omitted entirely when there is nowhere to go back to), the centered
/// title (brand plus the page's heading), a settings link (cog icon)
/// and the logout button.
pub fn page_header(user: &AuthedUser, title: &str, back_target: Option<&str>) -> Markup {
    let _ = user; // reserved for per-user decorations (e.g. role badge)
    html! {
        header.page-header {
            div.page-header-side {
                @if let Some(back_target) = back_target {
                    a.page-header-back href=(back_target) title="Back" {
                        "←" span.page-header-back-label { "Back" }
                    }
                }
            }
            div.page-header-title {
                span.page-header-brand { "Cabinet of Holdings" }
                h1.page-header-heading { (title) }
            }
            div.page-header-actions {
                a.button.icon href="/settings" title="Settings" aria-label="Settings" {
                    "⚙"
                }
                form.logout-form method="post" action="/auth/logout" {
                    button type="submit" { "Logout" }
                }
            }
        }
    }
}

/// Wrapper for authenticated pages: verifies the session, refreshes the
/// user from the database (so role changes and deletions apply
/// immediately), renders [`page_header`] plus the page content.
///
/// `back_target` is where the header's back button leads (the page the
/// caller considers "up"); unauthenticated visitors are redirected to
/// the login page with a return target back here.
pub async fn authed_page<F>(
    state: &Arc<AppState>,
    title: &str,
    back_target: Option<&str>,
    redirect_target: &str,
    session: Session,
    content: F,
) -> axum::response::Response
where F: FnOnce(AuthedUser) -> Markup
{
    let session_user = match authed_user(&session).await {
        Some(user) => user,
        None => {
            let uri = format!("/login?redirect={}", redirect_generator(redirect_target));
            return Redirect::to(&uri).into_response();
        }
    };

    // Refresh from the database so role changes and deletions take
    // effect immediately instead of at the next login.
    let user = match state.db.get_user_by_id(session_user.id).await {
        Ok(Some(record)) => AuthedUser {
            id: record.id,
            username: record.username,
            role: record.role,
        },
        // The user was deleted; drop the stale session.
        Ok(None) => {
            session.delete().await.ok();
            let uri = format!("/login?redirect={}", redirect_generator(redirect_target));
            return Redirect::to(&uri).into_response();
        }
        Err(e) => {
            tracing::error!("user lookup failed: {}", e);
            return (StatusCode::INTERNAL_SERVER_ERROR, "internal server error").into_response();
        }
    };

    let content = html! {
        (page_header(&user, title, back_target))
        (content(user))
    };
    base_page(title, content).into_response()
}

/// Percent-encodes a redirect target so it can safely be used as a
/// query parameter value (e.g. `/room` becomes `%2Froom`).
///
/// All bytes outside the RFC 3986 unreserved set (`A-Z a-z 0-9 - _ . ~`)
/// are encoded, so reserved characters like `/`, `?`, `#` and `&` never
/// break out of the `redirect` parameter.
pub fn redirect_generator(redirect_return: &str) -> String {
    let mut encoded = String::with_capacity(redirect_return.len());

    for byte in redirect_return.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }

    encoded
}

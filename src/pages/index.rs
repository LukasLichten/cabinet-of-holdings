use axum::response::{IntoResponse, Redirect};
use maud::{Markup, html};
use tower_sessions::Session;

use crate::components::base_page;
use crate::security_config::authed_user;

/// Landing page for Cabinet of Holdings.
///
/// Logged-in visitors are redirected straight to the room page.
///
/// `GET /`
pub async fn index(session: Session) -> impl IntoResponse {
    if authed_user(&session).await.is_some() {
        return Redirect::to("/room").into_response();
    }

    base_page("Cabinet of Holdings", index_content()).into_response()
}

/// Landing page content for anonymous visitors.
fn index_content() -> Markup {
    html! {
        header.hero {
            h1 { "Cabinet of Holdings" }
            p.tagline {
                "Store your Assets, STLs, Instruction Manuals and Projects in one local Cabinet — and find them when you need them."
            }
            p.hero-actions {
                a.button href="/login" { "Login" }
            }
        }

        section.features {
            h2 { "Features" }
            ul.feature-grid {
                li.card {
                    h3 { "Everything together" }
                    p { "All files of an asset are grouped in one place — no more sorting parts across subfolders." }
                }
                li.card {
                    h3 { "Find things fast" }
                    p { "Browse and search your cabinet with preview images and full text search." }
                }
                li.card {
                    h3 { "Plain folders" }
                    p { "Your files stay in ordinary folders, so migrating in or out and backing up is easy." }
                }
                li.card {
                    h3 { "Self-hosted" }
                    p { "Runs as a single container on your own hardware — your cabinet, your rules." }
                }
            }
        }

        footer {
            p.muted { "Cabinet of Holdings v0.1.0 — self-hosted, MIT licensed." }
        }
    }
}

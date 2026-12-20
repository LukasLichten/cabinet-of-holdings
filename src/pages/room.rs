use std::sync::Arc;

use axum::{extract::State, response::IntoResponse};
use maud::{html};
use tower_sessions::Session;

use crate::{AppState, components::authed_page, security_config::AuthedUser};

/// The room page, listing the user's cabinets.
///
/// Requires a valid session; unauthenticated visitors are redirected to
/// the login page with a return target back here.
///
/// `GET /room`
pub async fn room_page(session: Session, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    authed_page("Room", "/room", session, async |user: AuthedUser| 
        html! {
            header.hero {
                h1 { "Your Room" }
                p.tagline { "Welcome, " (user.username.as_str()) "! Pick a cabinet to browse." }
            }

            section.features {
                h2 { "Cabinets" }
                p.muted { "*WIP* — the cabinet list will appear here." }
            }
        },
    ).await
}

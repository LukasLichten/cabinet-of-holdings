use maud::{DOCTYPE, Markup, html};
use crate::security_config::{AuthedUser, authed_user};
use tower_sessions::Session;
use axum::{response::{IntoResponse, Redirect}};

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

pub async fn authed_page<F>(title: &str,  redirect_return: &str, session: Session, content: F) -> impl IntoResponse
where F: AsyncFn(AuthedUser) -> Markup
{
    let user = match authed_user(&session).await {
        Some(user) => user,
        None => {
            let uri = format!("/login?redirect={}", redirect_generator(redirect_return));
            return Redirect::to(&uri).into_response();
        }
    };

    let content = html! {
        form.logout-form method="post" action="/auth/logout" {
            button type="submit" { "Logout" }
        }
        (content(user).await)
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

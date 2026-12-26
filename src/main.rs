use std::path::PathBuf;
use std::{net::SocketAddr};
use std::sync::Arc;

use time::Duration;

use axum::{
    Router,
    http::{HeaderValue, header},
    middleware,
    routing::{get, post},
};
use tokio::join;
use tokio::sync::mpsc::Sender;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tower_sessions::{Expiry, SessionManagerLayer, cookie::SameSite, session_store::ExpiredDeletion};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::security_config::{require_auth};
use crate::db::{DbHandle, init_persist_folder};
use crate::workers::{Message, director, init_folder};

mod security_config;
mod handlers;
mod workers;
mod db;
mod pages;
mod components;

#[derive(Clone)]
pub struct AppState {
    pub db: DbHandle,
    pub sender: Sender<Message>,
    pub room_folder: PathBuf
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "cabinet_of_holdings=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Setup
    let (sender, rec) = workers::init_channel();

    let folder = init_folder()?;
    let persist_folder = init_persist_folder()?;

    let state = Arc::new(AppState { 
        db: DbHandle::new(persist_folder).await?,
        sender: sender.clone(),
        room_folder: folder
    });

    let director_task = tokio::spawn(director(rec, state.clone()));

    // Session store backed by the same SQLite database.
    let session_store = state.db.make_session_store();
    session_store.migrate().await?;

    // Periodically prune expired session rows from the store.
    tokio::spawn({
        let store = session_store.clone();
        async move {
            if let Err(e) = store
                .continuously_delete_expired(tokio::time::Duration::from_secs(3600))
                .await
            {
                tracing::error!("session expiry cleanup failed: {}", e);
            }
        }
    });

    let session_layer = SessionManagerLayer::new(session_store)
        .with_expiry(Expiry::OnInactivity(Duration::days(7)))
        .with_same_site(SameSite::Lax)
        // Set to `true` once you serve over HTTPS.
        .with_secure(false);

    // Public routes: no authentication required.
    let public_routes = Router::new()
        .route("/health", get(handlers::health_check))
        .route("/static/htmx.min.js", get(handlers::htmx))
        .route("/static/styles.css", get(handlers::styles))
        .route("/", get(pages::index))
        .route("/login", get(pages::login_page).post(pages::login_submit))
        .route("/register", get(pages::register_page).post(pages::register_submit))
        // NOTE: /room and /settings handle their own auth and redirect
        // unauthenticated users to the login page, so they live outside
        // `require_auth`.
        .route("/room", get(pages::room_page))
        .route("/settings", get(pages::settings_page));

    // Auth flow routes: no session required.
    let auth_routes = Router::new()
        .route("/auth/register", post(handlers::register))
        .route("/auth/login", post(handlers::login))
        .route("/auth/logout", post(handlers::logout));

    // Protected routes: add new authenticated endpoints here.
    let protected_routes = Router::new()
        .route("/auth/me", get(handlers::me))
        // Settings mutations (self-service and admin-managed).
        .route("/settings/password", post(pages::change_password))
        .route("/settings/account", post(pages::delete_own_account))
        .route("/settings/registration", post(pages::set_registration_enabled))
        .route("/settings/users/create", post(pages::admin_create_user))
        .route("/settings/users/password", post(pages::admin_set_password))
        .route("/settings/users/delete", post(pages::admin_delete_user))
        .route("/settings/users/role", post(pages::admin_set_role))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth));

    // CORS: permissive by default (fine for same-origin frontends).
    // Set CORS_ORIGINS to a comma-separated list of allowed origins to
    // enable credentialed cross-origin requests (e.g. a frontend dev server).
    let cors_layer = match std::env::var("CORS_ORIGINS") {
        Ok(origins) => {
            let allow_origins: Vec<HeaderValue> = origins
                .split(',')
                .map(|o| {
                    HeaderValue::from_str(o.trim())
                        .unwrap_or_else(|_| panic!("invalid origin in CORS_ORIGINS: {o}"))
                })
                .collect();
            tracing::info!("CORS origins: {origins}");
            CorsLayer::new()
                .allow_origin(allow_origins)
                .allow_credentials(true)
                .allow_methods(tower_http::cors::Any)
                .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
        }
        Err(_) => CorsLayer::permissive(),
    };

    let app = Router::new()
        .merge(public_routes)
        .merge(auth_routes)
        .merge(protected_routes)
        .layer(session_layer)
        .layer(cors_layer)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    tracing::info!("listening on http://{}", addr);
    
    let listener = tokio::net::TcpListener::bind(addr).await?;
    
    // Graceful shutdown handler
    let shutdown_signal = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install CTRL+C signal handler");
        tracing::info!("Shutdown signal received, shutting down gracefully...");
    };
    
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal)
        .await?;

    let _ = sender.send(Message::Exit).await;
    let _ = join!(director_task);

    tracing::info!("Server shut down gracefully");

    Ok(())
}

use std::{net::SocketAddr};
use std::sync::Arc;

use axum::{
    Router,
    routing::get,
};
use tokio::join;
use tokio::sync::mpsc::Sender;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::db::{DbHandle, init_persist_folder};
use crate::workers::{Message, director, init_folder};

mod handlers;
mod workers;
mod db;

#[derive(Clone)]
pub struct AppState {
    pub db: DbHandle,
    pub sender: Sender<Message>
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

    let state = Arc::new(AppState { db: DbHandle::new(persist_folder).await?, sender: sender.clone() });

    let director_task = tokio::spawn(director(rec, state.clone(), folder));

    // Build router
    let app = Router::new()
        .route("/health", get(handlers::health_check))
        .route("/", get(handlers::index))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    tracing::info!("listening on {}", addr);
    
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

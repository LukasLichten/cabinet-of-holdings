use std::{path::PathBuf, sync::Arc};

use tokio::sync::mpsc::{self, Receiver, Sender};
use tracing::{info, error};

use crate::{AppState, workers::crawler::room_crawler};

mod crawler;

pub enum Message {
    Exit
}

pub fn init_channel() -> (Sender<Message>, Receiver<Message>) {
    mpsc::channel(512)
}

pub fn init_folder() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::var("CABINET_ROOM_PATH")
        .unwrap_or_else(|_| "./room/".to_string());
    let folder = PathBuf::from(&path);

    std::fs::create_dir_all(&folder).map_err(|err| {
        tracing::error!("Failed to create cabinet room folder {}", path);
        err
    })?;

    Ok(folder.canonicalize().map_err(|err| {
        tracing::error!("Failed to resolve the canonical path of the cabinet room folder: {}",
            path);
        err
    })?)
}

pub async fn director(mut rec: Receiver<Message>, state: Arc<AppState>) {
    info!("Started Worker Director");
    info!("The Cabinet Room Folder is {}", state.room_folder.to_str().unwrap_or("Unkown"));

    // One crawle before beginning regular processing
    let _ = state.db.remove_uninitalized_cabinets().await
        .map_err(|err| error!("Failed to clear uninitalized Cabinets: {}", err.to_string()));
    room_crawler(state.clone()).await;

    while let Some(msg) = rec.recv().await {
        match msg {

            Message::Exit => break
        }
    }

    rec.close();

    info!("Worker Director Exited")
}

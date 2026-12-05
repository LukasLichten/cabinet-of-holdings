use std::{io, path::PathBuf, sync::Arc};

use tokio::sync::mpsc::{self, Receiver, Sender};
use tracing::info;

use crate::AppState;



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

pub async fn director(mut rec: Receiver<Message>, state: Arc<AppState>, folder: PathBuf) {
    info!("Started Worker Director");
    info!("The Cabinet Room Folder is {}", folder.to_str().unwrap_or("Unkown"));

    while let Some(msg) = rec.recv().await {
        match msg {

            Message::Exit => break
        }
    }

    rec.close();

    info!("Worker Director Exited")
}

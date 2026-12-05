use std::sync::Arc;

use tokio::sync::mpsc::{self, Receiver, Sender};
use tracing::info;

use crate::AppState;



pub enum Message {
    Exit
}

pub fn init_channel() -> (Sender<Message>, Receiver<Message>) {
    mpsc::channel(512)
}

pub async fn director(mut rec: Receiver<Message>, state: Arc<AppState>) {
    info!("Started Worker Director");

    while let Some(msg) = rec.recv().await {
        match msg {

            Message::Exit => break
        }
    }

    rec.close();

    info!("Worker Director Exited")
}

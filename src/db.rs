use std::{error::Error, path::PathBuf};

use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use tracing::info;

#[derive(Clone)]
pub struct DbHandle {
    pool: SqlitePool
}

pub fn init_persist_folder() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::var("PERSIST_PATH")
        .unwrap_or_else(|_| "./persist/".to_string());
    let folder = PathBuf::from(&path);

    std::fs::create_dir_all(&folder).map_err(|err| {
        tracing::error!("Failed to create persist folder {}", path);
        err
    })?;

    Ok(folder.canonicalize().map_err(|err| {
        tracing::error!("Failed to resolve the canonical path of the persist folder: {}",
            path);
        err
    })?)
}

impl DbHandle {
    /// Sets up the Database Connection, and runs migrations
    pub async fn new(persist_folder: PathBuf) -> Result<DbHandle, Box<dyn Error>> {
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/cabinet.db?mode=rwc", 
                persist_folder.to_str().unwrap_or(".")));
        
        info!("Connecting to Database: {}", database_url);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect(&database_url)
            .await?;

        // Run migrations
        sqlx::migrate!().run(&pool).await?;

        Ok(DbHandle {
            pool
        })
    }

    /// Returns the db pool itself
    pub unsafe fn get_pool(&self) -> &SqlitePool {
        &self.pool
    }
}

use std::{error::Error, path::PathBuf};

use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use uuid::Uuid;
use tower_sessions_sqlx_store::SqliteStore;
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
    /// It is prefered to add Database calls here, 
    /// instead of directly calling them on the pool
    pub unsafe fn get_pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn make_session_store(&self) -> SqliteStore {
        SqliteStore::new(self.pool.clone())
    }

    /// Looks up a user by username, including the password hash.
    pub async fn get_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserRecord>, sqlx::Error> {
        sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT id, username, password_hash FROM users WHERE username = ?",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map(map_user_row)
    }

    /// Looks up a user by id, including the password hash.
    pub async fn get_user_by_id(&self, id: Uuid) -> Result<Option<UserRecord>, sqlx::Error> {
        sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT id, username, password_hash FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map(map_user_row)
    }

    /// Inserts a new user with the given id.
    pub async fn create_user(
        &self,
        id: Uuid,
        username: &str,
        password_hash: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO users (id, username, password_hash) VALUES (?, ?, ?)")
            .bind(id)
            .bind(username)
            .bind(password_hash)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

/// A user row as stored in the database.
pub struct UserRecord {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
}

fn map_user_row(
    row: Option<(Uuid, String, String)>,
) -> Option<UserRecord> {
    row.map(|(id, username, password_hash)| UserRecord {
        id,
        username,
        password_hash,
    })
}

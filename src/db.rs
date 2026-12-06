use std::{error::Error, path::PathBuf};

use sqlx::{
    SqlitePool,
    sqlite::SqlitePoolOptions,
    query_builder::QueryBuilder,
};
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

    /// Lists all indexed cabinets.
    pub async fn list_cabinets(&self) -> Result<Vec<CabinetRecord>, sqlx::Error> {
        sqlx::query_as::<_, (Uuid, String, String, CheckSumHash, bool)>(
            "SELECT id, name, path, settings_hash, initialized FROM cabinets",
        )
        .fetch_all(&self.pool)
        .await
        .map(|rows| rows.into_iter().filter_map(|row| map_cabinet_row(Some(row))).collect())
    }

    /// Looks up a cabinet by its folder path inside the cabinet room.
    pub async fn get_cabinet_by_path(
        &self,
        path: &str,
    ) -> Result<Option<CabinetRecord>, sqlx::Error> {
        sqlx::query_as::<_, (Uuid, String, String, CheckSumHash, bool)>(
            "SELECT id, name, path, settings_hash, initialized FROM cabinets WHERE path = ?",
        )
        .bind(path)
        .fetch_optional(&self.pool)
        .await
        .map(map_cabinet_row)
    }

    /// Inserts a new cabinet.
    pub async fn create_cabinet(
        &self,
        id: Uuid,
        name: &str,
        path: &str,
        settings_hash: &CheckSumHash,
        initialized: bool,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO cabinets (id, name, path, settings_hash, initialized) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(name)
        .bind(path)
        .bind(settings_hash)
        .bind(initialized)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Updates the cached settings, name and initialization flag of a cabinet.
    pub async fn update_cabinet(
        &self,
        id: Uuid,
        name: &str,
        settings_hash: &CheckSumHash,
        initialized: bool,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE cabinets SET name = ?, settings_hash = ?, initialized = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
        )
        .bind(name)
        .bind(settings_hash)
        .bind(initialized)
        .bind(id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Removes all cabinets that were never initialized.
    pub async fn remove_uninitalized_cabinets(&self) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM cabinets WHERE initialized = 0")
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    /// Marks all currently initialized cabinets whose id is not in `found_ids`
    /// (i.e. cabinets that went missing during a crawl) as uninitialized.
    pub async fn mark_missing_cabinets_uninitialized(
        &self,
        found_ids: &[Uuid],
    ) -> Result<(), sqlx::Error> {
        // Determine the missing cabinets first, so the update only ever
        // touches ids that really went missing.
        let initialized: Vec<Uuid> = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM cabinets WHERE initialized = 1",
        )
        .fetch_all(&self.pool)
        .await?;

        let missing: Vec<Uuid> = initialized
            .into_iter()
            .filter(|id| !found_ids.contains(id))
            .collect();

        if missing.is_empty() {
            return Ok(());
        }

        // Chunk the ids to stay below the SQLite variable limit. Since the
        // query only targets the missing ids, the chunks are independent.
        for chunk in missing.chunks(500) {
            let mut builder = QueryBuilder::new(
                "UPDATE cabinets SET initialized = 0, updated_at = CURRENT_TIMESTAMP WHERE id IN (",
            );

            for (i, id) in chunk.iter().enumerate() {
                if i > 0 {
                    builder.push(", ");
                }
                builder.push_bind(id);
            }
            builder.push(")");

            builder.build().execute(&self.pool).await?;
        }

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

pub type CheckSumHash = String;

/// A cabinet row as stored in the database.
pub struct CabinetRecord {
    pub id: Uuid,
    pub name: String,
    pub path: String,
    pub settings_hash: CheckSumHash,
    pub initialized: bool,
}

fn map_cabinet_row(
    row: Option<(Uuid, String, String, CheckSumHash, bool)>,
) -> Option<CabinetRecord> {
    row.map(|(id, name, path, settings_hash, initialized)| CabinetRecord {
        id,
        name,
        path,
        settings_hash,
        initialized,
    })
}

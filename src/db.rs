use std::error::Error;

use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};

#[derive(Clone)]
pub struct DbHandle {
    pool: SqlitePool
}

impl DbHandle {
    /// Sets up the Database Connection, and runs migrations
    pub async fn new() -> Result<DbHandle, Box<dyn Error>> {
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "sqlite://cabinet.db?mode=rwc".to_string());
        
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

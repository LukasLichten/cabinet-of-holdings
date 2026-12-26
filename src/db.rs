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
        sqlx::query_as::<_, (Uuid, String, String, String)>(
            "SELECT id, username, password_hash, role FROM users WHERE username = ?",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map(map_user_row)
    }

    /// Looks up a user by id, including the password hash.
    pub async fn get_user_by_id(&self, id: Uuid) -> Result<Option<UserRecord>, sqlx::Error> {
        sqlx::query_as::<_, (Uuid, String, String, String)>(
            "SELECT id, username, password_hash, role FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map(map_user_row)
    }

    /// Registers a new user with the given id.
    ///
    /// The first user ever registered is automatically made an admin;
    /// all later users get the `User` role.
    pub async fn register_user(
        &self,
        id: Uuid,
        username: &str,
        password_hash: &str,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;

        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(&mut *tx).await?;
        let role = if count == 0 { Role::Admin } else { Role::User };

        sqlx::query("INSERT INTO users (id, username, password_hash, role) VALUES (?, ?, ?, ?)")
            .bind(id)
            .bind(username)
            .bind(password_hash)
            .bind(role.as_str())
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Inserts a new user with an explicitly chosen role.
    ///
    /// Unlike [`DbHandle::register_user`], this never assigns the admin
    /// role automatically; it is used when an admin creates an account.
    pub async fn create_user_with_role(
        &self,
        id: Uuid,
        username: &str,
        password_hash: &str,
        role: Role,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO users (id, username, password_hash, role) VALUES (?, ?, ?, ?)")
            .bind(id)
            .bind(username)
            .bind(password_hash)
            .bind(role.as_str())
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    /// Lists users with an optional name search, sorting and pagination.
    ///
    /// `sort` must be one of `"name"`, `"role"` or `"created"` (anything
    /// else falls back to `"name"`); `page` is 1-based.
    pub async fn list_users(
        &self,
        search: Option<&str>,
        sort: &str,
        page: u32,
        per_page: u32,
    ) -> Result<UserPage, sqlx::Error> {
        // Whitelisted column names, so the value pushed into the query is safe.
        let order = match sort {
            "role" => "role",
            "created" => "created_at",
            _ => "username",
        };

        let search = search.map(str::trim).filter(|q| !q.is_empty());

        let total: i64 = match search {
            Some(q) => {
                sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE username LIKE ?")
                    .bind(format!("%{}%", q))
                    .fetch_one(&self.pool)
                    .await?
            }
            None => sqlx::query_scalar("SELECT COUNT(*) FROM users")
                .fetch_one(&self.pool)
                .await?,
        };

        let mut builder = QueryBuilder::new(
            "SELECT id, username, password_hash, role FROM users",
        );
        if let Some(q) = search {
            builder.push(" WHERE username LIKE ");
            builder.push_bind(format!("%{}%", q));
        }
        builder.push(" ORDER BY ");
        // `order` is whitelisted above, so pushing it as SQL is safe.
        builder.push(order);
        builder.push(" ASC, id ASC LIMIT ");
        builder.push_bind(per_page);
        builder.push(" OFFSET ");
        builder.push_bind((page.saturating_sub(1)) * per_page);

        let rows = builder
            .build_query_as::<(Uuid, String, String, String)>()
            .fetch_all(&self.pool)
            .await?;

        Ok(UserPage {
            users: rows
                .into_iter()
                .filter_map(|row| map_user_row(Some(row)))
                .collect(),
            total: total.max(0) as u64,
        })
    }

    /// Sets the password hash of a user. Returns `false` if no such user exists.
    pub async fn set_user_password(
        &self,
        id: Uuid,
        password_hash: &str,
    ) -> Result<bool, sqlx::Error> {
        let result = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(password_hash)
            .bind(id)
            .execute(&self.pool)
            .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Sets the role of a user.
    ///
    /// Demoting the last remaining admin is refused (returns `Ok(false)`),
    /// as is changing the role of a nonexistent user.
    pub async fn set_user_role(&self, id: Uuid, role: Role) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;

        if role == Role::User {
            let current: Option<String> =
                sqlx::query_scalar("SELECT role FROM users WHERE id = ?")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?;

            match current {
                None => return Ok(false),
                Some(current) if current == Role::Admin.as_str()
                    && count_admins(&mut *tx).await? <= 1 =>
                {
                    return Ok(false)
                }
                _ => {}
            }
        }

        sqlx::query("UPDATE users SET role = ? WHERE id = ?")
            .bind(role.as_str())
            .bind(id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(true)
    }

    /// Deletes a user.
    ///
    /// Deleting the last remaining admin (self or otherwise) is refused
    /// and returns `Ok(false)`; so does deleting a nonexistent user.
    pub async fn delete_user(&self, id: Uuid) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;

        let role: Option<String> =
            sqlx::query_scalar("SELECT role FROM users WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;

        let role = match role {
            Some(role) => role,
            None => return Ok(false),
        };

        if role == Role::Admin.as_str() && count_admins(&mut *tx).await? <= 1 {
            return Ok(false);
        }

        sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(true)
    }

    /// Counts the users with the admin role.
    pub async fn count_admins(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = ?")
            .bind(Role::Admin.as_str())
            .fetch_one(&self.pool)
            .await
    }

    /// Reads a value from the key/value settings table.
    pub async fn get_setting(&self, key: &str) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await
    }

    /// Writes a value into the key/value settings table, replacing any
    /// previous value for the same key.
    pub async fn set_setting(&self, key: &str, value: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Whether new user registrations are currently open.
    ///
    /// Missing (or unknown) values default to `true`.
    pub async fn registration_enabled(&self) -> Result<bool, sqlx::Error> {
        Ok(self
            .get_setting(SETTING_REGISTRATION_ENABLED)
            .await?
            .map(|value| value != "false")
            .unwrap_or(true))
    }

    /// Opens or closes new user registrations.
    pub async fn set_registration_enabled(&self, enabled: bool) -> Result<(), sqlx::Error> {
        self.set_setting(
            SETTING_REGISTRATION_ENABLED,
            if enabled { "true" } else { "false" },
        )
        .await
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

/// Settings key controlling whether new registrations are allowed.
pub const SETTING_REGISTRATION_ENABLED: &str = "registration_enabled";

/// The role a user has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Admin,
}

impl Role {
    /// The value as stored in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::User => "User",
            Role::Admin => "Admin",
        }
    }

    /// Parses a database value into a [`Role`].
    pub fn parse(value: &str) -> Option<Role> {
        match value {
            "User" => Some(Role::User),
            "Admin" => Some(Role::Admin),
            _ => None,
        }
    }
}

/// A user row as stored in the database.
pub struct UserRecord {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub role: Role,
}

fn map_user_row(
    row: Option<(Uuid, String, String, String)>,
) -> Option<UserRecord> {
    row.and_then(|(id, username, password_hash, role)| {
        Some(UserRecord {
            id,
            username,
            password_hash,
            role: Role::parse(&role)?,
        })
    })
}

/// A page of users as returned by [`DbHandle::list_users`].
pub struct UserPage {
    pub users: Vec<UserRecord>,
    /// Total number of users matching the search (across all pages).
    pub total: u64,
}

/// Counts admin users, usable with a connection or inside a transaction.
async fn count_admins<'c, E>(conn: E) -> Result<i64, sqlx::Error>
where
    E: sqlx::Executor<'c, Database = sqlx::Sqlite>,
{
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = ?")
        .bind(Role::Admin.as_str())
        .fetch_one(conn)
        .await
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

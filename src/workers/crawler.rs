//! The crawler serves to index the cabinets.
//!
//! The general folder structure is:
//! ```
//! [cabinet_room]
//!     [cabinets]
//!         settings.toml
//!         shelve
//!             [Bundles]
//!                 .holding.toml
//!                 [Asset Files]
//!                 ReadMe.md
//!                 License.md
//!         ingest
//!             [Zips/Files to be added]
//!         handout
//!             [symlink or copy of asset bundles, request by user]
//! ```
//!
//! The settings.toml within each cabinet may change the path of the shelve, ingest and handout
//! (including mapping the shelve to the cabinet folder and or disabling the ingest and handout).
//!
//! The .holding.toml can similarly override paths for the ReadMe and License files, 
//! also holds name, category, tags, image links/paths, etc.
//!
//! While we cache all this information in the database, the source of truth is the file system,
//! which is why we need to crawl regularly

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use tokio::{fs::{self, File}, io::AsyncWriteExt};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::{AppState, db::{CabinetRecord, CheckSumHash}};

const SETTINGS_FILE: &str = "settings.toml";
const SETTINGS_EXAMPLE_FILE: &str = "settings.toml.example";
const DEFAULT_SHELVE_DIR: &str = "shelve";
const DEFAULT_INGEST_DIR: &str = "ingest";
const DEFAULT_HANDOUT_DIR: &str = "handout";

/// The settings.toml of a cabinet. Mirrors the file layout described at the top of this module.
///
/// Paths are resolved relative to the cabinet folder, and may point anywhere,
/// including back into the cabinet folder itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CabinetSettings {
    /// Optional display name. Defaults to the name of the cabinet folder.
    pub name: Option<String>,
    pub shelve_path: PathBuf,
    pub ingest_path: Option<PathBuf>,
    pub handout_path: Option<PathBuf>,
}


impl Default for CabinetSettings {
    fn default() -> Self {
        Self {
            name: None,
            // The shelve is always available, ingest and handout are enabled when set
            shelve_path: PathBuf::from(DEFAULT_SHELVE_DIR),
            ingest_path: Some(PathBuf::from(DEFAULT_INGEST_DIR)),
            handout_path: Some(PathBuf::from(DEFAULT_HANDOUT_DIR)),
        }
    }
}

/// The default settings.toml.example placed into uninitialized cabinets.
const SETTINGS_EXAMPLE: &str = r#"# Cabinet settings

# Optional display name, defaults to the name of the cabinet folder.
# name = "My Cabinet"

# Path of the shelve folder. Defaults to "shelve", relative to the cabinet
# folder. It may also point back into the cabinet folder itself.
shelve_path = "./shelve"

# The ingest folder holds zips/files waiting to be added to the shelve.
ingest_path = "./ingest"

# The handout folder holds copies/symlinks of asset bundles, requested by users.
handout_path = "./handout"
"#;

/// This crawler goes through the room folder and compares the contained cabinets against the
/// database. 
///
/// If they exist in the db, then it checks the settings.toml, and sees if it matches the cached
/// data.
///
/// If not present in the db, then read the settings.toml and add it accordingly.
/// It will create the folders if not, but if this fails (or the access test), then the cabinet is
/// flagged as not initalized
///
/// If not present in the DB, and the cabinet folder is empty, then it will create the folder
/// structure within it, and add it to the DB
///
/// If not present in the DB, and there is no settings.toml, 
/// then also flag it in as not initalized, and add a settings.toml.example to the cabinet.
///
///
/// The room crawler does not crawle individual cabinets, it will delegate this to the cabinet
/// crawler
pub async fn room_crawler(state: Arc<AppState>) {
    info!("Crawling cabinet room: {}", state.room_folder.display());

    let mut entries = match fs::read_dir(&state.room_folder).await {
        Ok(entries) => entries,
        Err(err) => {
            error!("Failed to read cabinet room folder: {}", err);
            return;
        }
    };



    // The ids of all cabinets found during this crawl, used afterwards to
    // flag missing cabinets in the database as uninitialized.
    let mut found_ids: Vec<Uuid> = Vec::new();

    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();

        let is_dir = match entry.file_type().await {
            Ok(file_type) => file_type.is_dir(),
            Err(err) => {
                warn!("Failed to read entry {} in cabinet room: {}", path.display(), err);
                continue;
            }
        };

        if !is_dir {
            debug!("Skipping non-directory {} in cabinet room", path.display());
            continue;
        }

        match crawl_cabinet(state.clone(), path.clone()).await {
            Ok(id) => found_ids.push(id),
            Err(err) => error!("Failed to crawl cabinet {}: {}", path.display(), err)
        };
    }

    // Cabinets in the database that were not found in this crawl
    // have gone missing and are flagged as uninitialized.
    if let Err(err) = state.db.mark_missing_cabinets_uninitialized(&found_ids).await {
        error!("Failed to flag missing cabinets as uninitialized: {}", err);
    }

    info!("Cabinet room crawl finished");
}

/// Crawl a single cabinet folder, comparing it against the database.
///
/// Errors here are logged by the room crawler and do not stop the crawl.
async fn crawl_cabinet(
    state: Arc<AppState>,
    cabinet_path: PathBuf,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let path_str = cabinet_path.to_string_lossy().to_string();

    let existing = state.db.get_cabinet_by_path(&path_str).await?;

    match existing {
        Some(record) => {
            let id = record.id.clone();
            check_existing_cabinet(&state, record).await;
            Ok(id)
        }
        None => {
            add_cabinet(&state, &cabinet_path).await.map_err(|err| {
                error!("Failed to add cabinet {}: {}", path_str, err);
                err}
            )
        }
    }
}

/// An existing cabinet is up to date as long as its settings.toml still hashes to the cached one.
async fn check_existing_cabinet(
    state: &Arc<AppState>,
    record: CabinetRecord,
) {
    let settings_path = Path::new(&record.path).join(SETTINGS_FILE);

    let (settings, hash) = match read_settings_file(&settings_path).await {
        Ok(res) => res,
        Err(err) => {
            warn!("Cabinet {} is missing a readable {}: {}",
                record.name, SETTINGS_FILE, err);
            if record.initialized
                && let Err(err) = state.db.update_cabinet(
                    record.id, &record.name, &String::new(), false,
                ).await {
                    error!("Failed to flag cabinet {} as uninitialized: {}", record.path, err);
                }
            return;
        }
    };

    if hash == record.settings_hash {
        debug!("Cabinet {} settings are up to date", record.name);
        return;
    }

    info!("Cabinet {} settings changed, updating cache", record.name);

    let name = settings
        .name
        .unwrap_or_else(|| folder_name(Path::new(&record.path)));

    if let Err(err) = state.db.update_cabinet(
        record.id, &name, &hash, record.initialized,
    ).await {
        error!("Failed to update cached settings of cabinet {}: {}", record.path, err);
    }
}

/// Add a new cabinet folder to the database, setting up the folder structure if needed.
async fn add_cabinet(
    state: &Arc<AppState>,
    cabinet_path: &Path,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let path_str = cabinet_path.to_string_lossy().to_string();
    let settings_path = cabinet_path.join(SETTINGS_FILE);

    let source = if settings_path.exists() {
        // The cabinet declares itself: parse its settings, or flag it as uninitialized.
        read_settings_file(&settings_path).await.map_err(|err|
            warn!("Failed to parse {} of cabinet {}: {}",
                    SETTINGS_FILE, path_str, err)
        ).ok()
    } else {
        match is_empty_dir(cabinet_path).await {
            Ok(true) => {
                info!("Empty Cabinet {} found, initalizing with default settings", path_str);
                // An empty folder is a fresh cabinet: create the default structure.
                if let Err(e) = write_settings_example(cabinet_path, false).await {
                    warn!("Cabinet {} failed to be initialized: Unable to create {} file: {}",
                        path_str, SETTINGS_FILE, e.to_string());
                    None
                } else {
                    // We abuse the ensure_subfolders to create the folders
                    read_settings_file(&settings_path).await.map_err(|err|
                        warn!("Failed to parse {} of cabinet {}: {}",
                                SETTINGS_FILE, path_str, err)
                    ).ok()
                }
            },
            Ok(false) => {
                // A non-empty folder without settings.toml is not initialized.
                // Leave an example behind for the user.
                write_settings_example(cabinet_path, true).await?;

                warn!("Cabinet {} has no {}, flagging as uninitialized",
                    path_str, SETTINGS_FILE);
                None
            },
            Err(e) => {
                warn!("Cabinet {} has failed to be read, flagging as uninitialized: {}",
                    path_str, e.to_string());
                None
            }
        }
    };

    match source {
        Some((settings, hash)) => {
            // Even with settings, the folders might be missing or inaccessible.
            let initialized = match ensure_subfolders(cabinet_path, &settings).await {
                Ok(()) => true,
                Err(err) => {
                    warn!("Cabinet {} has missing or inaccessible folders: {}",
                        path_str, err);
                    false
                }
            };

            let name = settings
                .name
                .unwrap_or_else(|| folder_name(cabinet_path));
            let id = Uuid::new_v4();

            if let Err(err) = state.db.create_cabinet(
                id, &name, &path_str, &hash, initialized,
            ).await {
                error!("Failed to add cabinet {} to the database: {}", path_str, err);
                return Err(err.into());
            }

            info!("Added cabinet {} as {}",
                path_str, if initialized { "initialized" } else { "uninitialized" });

            Ok(id)
        }
        None => {
            let name = folder_name(cabinet_path);
            let id = Uuid::new_v4();

            if let Err(err) = state.db.create_cabinet(
                id, &name, &path_str, &String::new(), false,
            ).await {
                error!("Failed to add cabinet {} to the database: {}", path_str, err);
                return Err(err.into());
            }

            info!("Added cabinet {} as uninitialized", path_str);

            Ok(id)
        }
    }
}

/// Reads a settings file into a string.
async fn read_settings_file(path: &Path) -> Result<(CabinetSettings,CheckSumHash), Box<dyn std::error::Error + Send + Sync>> {
    let raw = fs::read_to_string(path).await?;
    let settings = toml::from_str::<CabinetSettings>(&raw)?;

    Ok((settings, content_hash(raw.as_str())))
}

/// Writes a settings.toml.example into the cabinet, unless one already exists.
async fn write_settings_example(
    cabinet_path: &Path,
    is_example: bool
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let path = cabinet_path.join(
        if is_example { SETTINGS_EXAMPLE_FILE } else { SETTINGS_FILE });

    // We let the other run into an error to return upwards
    if is_example && path.exists() {
        return Ok(());
    }

    let text = format!("{}{}",
        if is_example {  
        "# Check the values, then rename this file to settings.toml to enable this cabinet.\n\n"
        } else { "" },
       SETTINGS_EXAMPLE);
    
    let mut file = File::create_new(path).await?;
    
    file.write_all(text.as_bytes()).await?;
    debug!("Wrote {} to {}",
        if is_example { SETTINGS_EXAMPLE_FILE } else { SETTINGS_FILE }
        , cabinet_path.display());

    Ok(())
}

/// Creates the shelve, ingest and handout folders of a cabinet if they are missing,
/// and verifies they are accessible (as a write test on the shelve folder).
async fn ensure_subfolders(
    cabinet_path: &Path,
    settings: &CabinetSettings,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let shelve = cabinet_path.join(&settings.shelve_path);
    fs::create_dir_all(&shelve).await?;

    // Access test: make sure we can write into the shelve folder.
    let probe = shelve.join(".access_probe");
    fs::write(&probe, []).await?;
    fs::remove_file(&probe).await?;

    if let Some(path) = &settings.ingest_path {
        let ingest = cabinet_path.join(path);
        fs::create_dir_all(&ingest).await?;
    }

    if let Some(path) = &settings.handout_path {
        let handout = cabinet_path.join(path);
        fs::create_dir_all(&handout).await?;
    }

    Ok(())
}

/// Whether the cabinet folder contains no entries at all.
async fn is_empty_dir(path: &Path) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let mut entries = fs::read_dir(path).await?;
    Ok(entries.next_entry().await?.is_none())
}

/// The name of the cabinet folder, used as the default display name.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// A simple FNV-1a 64 bit hash of the settings file contents,
/// used to detect changes between crawls.
fn content_hash(data: &str) -> CheckSumHash {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;

    let mut hash = FNV_OFFSET;
    for byte in data.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    format!("{hash:016x}")
}

-- Cabinets, indexed by the room crawler.
-- `settings` holds the serialized settings.toml contents, and
-- `settings_hash` a hash of the raw file, so re-crawls can detect changes.
CREATE TABLE IF NOT EXISTS cabinets (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    path TEXT NOT NULL UNIQUE,
    settings_hash TEXT NOT NULL,
    initialized BOOLEAN NOT NULL DEFAULT 0,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

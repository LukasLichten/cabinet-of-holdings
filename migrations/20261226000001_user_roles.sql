-- User roles and a key/value settings store.
ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'User'
    CHECK (role IN ('User', 'Admin'));

-- The first registered user becomes the admin, as long as no admin exists yet.
UPDATE users SET role = 'Admin'
WHERE id = (SELECT id FROM users ORDER BY created_at ASC, id ASC LIMIT 1)
  AND NOT EXISTS (SELECT 1 FROM users WHERE role = 'Admin');

-- Key/value settings (e.g. whether new registrations are open).
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
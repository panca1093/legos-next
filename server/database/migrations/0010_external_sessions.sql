CREATE TABLE external_sessions (
    path TEXT PRIMARY KEY,
    mtime INTEGER NOT NULL,
    size INTEGER NOT NULL,
    id TEXT NOT NULL,
    engine TEXT NOT NULL,
    title TEXT NOT NULL,
    snippet TEXT NOT NULL,
    cwd TEXT NOT NULL,
    messages INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX external_sessions_updated ON external_sessions (updated_at DESC);

-- Every native session id Legos ever used; engine_sessions keeps only the latest one per chat and agent.
CREATE TABLE started_native_ids (native_id TEXT PRIMARY KEY);
INSERT OR IGNORE INTO started_native_ids SELECT native_id FROM engine_sessions;

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE pair_codes (hash TEXT PRIMARY KEY, expires_at INTEGER NOT NULL);
CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    hash TEXT UNIQUE NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    terminal INTEGER NOT NULL,
    last_seen_at TEXT,
    revoked_at TEXT
);
CREATE TABLE stream_tickets (
    hash TEXT PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES devices(id),
    target TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX stream_tickets_expiry ON stream_tickets(expires_at);
CREATE TABLE entities (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    parent TEXT NOT NULL DEFAULT '',
    data TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX entities_kind_parent ON entities(kind, parent, id);
CREATE TABLE engine_probes (engine_id TEXT PRIMARY KEY, result TEXT NOT NULL);
CREATE TABLE engine_sessions (
    chat_id TEXT NOT NULL REFERENCES entities(id),
    agent_id TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    engine_key TEXT NOT NULL,
    native_id TEXT NOT NULL,
    PRIMARY KEY(chat_id, agent_id)
);
CREATE TABLE messages (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL,
    chat_id TEXT NOT NULL REFERENCES entities(id),
    data TEXT NOT NULL
);
CREATE INDEX messages_chat_seq ON messages(chat_id, seq);
CREATE TABLE attachments (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    group_index INTEGER NOT NULL,
    path TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY(message_id, group_index, path)
);
CREATE TABLE events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    topic TEXT NOT NULL,
    type TEXT NOT NULL,
    data TEXT NOT NULL,
    at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX events_at ON events(at);
CREATE TABLE idempotency (
    device_id TEXT NOT NULL REFERENCES devices(id),
    key TEXT NOT NULL,
    path TEXT NOT NULL,
    request TEXT NOT NULL,
    response TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    PRIMARY KEY(device_id, key)
);
CREATE VIRTUAL TABLE memory_vec USING vec0(note_id INTEGER PRIMARY KEY, scope_key TEXT, embedding float[384]);

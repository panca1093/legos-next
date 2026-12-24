CREATE TABLE pair_requests (
    id TEXT PRIMARY KEY,
    secret_hash TEXT NOT NULL,
    device_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    code TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    state TEXT NOT NULL,
    token TEXT,
    device_id TEXT
);

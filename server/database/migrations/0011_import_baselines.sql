-- What both sides held when an import was verified. Hashes stay in this table and never reach a response.
CREATE TABLE import_baselines (
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    harness TEXT NOT NULL,
    path TEXT NOT NULL,
    key TEXT NOT NULL,
    source_hash TEXT NOT NULL,
    studio_hash TEXT NOT NULL,
    PRIMARY KEY (kind, id, source_id)
);

CREATE TABLE harness_ledger (
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    harness TEXT NOT NULL,
    file TEXT NOT NULL,
    key TEXT NOT NULL,
    hash TEXT NOT NULL,
    PRIMARY KEY (kind, id, harness)
);

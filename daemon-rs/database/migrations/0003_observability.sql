CREATE INDEX IF NOT EXISTS entities_runs_at ON entities (
    coalesce(json_extract(data, '$.created_at'), json_extract(data, '$.started_at'))
) WHERE kind='run';

CREATE TABLE IF NOT EXISTS activity (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    space_id TEXT NOT NULL DEFAULT '',
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    at TEXT NOT NULL,
    data TEXT
);

ALTER TABLE engine_sessions ADD COLUMN cumulative_cost INTEGER;

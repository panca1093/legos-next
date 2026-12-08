-- activity and runs: owned by one workstream; add only IF NOT EXISTS statements
CREATE TABLE IF NOT EXISTS activity(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE, space_id TEXT, actor TEXT, action TEXT, entity TEXT, entity_id TEXT, at INTEGER, data TEXT);
CREATE INDEX IF NOT EXISTS activity_space_idx ON activity(space_id, seq);
CREATE TABLE IF NOT EXISTS turn_runs(id TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE VIEW IF NOT EXISTS all_runs AS SELECT id, data FROM runs UNION ALL SELECT id, data FROM turn_runs;

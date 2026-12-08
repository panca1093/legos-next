CREATE TABLE IF NOT EXISTS skill_inputs(id TEXT PRIMARY KEY, slug TEXT NOT NULL, name TEXT NOT NULL, text TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS skill_inputs_slug ON skill_inputs(slug);

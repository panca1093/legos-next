CREATE TABLE IF NOT EXISTS memory_notes(id TEXT PRIMARY KEY, parent TEXT NOT NULL, state TEXT NOT NULL, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS memory_notes_scope ON memory_notes(parent, state);
CREATE VIRTUAL TABLE IF NOT EXISTS memory_vec USING vec0(note_id INTEGER PRIMARY KEY, scope_key TEXT, embedding float[384]);

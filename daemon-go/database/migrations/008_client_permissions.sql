CREATE TABLE IF NOT EXISTS permission_rules(
	id TEXT PRIMARY KEY,
	agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
	space_id TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
	source_id TEXT NOT NULL,
	engine_id TEXT NOT NULL,
	tool_kind TEXT NOT NULL,
	pattern TEXT NOT NULL,
	input_hash TEXT NOT NULL,
	created_at TEXT NOT NULL,
	UNIQUE(agent_id,space_id,source_id,engine_id,tool_kind,input_hash)
);
CREATE INDEX IF NOT EXISTS messages_session_seq ON messages(session_id,seq);
CREATE INDEX IF NOT EXISTS permissions_session_state ON permissions(session_id,state);

CREATE TABLE IF NOT EXISTS span_context(
	id TEXT PRIMARY KEY REFERENCES spans(id) ON DELETE CASCADE,
	goal_id TEXT NOT NULL,
	issue_id TEXT NOT NULL,
	start_ms INTEGER NOT NULL,
	status TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS span_context_goal_start ON span_context(goal_id,start_ms);

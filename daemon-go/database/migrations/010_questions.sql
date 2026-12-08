CREATE TABLE IF NOT EXISTS questions(
	id TEXT PRIMARY KEY,
	session_id TEXT NOT NULL REFERENCES sessions(id),
	issue_id TEXT NOT NULL,
	state TEXT NOT NULL,
	data TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS questions_pending
	ON questions(session_id,issue_id) WHERE state='pending';

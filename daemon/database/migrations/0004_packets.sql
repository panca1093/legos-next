CREATE TABLE IF NOT EXISTS packets (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    type TEXT NOT NULL,
    from_kind TEXT NOT NULL,
    from_agent_id TEXT,
    to_kind TEXT NOT NULL,
    to_agent_id TEXT,
    goal_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    data TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS packets_goal_seq ON packets(goal_id, seq);
CREATE INDEX IF NOT EXISTS packets_space_seq ON packets(space_id, seq);
CREATE INDEX IF NOT EXISTS packets_status_seq ON packets(status, seq);

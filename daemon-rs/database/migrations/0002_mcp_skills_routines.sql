CREATE TABLE IF NOT EXISTS skill_versions (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    slug TEXT NOT NULL,
    hash TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'General',
    version TEXT NOT NULL DEFAULT '1.0.0',
    trigger TEXT NOT NULL DEFAULT 'On agent invocation',
    trust TEXT NOT NULL,
    source TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(slug, hash)
);

CREATE TABLE IF NOT EXISTS skill_settings (
    slug TEXT PRIMARY KEY,
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS skill_confirmations (
    agent_id TEXT NOT NULL,
    slug TEXT NOT NULL,
    hash TEXT NOT NULL,
    PRIMARY KEY(agent_id, slug, hash)
);

CREATE TABLE IF NOT EXISTS skill_inputs (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    text TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS skill_inputs_slug ON skill_inputs(slug);

CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    issue_id TEXT,
    session_id TEXT,
    agent_id TEXT NOT NULL,
    wake_reason TEXT,
    engine TEXT,
    stop_reason TEXT,
    usage TEXT,
    skills TEXT,
    elapsed_ms INTEGER,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS runs_agent_id ON runs(agent_id, created_at);

CREATE TABLE IF NOT EXISTS activity (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL,
    space_id TEXT NOT NULL DEFAULT '',
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    at TEXT NOT NULL,
    data TEXT
);

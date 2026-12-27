-- Turns whose engine lives in the host, so that the next server goes on with them.
CREATE TABLE running_turns (
    message_id TEXT PRIMARY KEY,
    -- What the next server needs to know of the turn.
    data TEXT NOT NULL,
    -- The last line of the engine that the message holds, and what was measured up to there.
    heard INTEGER NOT NULL,
    stats TEXT NOT NULL DEFAULT '{}'
);

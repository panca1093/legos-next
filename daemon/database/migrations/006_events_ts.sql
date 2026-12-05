CREATE TABLE IF NOT EXISTS event_times(seq INTEGER PRIMARY KEY, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS event_times_at ON event_times(at);
INSERT OR IGNORE INTO event_times(seq, at) SELECT seq, CAST(strftime('%s','now') AS INTEGER) FROM events;
CREATE TRIGGER IF NOT EXISTS events_stamp AFTER INSERT ON events BEGIN
  INSERT OR REPLACE INTO event_times(seq, at) VALUES (NEW.seq, CAST(strftime('%s','now') AS INTEGER));
END;

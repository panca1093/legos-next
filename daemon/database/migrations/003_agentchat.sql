CREATE TABLE IF NOT EXISTS agent_chats(id TEXT PRIMARY KEY, agent_id TEXT UNIQUE NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agent_chat_messages(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE NOT NULL, chat_id TEXT NOT NULL REFERENCES agent_chats(id), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agent_chat_idempotency(chat_id TEXT NOT NULL REFERENCES agent_chats(id), device_id TEXT NOT NULL, key TEXT NOT NULL, text TEXT NOT NULL, response TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(chat_id,device_id,key));
CREATE TABLE IF NOT EXISTS agent_chat_engine_sessions(session_id TEXT NOT NULL REFERENCES agent_chats(id), agent_id TEXT NOT NULL, native_id TEXT NOT NULL, PRIMARY KEY(session_id,agent_id));

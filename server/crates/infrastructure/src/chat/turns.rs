//! The turns that run now, and the messages that wait for one. Kept in memory only.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use domain::chat::{Running, chat_taken, may_start};
use domain::{Error, Kind, Result};
use tokio::sync::watch;

/// A chat and an agent.
pub type Key = (String, String);

/// A message that waits.
pub trait Queued {
    fn chat_id(&self) -> &str;
    fn agent_id(&self) -> &str;
    fn message_id(&self) -> &str;
}

struct Active {
    /// Tells this turn from the next one of the same agent in the same chat.
    number: u64,
    engine: String,
    stop: watch::Sender<bool>,
    waiting: bool,
    /// Its engine goes on without this server.
    survives: bool,
    memory: Option<Arc<application::memory::Turn>>,
}

type Actives = Arc<Mutex<HashMap<Key, Active>>>;

fn running(active: &HashMap<Key, Active>) -> impl Iterator<Item = Running<'_>> + Clone {
    active.iter().map(|((chat, agent), turn)| Running {
        chat,
        agent,
        engine: &turn.engine,
    })
}

pub struct Turns<Q> {
    active: Actives,
    queued: Mutex<HashMap<Key, VecDeque<Q>>>,
    /// Changed only while `active` is locked.
    closed: AtomicBool,
    waits: Arc<()>,
    started: AtomicU64,
}

impl<Q> Default for Turns<Q> {
    fn default() -> Self {
        Self {
            active: Default::default(),
            queued: Default::default(),
            closed: Default::default(),
            waits: Default::default(),
            // Not from 0: a number shown before a crash must not name a turn after it.
            started: AtomicU64::new(
                std::time::UNIX_EPOCH
                    .elapsed()
                    .map_or(0, |since| since.as_micros() as u64),
            ),
        }
    }
}

/// The place a turn holds. It is free again when this is dropped.
pub struct Slot {
    active: Actives,
    key: Key,
    pub stop: watch::Receiver<bool>,
}

impl Slot {
    pub fn key(&self) -> &Key {
        &self.key
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            active.remove(&self.key);
        }
    }
}

impl<Q: Queued> Turns<Q> {
    pub fn take_slot(
        &self,
        chat: &str,
        agent: &str,
        read_only: bool,
        engine: String,
    ) -> Result<Slot> {
        let mut active = self.active.lock().map_err(|_| Error::internal())?;
        if self.closed.load(Ordering::Relaxed) {
            return Err(Error::new(Kind::ShuttingDown, "Studio is stopping"));
        }
        may_start(running(&active), chat, agent, read_only, &engine)?;
        let key = (chat.to_owned(), agent.to_owned());
        let (stop, rx) = watch::channel(false);
        active.insert(
            key.clone(),
            Active {
                number: self.started.fetch_add(1, Ordering::Relaxed),
                engine,
                stop,
                waiting: false,
                survives: false,
                memory: None,
            },
        );
        Ok(Slot {
            active: self.active.clone(),
            key,
            stop: rx,
        })
    }

    /// Every waiting message holds one, so it also counts between leaving the queue and its turn.
    pub fn ticket(&self) -> Arc<()> {
        self.waits.clone()
    }

    /// Lets no new turn start, if `allowed` agrees with the ids of those that run or wait now. For a
    /// server that comes back only those count that do not survive it.
    pub fn close(
        &self,
        comes_back: bool,
        allowed: impl FnOnce(Vec<String>) -> Result<()>,
    ) -> Result<()> {
        let active = self.active.lock().map_err(|_| Error::internal())?;
        let mut ids: Vec<String> = active
            .values()
            .filter(|turn| !(comes_back && turn.survives))
            .map(|turn| format!("turn_{}", turn.number))
            .collect();
        if ids.is_empty() && Arc::strong_count(&self.waits) > 1 {
            ids.push("queued".into());
        }
        allowed(ids)?;
        self.closed.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn taken(&self, chat: &str, agent: &str, read_only: bool) -> bool {
        self.active
            .lock()
            .is_ok_and(|active| chat_taken(running(&active), chat, agent, read_only))
    }

    pub fn agent_running(&self, chat: &str, agent: &str) -> bool {
        self.taken(chat, agent, false)
    }

    pub fn busy(&self, chat: &str) -> bool {
        self.active
            .lock()
            .is_ok_and(|active| active.keys().any(|(id, _)| id == chat))
    }

    pub fn enqueue(&self, turn: Q) -> Result<()> {
        let key = (turn.chat_id().to_owned(), turn.agent_id().to_owned());
        let mut queued = self.queued.lock().map_err(|_| Error::internal())?;
        queued.entry(key).or_default().push_back(turn);
        Ok(())
    }

    pub fn take_queued(&self, chat: &str, agent: &str) -> Vec<Q> {
        let Ok(mut queued) = self.queued.lock() else {
            return vec![];
        };
        queued
            .remove(&(chat.to_owned(), agent.to_owned()))
            .map(|items| items.into_iter().collect())
            .unwrap_or_default()
    }

    pub fn cancel_queued(&self, chat: &str, message: &str) -> bool {
        let Ok(mut queued) = self.queued.lock() else {
            return false;
        };
        let mut found = false;
        queued.retain(|(chat_id, _), items| {
            if chat_id == chat
                && let Some(pos) = items.iter().position(|item| item.message_id() == message)
            {
                items.remove(pos);
                found = true;
            }
            !items.is_empty()
        });
        found
    }

    pub fn status(&self, agent: &str) -> &'static str {
        let Ok(active) = self.active.lock() else {
            return "idle";
        };
        let turns = active
            .iter()
            .filter(|((_, id), _)| id == agent)
            .map(|(_, value)| value);
        let mut working = false;
        for turn in turns {
            if turn.waiting {
                return "waiting";
            }
            working = true;
        }
        if working { "working" } else { "idle" }
    }

    fn change(&self, chat: &str, agent: &str, change: impl FnOnce(&mut Active)) {
        if let Ok(mut active) = self.active.lock()
            && let Some(turn) = active.get_mut(&(chat.to_owned(), agent.to_owned()))
        {
            change(turn);
        }
    }

    pub fn memory(&self, chat: &str, agent: &str) -> Option<Arc<application::memory::Turn>> {
        self.active
            .lock()
            .ok()?
            .get(&(chat.to_owned(), agent.to_owned()))?
            .memory
            .clone()
    }

    pub fn set_memory(
        &self,
        chat: &str,
        agent: &str,
        memory: Option<Arc<application::memory::Turn>>,
    ) {
        self.change(chat, agent, |turn| turn.memory = memory);
    }

    pub fn waiting(&self, chat: &str, agent: &str, waiting: bool) {
        self.change(chat, agent, |turn| turn.waiting = waiting);
    }

    pub fn survives(&self, chat: &str, agent: &str) {
        self.change(chat, agent, |turn| turn.survives = true);
    }

    pub fn stop(&self, chat: &str) {
        if let Ok(active) = self.active.lock() {
            for ((id, _), item) in &*active {
                if id == chat {
                    item.stop.send_replace(true);
                }
            }
        }
    }

    pub fn stop_all(&self) {
        if let Ok(active) = self.active.lock() {
            for item in active.values() {
                item.stop.send_replace(true);
            }
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.lock().map_or(0, |active| active.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Message;

    impl Queued for Message {
        fn chat_id(&self) -> &str {
            "chat"
        }
        fn agent_id(&self) -> &str {
            "agent"
        }
        fn message_id(&self) -> &str {
            "message"
        }
    }

    #[test]
    fn no_turn_starts_after_a_stop_was_agreed_and_a_refused_stop_changes_nothing() {
        let turns = Turns::<Message>::default();
        let start = |chat| turns.take_slot(chat, "agent", false, "engine".into());
        let Ok(first) = start("one") else {
            panic!("free")
        };
        let refused = turns.close(false, |running| {
            assert!(matches!(&running[..], [id] if id.starts_with("turn_")));
            Err(Error::new(Kind::ConfirmationRequired, "running"))
        });
        assert!(refused.is_err());
        drop(first);
        assert!(start("one").is_ok(), "still open");

        let ticket = turns.ticket();
        let mut waiting = vec![];
        let _ = turns.close(false, |running| {
            waiting = running;
            Err(Error::new(Kind::ConfirmationRequired, "a message waits"))
        });
        assert_eq!(waiting, ["queued"]);
        drop(ticket);

        turns
            .close(false, |running| {
                assert!(running.is_empty());
                Ok(())
            })
            .unwrap();
        let kind = start("two").err().map(|error| error.kind);
        assert_eq!(kind, Some(Kind::ShuttingDown));
    }
}

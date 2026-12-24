//! How much of a plan is used, remembered between the questions to the engines.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use domain::engines::{Engine, Event, PollResult, UsageItem, apply_poll};
use domain::{Error, Kind, Result};

use crate::ports::{Database, Events, Moment, Transaction};

const COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Usage {
    items: Mutex<HashMap<String, UsageItem>>,
    asked_for: Mutex<Option<Instant>>,
}

type Polled = Vec<(String, PollResult)>;

/// Puts back what an update replaced, unless it was saved. Otherwise the next one would see no
/// change, and clients would never hear of it.
struct Undo<'a> {
    usage: &'a Usage,
    old: Vec<(String, Option<UsageItem>)>,
}

impl Drop for Undo<'_> {
    fn drop(&mut self) {
        let Ok(mut items) = self.usage.items.lock() else {
            return;
        };
        for (id, old) in self.old.drain(..).rev() {
            match old {
                Some(old) => items.insert(id, old),
                None => items.remove(&id),
            };
        }
    }
}

impl Usage {
    /// A person may ask for fresh numbers only so often.
    pub fn allow_refresh(&self, now: Instant) -> Result<()> {
        let mut last = self.asked_for.lock().map_err(|_| Error::internal())?;
        if last.is_some_and(|last| now.saturating_duration_since(last) < COOLDOWN) {
            let detail = "Usage can be refreshed at most once every 30 seconds";
            return Err(Error::new(Kind::RateLimited, detail));
        }
        *last = Some(now);
        Ok(())
    }

    pub fn missing(&self, engines: &[Engine]) -> Result<Vec<Engine>> {
        let items = self.items.lock().map_err(|_| Error::internal())?;
        Ok(engines
            .iter()
            .filter(|engine| !items.contains_key(&engine.id()))
            .cloned()
            .collect())
    }

    /// Adds first answers. An engine that was answered meanwhile keeps the fresher one.
    pub fn fill(&self, polled: Polled, now: &str) -> Result<()> {
        let mut items = self.items.lock().map_err(|_| Error::internal())?;
        for (id, result) in polled {
            items
                .entry(id.clone())
                .or_insert_with(|| apply_poll(None, &id, result, now.into()));
        }
        Ok(())
    }

    /// Takes in new answers and tells clients what changed. Returns whether something did.
    pub async fn update(
        &self,
        db: &impl Database<Tx: Moment + Events<Event>>,
        polled: Polled,
    ) -> Result<bool> {
        // The write lock of the transaction keeps two updates in order.
        let mut tx = db.begin().await?;
        let now = tx.now();
        let mut changed = vec![];
        let mut undo = Undo {
            usage: self,
            old: vec![],
        };
        {
            let mut items = self.items.lock().map_err(|_| Error::internal())?;
            for (id, result) in polled {
                let old = items.get(&id);
                let new = apply_poll(old, &id, result, now.clone());
                if old.is_none_or(|old| !old.same_data(&new)) {
                    changed.push(new.clone());
                }
                undo.old.push((id.clone(), items.insert(id, new)));
            }
        }
        let told = !changed.is_empty();
        for item in changed {
            tx.publish(&Event::Usage(item)).await?;
        }
        tx.commit().await?;
        undo.old.clear();
        Ok(told)
    }

    /// The items of these engines and the newest event. The event is read first, so a client may
    /// get a change twice, but never misses one.
    pub async fn shown(
        &self,
        db: &impl Database<Tx: Moment>,
        engines: &[Engine],
    ) -> Result<(Vec<UsageItem>, i64)> {
        let head = db.read().await?.head().await?;
        let items = self.items.lock().map_err(|_| Error::internal())?;
        let shown = engines
            .iter()
            .filter_map(|engine| items.get(&engine.id()).cloned())
            .collect();
        Ok((shown, head))
    }
}

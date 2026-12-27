//! One driver per goal: asking to drive a goal that is being driven makes its driver look again.

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct Drivers(Mutex<HashMap<String, bool>>);

impl Drivers {
    /// `None` when the goal has a driver already, which is then told to look again.
    pub fn claim(&self, goal: &str) -> Option<Driver<'_>> {
        let mut live = self.0.lock().ok()?;
        if let Some(again) = live.get_mut(goal) {
            *again = true;
            return None;
        }
        live.insert(goal.to_owned(), false);
        Some(Driver {
            drivers: self,
            goal: goal.to_owned(),
            done: false,
        })
    }

    pub fn is_driven(&self, goal: &str) -> bool {
        self.0.lock().is_ok_and(|live| live.contains_key(goal))
    }

    pub fn ids(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|live| live.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_idle(&self) -> bool {
        self.0.lock().is_ok_and(|live| live.is_empty())
    }

    pub fn release(&self, goal: &str) {
        if let Ok(mut live) = self.0.lock() {
            live.remove(goal);
        }
    }
}

pub struct Driver<'a> {
    drivers: &'a Drivers,
    goal: String,
    done: bool,
}

impl Driver<'_> {
    /// Whether somebody asked while it drove. If not, the goal is free as this returns.
    pub fn again(&mut self) -> bool {
        let Ok(mut live) = self.drivers.0.lock() else {
            return false;
        };
        match live.get_mut(&self.goal) {
            Some(again) if *again => {
                *again = false;
                true
            }
            _ => {
                live.remove(&self.goal);
                // Freed under this lock: a later driver may own the goal, so drop must not free it.
                self.done = true;
                false
            }
        }
    }
}

impl Drop for Driver<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.drivers.release(&self.goal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Drivers;

    #[test]
    fn a_second_call_makes_the_driver_look_again_once() {
        let drivers = Drivers::default();
        let mut first = drivers.claim("goal").expect("free");
        assert!(drivers.claim("goal").is_none());
        assert!(first.again());
        assert!(!first.again());
        let second = drivers.claim("goal").expect("free again");
        drop(first);
        assert!(
            drivers.claim("goal").is_none(),
            "the old driver freed nothing"
        );
        drop(second);
        assert!(drivers.claim("goal").is_some());
    }
}

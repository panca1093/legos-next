//! An engine that another process holds, so that it outlives this server.

use std::sync::Arc;

use tokio::sync::mpsc;

/// An engine in another process that outlives this server.
pub struct Far {
    /// Ends when the engine does.
    pub heard: mpsc::UnboundedReceiver<Heard>,
    pub hold: Arc<dyn Hold>,
}

pub enum Heard {
    Line {
        number: u64,
        line: String,
        /// It asked something, and an earlier server has answered.
        answered: bool,
        /// When the engine said it, in milliseconds, if the host tells.
        at: Option<i64>,
    },
    Complaint(String),
    /// The engine ended, at this time.
    Ended(Option<i64>),
}

pub trait Hold: Send + Sync {
    /// `answers` is the line that asked. `note` names the turn that begins, for the next server.
    fn say(&self, line: String, answers: Option<u64>, note: Option<String>);
    /// Lines up to this one are in the database.
    fn saved(&self, upto: u64);
    /// The turn is over.
    fn rest(&self);
    fn let_go(&self);
    /// The host is gone, not only the engine.
    fn lost(&self) -> bool;
    /// This server stops, so nothing more is heard here.
    fn leaving(&self) -> bool;
    /// It stops, and the engine goes on without it.
    fn goes_on(&self) -> bool;
}

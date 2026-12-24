//! Interfaces that use cases of every area share.

use std::future::Future;

use domain::Result;

pub trait Database: Send + Sync {
    type Tx: Transaction;

    /// A transaction that holds the write lock from its start.
    fn begin(&self) -> impl Future<Output = Result<Self::Tx>> + Send;

    /// A transaction that reads one snapshot and does not block writers.
    fn read(&self) -> impl Future<Output = Result<Self::Tx>> + Send;
}

/// Dropped without `commit`, everything in it is undone.
pub trait Transaction: Send {
    fn commit(self) -> impl Future<Output = Result<()>> + Send;
}

/// The moment a transaction looks at.
pub trait Moment: Send {
    /// The number of the newest event, so a client knows where to continue.
    fn head(&mut self) -> impl Future<Output = Result<i64>> + Send;
    fn now(&self) -> String;
}

/// Bytes that nobody can guess.
pub trait Random: Send + Sync {
    fn fill(&self, bytes: &mut [u8]) -> Result<()>;
}

/// Tells live clients that there are new events.
pub trait Changes: Send + Sync {
    fn notify(&self);
}

/// Events are saved by the same transaction as the data they describe.
pub trait Events<E>: Send {
    fn publish(&mut self, event: &E) -> impl Future<Output = Result<()>> + Send;
}

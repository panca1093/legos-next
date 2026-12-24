//! What chat needs from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::chat::{ExternalFilter, ExternalSession};

/// Sessions that engines ran by themselves on this machine.
pub trait Transcripts: Send + Sync {
    /// All that match, newest first. Starts a new look at the disk when the last one is old.
    fn list(
        &self,
        filter: &ExternalFilter,
    ) -> impl Future<Output = Result<Vec<ExternalSession>>> + Send;
    /// Whether a look at the disk is running.
    fn indexing(&self) -> bool;
}

/// The adapters that chat runs on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Transcripts: Transcripts;
}

//! What happens in chats and sessions.

use domain::Result;
use domain::chat::{ExternalFilter, ExternalSession};

pub mod ports;

use ports::{Adapters, Transcripts};

pub struct Chats<A: Adapters> {
    pub transcripts: A::Transcripts,
}

pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<usize>,
}

impl<A: Adapters> Chats<A> {
    pub async fn external_sessions(
        &self,
        filter: &ExternalFilter,
        offset: usize,
        limit: usize,
    ) -> Result<(Page<ExternalSession>, bool)> {
        let all = self.transcripts.list(filter).await?;
        let next = (offset + limit < all.len()).then(|| offset + limit);
        let items = all.into_iter().skip(offset).take(limit).collect();
        Ok((Page { items, next }, self.transcripts.indexing()))
    }
}

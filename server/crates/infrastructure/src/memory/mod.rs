//! Memory notes in SQLite, and the search model.

use application::memory::ports::SearchModel;
use domain::Result;

use crate::db::internal;

pub mod embed;
mod record;
mod sqlite;
pub mod vectors;

pub use sqlite::Host;

/// The search model as memory sees it.
pub struct Model(pub std::sync::Arc<embed::Embedder>);

impl SearchModel for Model {
    async fn passage(&self, text: &str) -> Result<Vec<f32>> {
        self.0.embed_passage(text).await.map_err(internal)
    }
    async fn query(&self, text: &str) -> Result<Vec<f32>> {
        self.0.embed_query(text).await.map_err(internal)
    }
    fn loaded(&self) -> bool {
        self.0.loaded()
    }
}

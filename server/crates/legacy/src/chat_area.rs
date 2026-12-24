//! The chat use cases live in the new crates; this wires them to old code.

use application::chat::Chats;
use application::chat::ports::Adapters;
use infrastructure::chat::external::LocalTranscripts;
use laravel::prelude::Router;

use crate::Daemon;

pub struct Legacy;

impl Adapters for Legacy {
    type Transcripts = LocalTranscripts;
}

pub fn cases(daemon: &Daemon) -> Chats<Legacy> {
    Chats {
        transcripts: LocalTranscripts {
            data: daemon.config.data.clone(),
        },
    }
}

pub fn routes(route: &mut Router) {
    api::chat::routes::<Legacy>(route);
}

//! One engine in the host, as the server talks to it.

use std::sync::Arc;

use super::Host;
use super::wire::ToHost;
use crate::engines::acp::Hold;

pub struct Link {
    pub(super) host: Arc<Host>,
    pub(super) id: String,
}

impl Hold for Link {
    fn say(&self, line: String, answers: Option<u64>, note: Option<String>) {
        self.host.tell(ToHost::Say {
            id: self.id.clone(),
            line,
            answers,
            note,
        });
    }

    fn saved(&self, upto: u64) {
        self.host.tell(ToHost::Saved {
            id: self.id.clone(),
            upto,
        });
    }

    fn rest(&self) {
        self.host.tell(ToHost::Rest {
            id: self.id.clone(),
        });
    }

    fn let_go(&self) {
        // A server that leaves work behind drops its engines too.
        if !self.goes_on() {
            self.host.engines.lock().unwrap().remove(&self.id);
            self.host.hang_up(&self.id);
        }
    }

    fn lost(&self) -> bool {
        self.host.is_gone()
    }

    fn leaving(&self) -> bool {
        self.host.leaving.get().is_some()
    }

    fn goes_on(&self) -> bool {
        self.host.leaving.get() == Some(&true)
    }
}

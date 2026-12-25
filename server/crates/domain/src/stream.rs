//! What a client of the event stream may follow, and when it has to start over.

/// A client this many events behind, all of them its own, is closed.
pub const BACKLOG: usize = 1024;

const TOPICS: usize = 128;

pub fn valid_topic(topic: &str) -> bool {
    topic.len() <= 64
        && (matches!(topic, "node" | "needs")
            || topic.split_once(':').is_some_and(|(kind, id)| {
                matches!(kind, "space" | "session" | "goal" | "issue" | "agent")
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }))
}

/// Only a client that follows every one of them is behind; the others skip what is not theirs.
pub fn too_slow(waiting: usize, all_followed: impl FnOnce() -> bool) -> bool {
    waiting > BACKLOG && all_followed()
}

/// Following a topic again is free; a new one needs room.
pub fn has_room(followed: usize, already: bool) -> bool {
    followed < TOPICS || already
}

/// A resume may not skip back over what was sent, or past what is still stored.
pub fn can_resume(after: i64, delivered: i64, oldest: i64, head: i64) -> bool {
    after >= delivered && after >= oldest - 1 && after <= head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_follows_known_topics_and_resumes_inside_what_is_stored() {
        assert!(valid_topic("node") && valid_topic("goal:gol_1"));
        for topic in ["goal:", "other:a", "goal:a b"] {
            assert!(!valid_topic(topic), "{topic}");
        }
        assert!(too_slow(1025, || true) && !too_slow(1024, || true) && !too_slow(1025, || false));
        assert!(has_room(127, false) && !has_room(128, false) && has_room(128, true));
        assert!(can_resume(4, 4, 5, 9) && can_resume(9, 0, 1, 9));
        assert!(!can_resume(3, 4, 1, 9) && !can_resume(3, 0, 5, 9) && !can_resume(10, 0, 1, 9));
    }
}

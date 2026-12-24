//! A note as it is stored.

use domain::memory::{Evidence, Note, Promotion, Review, Source, State};
use domain::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::db::{internal, over};

#[derive(Serialize, Deserialize)]
struct NoteRecord {
    id: String,
    // Stored beside the key, so the key is what counts.
    #[serde(default)]
    scope: String,
    scope_key: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    uses: i64,
    #[serde(default)]
    saved_by: String,
    state: String,
    #[serde(default)]
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence: Option<Evidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    promoted_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    promoted_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    promoted_at: Option<String>,
}

fn named<T: Copy>(all: &[T], name_of: fn(T) -> &'static str, name: &str) -> Result<T> {
    all.iter()
        .copied()
        .find(|value| name_of(*value) == name)
        .ok_or_else(Error::internal)
}

impl TryFrom<NoteRecord> for Note {
    type Error = Error;

    fn try_from(r: NoteRecord) -> Result<Note> {
        Ok(Note {
            id: r.id,
            scope_key: r.scope_key,
            title: r.title,
            body: r.body,
            pinned: r.pinned,
            uses: r.uses,
            saved_by: r.saved_by,
            state: named(&State::ALL, State::name, &r.state)?,
            created_at: r.created_at,
            goal_id: r.goal_id,
            source: r.source,
            evidence: r.evidence,
            review: r
                .review
                .map(|review| named(&Review::ALL, Review::name, &review))
                .transpose()?,
            promotion: r.promoted_at.map(|at| Promotion {
                from: r.promoted_from.unwrap_or_default(),
                at,
                version: r.promoted_version,
            }),
        })
    }
}

impl From<&Note> for NoteRecord {
    fn from(note: &Note) -> Self {
        let promotion = note.promotion.clone();
        Self {
            id: note.id.clone(),
            scope: note.scope().into(),
            scope_key: note.scope_key.clone(),
            title: note.title.clone(),
            body: note.body.clone(),
            pinned: note.pinned,
            uses: note.uses,
            saved_by: note.saved_by.clone(),
            state: note.state.name().into(),
            created_at: note.created_at.clone(),
            goal_id: note.goal_id.clone(),
            source: note.source.clone(),
            evidence: note.evidence.clone(),
            review: note.review.map(|review| review.name().into()),
            promoted_version: promotion.as_ref().and_then(|p| p.version),
            promoted_from: promotion.as_ref().map(|p| p.from.clone()),
            promoted_at: promotion.map(|p| p.at),
        }
    }
}

pub(super) fn read(data: &str) -> Result<Note> {
    serde_json::from_str::<NoteRecord>(data)
        .map_err(internal)?
        .try_into()
}

/// The note as JSON, written over what is stored.
pub(super) fn write(note: &Note, stored: Option<&str>) -> Result<String> {
    over(&NoteRecord::from(note), stored)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn saving_keeps_what_this_version_does_not_know() {
        let stored = r#"{"id":"mem_1","scope":"user","scope_key":"user","title":"t","body":"b","state":"saved",
            "later":1,"source":{"chat_id":"c","chat_kind":"session","turn_id":"t","later":2}}"#;
        let mut note = read(stored).unwrap();
        note.title = "new".into();
        let written: Value = serde_json::from_str(&write(&note, Some(stored)).unwrap()).unwrap();
        assert_eq!(written["title"], "new");
        assert_eq!(written["later"], 1);
        assert_eq!(written["source"]["later"], 2);
    }
}

//! The files of a message, under the names old code and tests know.

#[cfg(test)]
pub use api::chat::decode_attachments as decode;
pub use infrastructure::chat::attachments::{deliver, parts, save};

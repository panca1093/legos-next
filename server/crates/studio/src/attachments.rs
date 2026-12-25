//! The files of a message, under the names old code and tests know.

#[cfg(test)]
pub use api::chat::decode_attachments as decode;
#[cfg(test)]
pub use infrastructure::chat::attachments::deliver;
#[cfg(test)]
pub use infrastructure::chat::attachments::parts;
pub use infrastructure::chat::attachments::save;

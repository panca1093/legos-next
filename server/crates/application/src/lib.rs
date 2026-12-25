//! Use cases, and the interfaces they call outward through.

pub mod agents;
pub mod chat;
pub mod connections;
pub mod engines;
pub mod memory;
pub mod ops;
pub mod ports;
pub mod security;
pub mod spaces;
pub mod work;

use domain::{Error, Kind, Result};
use serde_json::Value;

/// Refuses a change that was made to another version than the stored one.
fn require_version(expected: Option<i64>, version: i64) -> Result<()> {
    if expected != Some(version) {
        return Err(Error::new(
            Kind::PreconditionFailed,
            "If-Match must match the current ETag",
        ));
    }
    Ok(())
}

/// A field of a request that must hold 1 to `max` characters.
pub fn required<'a>(data: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    data[key]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                format!("{key} must contain 1–{max} characters"),
            )
        })
}

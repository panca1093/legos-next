//! Engines as programs: installing, starting, signing in, and what they report.

pub mod acp;
pub mod install;
pub mod keys;
pub mod models;
mod programs;
mod redact;
pub mod session;
pub mod sign_in;
mod sqlite;
pub mod usage;

pub use programs::{EnginePrograms, is_installed};
pub use sqlite::save_probe;

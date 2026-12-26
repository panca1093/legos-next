//! Devices, how they are let in, and what they may do.

use serde::Serialize;

use crate::{Error, Kind, Result};

pub const CODE_SECONDS: i64 = 600;
pub const REQUEST_SECONDS: i64 = 300;
pub const TICKET_SECONDS: i64 = 30;
/// How old "last seen" may get before a request writes it again.
pub const SEEN_SECONDS: i64 = 60;
pub const MAX_PENDING: i64 = 50;
pub const MAX_PENDING_PER_PEER: i64 = 5;
/// The target of a ticket for the event stream.
pub const STREAM: &str = "stream";

/// The target of a ticket for one terminal.
pub fn terminal_target(id: &str) -> String {
    format!("terminal:{id}")
}

/// A paired device that presented a valid token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    /// Whether it may use terminals.
    pub terminal: bool,
}

/// A device in the list of the owner, also a revoked one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paired {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub terminal: bool,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
}

/// Plain data: a device that asks to be let in, stored, answered and announced as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairRequest {
    pub id: String,
    pub device_name: String,
    pub platform: String,
    /// Shown on both screens, to compare.
    pub code: String,
    pub requested_at: String,
    pub expires_at: String,
}

/// What is stored of a secret.
pub struct SecretHash(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Pending,
    Approved,
    Denied,
    Expired,
    Consumed,
}

impl RequestState {
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::Approved,
        Self::Denied,
        Self::Expired,
        Self::Consumed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Consumed => "consumed",
        }
    }

    /// The state at a moment: a request that waited too long has expired.
    pub fn at(self, now: &str, expires_at: &str) -> Self {
        if self == Self::Pending && expires_at <= now {
            Self::Expired
        } else {
            self
        }
    }
}

/// Plain data: a one-time code for a new device.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct PairCode {
    pub code: String,
    pub expires_at: String,
    pub qr_payload: String,
}

impl PairCode {
    pub fn new(code: String, expires_at: String, port: u16) -> Self {
        Self {
            qr_payload: format!("legos://pair?node=http%3A%2F%2F127.0.0.1%3A{port}&code={code}"),
            code,
            expires_at,
        }
    }
}

/// A token or ticket of random bytes.
pub fn token(random: [u8; 32]) -> String {
    random.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Six characters that cannot be mistaken for each other.
pub fn pair_code(random: [u8; 6]) -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    random
        .iter()
        .map(|byte| char::from(LETTERS[usize::from(byte & 31)]))
        .collect()
}

pub fn compare_code(random: [u8; 4]) -> String {
    format!("{:04}", u32::from_le_bytes(random) % 10_000)
}

/// Compares secrets in a time that does not tell where they differ.
pub fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |acc, (a, b)| acc | (a ^ b))
            == 0
}

pub fn check_platform(platform: &str) -> Result<()> {
    if matches!(platform, "macos" | "windows" | "android" | "ios" | "cli") {
        return Ok(());
    }
    Err(Error::new(Kind::Validation, "Unknown device platform"))
}

fn forbidden(detail: &str) -> Error {
    Error::new(Kind::Forbidden, detail)
}

/// Both switches must be on: the one of the node and the one of the device.
pub fn may_use_terminals(enabled: bool, allowed: bool) -> Result<()> {
    match (enabled, allowed) {
        (false, _) => Err(forbidden("terminal_disabled")),
        (_, false) => Err(forbidden("terminal_forbidden")),
        _ => Ok(()),
    }
}

impl Device {
    /// Any device may revoke itself.
    pub fn may_revoke(&self, id: &str) -> Result<()> {
        if self.id == id || self.terminal {
            return Ok(());
        }
        Err(forbidden(
            "Only a device with terminal permission may revoke another device",
        ))
    }

    pub fn may_change_devices(&self) -> Result<()> {
        if self.terminal {
            return Ok(());
        }
        Err(forbidden("Device lacks terminal permission"))
    }

    pub fn may_let_in(&self) -> Result<()> {
        if self.terminal {
            return Ok(());
        }
        Err(forbidden(
            "Only a device with terminal permission may handle pairing requests",
        ))
    }
}

/// What changed, for the event log. Never holds a token or secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Revoked { device_id: String },
    PermissionChanged { device_id: String, terminal: bool },
    Asked(PairRequest),
    Resolved { id: String, state: RequestState },
}

/// Terminals of a remote node are turned on at the node itself, never over its API.
pub fn may_set_terminal(enabled: bool, remote: bool, allowed: bool) -> Result<()> {
    if !enabled {
        return Ok(());
    }
    if remote {
        return Err(Error::new(
            Kind::Forbidden,
            "Enable remote terminals with the node CLI",
        ));
    }
    may_use_terminals(true, allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_match_only_when_all_of_them_is_the_same() {
        for (a, b, want) in [
            ("abc", "abc", true),
            ("abc", "abd", false),
            ("abc", "ab", false),
            ("", "", true),
        ] {
            assert_eq!(same_secret(a, b), want, "{a} {b}");
        }
    }

    #[test]
    fn terminals_need_both_switches() {
        for (enabled, allowed, want) in [
            (true, true, None),
            (false, true, Some("terminal_disabled")),
            (false, false, Some("terminal_disabled")),
            (true, false, Some("terminal_forbidden")),
        ] {
            let got = may_use_terminals(enabled, allowed).err();
            assert_eq!(got.as_ref().map(|e| e.detail.as_str()), want);
        }
    }

    #[test]
    fn only_a_waiting_request_expires_by_itself() {
        for (state, now, want) in [
            (RequestState::Pending, "1", RequestState::Pending),
            (RequestState::Pending, "2", RequestState::Expired),
            (RequestState::Denied, "3", RequestState::Denied),
        ] {
            assert_eq!(state.at(now, "2"), want);
        }
    }

    #[test]
    fn a_device_without_the_permission_may_only_revoke_itself() {
        let plain = Device {
            id: "dev_1".into(),
            terminal: false,
        };
        assert!(plain.may_revoke("dev_1").is_ok());
        assert!(plain.may_revoke("dev_2").is_err());
        assert!(plain.may_change_devices().is_err());
        assert!(plain.may_let_in().is_err());
    }
}

#[cfg(test)]
mod terminal_setting_tests {
    use super::*;

    #[test]
    fn a_remote_node_turns_terminals_on_only_at_the_node() {
        assert!(may_set_terminal(false, true, false).is_ok());
        assert!(may_set_terminal(true, true, true).is_err());
        assert!(may_set_terminal(true, false, true).is_ok());
        assert!(may_set_terminal(true, false, false).is_err());
    }
}

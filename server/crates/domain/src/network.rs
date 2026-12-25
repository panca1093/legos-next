//! Which addresses a node may listen on, and what its settings may say.

use std::net::{IpAddr, Ipv4Addr};

use crate::{Error, Kind, Result};

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

/// The shared range that a tailnet uses.
fn is_cgnat(ip: Ipv4Addr) -> bool {
    ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])
}

/// Without TLS a node listens only where the traffic cannot be read on the way.
pub fn private(ip: IpAddr) -> Result<IpAddr> {
    let ok = match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || is_cgnat(v4),
        IpAddr::V6(_) => false,
    };
    if !ok {
        return Err(invalid(format!(
            "{ip} needs TLS or a private network address"
        )));
    }
    Ok(ip)
}

/// Terminals of a new node are on, unless it is a remote one.
pub fn terminals_by_default(kind: Option<&str>) -> bool {
    kind != Some("remote")
}

pub fn check_kind(kind: &str) -> Result<()> {
    if !matches!(kind, "local" | "remote") {
        return Err(invalid("kind must be local or remote"));
    }
    Ok(())
}

pub fn check_bind(bind: &str) -> Result<()> {
    if !matches!(bind, "loopback" | "lan" | "tailnet") {
        return Err(invalid("bind must be loopback, lan or tailnet"));
    }
    Ok(())
}

pub fn check_port(port: u16) -> Result<()> {
    if port == 0 {
        return Err(invalid("port must be between 1 and 65535"));
    }
    Ok(())
}

/// The address to listen on: the loopback, the one given, or the first of the bound network.
pub fn pick(bind: &str, given: Option<IpAddr>, local: &[Ipv4Addr]) -> Result<IpAddr> {
    if bind == "loopback" {
        return Ok(Ipv4Addr::LOCALHOST.into());
    }
    if let Some(addr) = given {
        return private(addr);
    }
    let tailnet = bind == "tailnet";
    local
        .iter()
        .find(|ip| {
            if tailnet {
                is_cgnat(**ip)
            } else {
                ip.is_private()
            }
        })
        .map(|ip| IpAddr::V4(*ip))
        .ok_or_else(|| {
            invalid(format!(
                "no {} interface address found; pass --addr IP",
                if tailnet {
                    "tailnet (100.64.0.0/10)"
                } else {
                    "private"
                }
            ))
        })
}

/// The other addresses of this machine a node could have listened on.
pub fn others(chosen: IpAddr, local: Vec<Ipv4Addr>) -> Vec<Ipv4Addr> {
    local
        .into_iter()
        .filter(|ip| (ip.is_private() || is_cgnat(*ip)) && IpAddr::V4(*ip) != chosen)
        .collect()
}

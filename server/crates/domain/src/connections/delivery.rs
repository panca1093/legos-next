//! What a session gets of the servers and skills, and why.

use super::servers::{Server, split_command};
use super::skills::SkillRef;

/// What an engine said it can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Negotiated {
    pub http: bool,
    pub skill_dirs: bool,
}

pub type Delivery = (&'static str, Option<&'static str>);

/// The harness of an engine, when its key names one.
pub fn harness_of(engine: &str) -> Option<&str> {
    super::HARNESSES.into_iter().find(|name| *name == engine)
}

/// The harness of an engine id, `eng_<key>`.
pub fn harness_of_id(engine_id: &str) -> Option<&str> {
    harness_of(engine_id.strip_prefix("eng_")?)
}

/// Engines whose place for skills Studio knows; `None` means unverified.
fn known_skill_dirs(harness: Option<&str>) -> Option<bool> {
    match harness? {
        "claude" | "codex" => Some(true),
        "gemini" => Some(false),
        _ => None,
    }
}

/// The rules of one server, in their order: the first that applies decides.
pub fn server(
    server: &Server,
    harness: Option<&str>,
    agent: &str,
    negotiated: Option<Negotiated>,
    installed: bool,
    now: i64,
) -> Delivery {
    if !server.enabled {
        return ("omitted", Some("Turned off"));
    }
    if !server.confirmed {
        return ("omitted", Some("Waiting for confirmation"));
    }
    if !server.scope.allows(harness, agent) {
        return ("omitted", Some("Not allowed for this agent or harness"));
    }
    if installed {
        return (
            "harness_install",
            Some("Installed in the harness's own configuration"),
        );
    }
    if server.sign_in.is_some() && server.sign_in_state(now) != "signed_in" {
        return ("omitted", Some("needs sign-in"));
    }
    if harness == Some("pi") {
        return ("omitted", Some("Pi ignores session MCP servers"));
    }
    let transport = server.transport.as_str();
    if !matches!(transport, "http" | "sse" | "stdio") {
        return ("omitted", Some("Unknown transport"));
    }
    if transport == "stdio" && split_command(&server.endpoint).is_err() {
        return ("omitted", Some("The command cannot be parsed"));
    }
    match (transport, negotiated) {
        ("http" | "sse", None) => (
            "uncertain",
            Some("HTTP session support is not negotiated yet"),
        ),
        (_, Some(n)) if n.http => ("gateway_http", None),
        _ => ("gateway_stdio", None),
    }
}

/// How the gateway reaches a session, when the server goes through it.
pub fn gateway_mode(delivery: &str) -> Option<&'static str> {
    match delivery {
        "gateway_http" => Some("http"),
        "gateway_stdio" => Some("stdio"),
        _ => None,
    }
}

pub fn skill(
    skill: &SkillRef,
    harness: Option<&str>,
    negotiated: Option<Negotiated>,
    installed: bool,
) -> Delivery {
    if !skill.enabled {
        return ("omitted", Some("Turned off"));
    }
    if !skill.delivered() {
        return ("omitted", Some("Waiting for confirmation"));
    }
    if installed {
        return (
            "harness_install",
            Some("Installed in the harness's own skills folder"),
        );
    }
    let dirs = negotiated
        .map(|n| n.skill_dirs)
        .or_else(|| known_skill_dirs(harness));
    match dirs {
        // They take folders, but nobody saw them find a skill in the ones that Studio makes.
        Some(true) if !matches!(harness, Some("antigravity" | "opencode")) => {
            ("session_skills", None)
        }
        Some(false) => (
            "omitted",
            Some("This harness needs an explicit skill install"),
        ),
        _ => (
            "uncertain",
            Some("Skill directory support is not verified for this harness"),
        ),
    }
}

/// Studio's own tools come as an HTTP server.
pub fn studio(negotiated: Option<Negotiated>) -> Delivery {
    match negotiated.map(|n| n.http) {
        Some(false) => (
            "omitted",
            Some("This engine does not accept HTTP session servers"),
        ),
        Some(true) => ("builtin", None),
        None => (
            "uncertain",
            Some("HTTP session support is not negotiated yet"),
        ),
    }
}

/// What a session may ask of a server through the gateway, besides `ping`.
pub fn gateway_passes(method: &str) -> bool {
    matches!(
        method,
        "initialize"
            | "tools/list"
            | "tools/call"
            | "resources/list"
            | "resources/templates/list"
            | "resources/read"
            | "prompts/list"
            | "prompts/get"
            | "completion/complete"
    )
}

/// The name under which a harness's call is logged: only known methods are written down.
pub fn logged_method(method: &str) -> &str {
    match method {
        "initialize"
        | "notifications/initialized"
        | "ping"
        | "tools/list"
        | "tools/call"
        | "resources/list"
        | "resources/templates/list"
        | "resources/read"
        | "resources/subscribe"
        | "resources/unsubscribe"
        | "prompts/list"
        | "prompts/get"
        | "completion/complete"
        | "logging/setLevel"
        | "notifications/cancelled" => method,
        _ => "other",
    }
}

/// How long one request to a server may take.
pub fn call_seconds(method: &str) -> u64 {
    if method == "tools/call" { 300 } else { 30 }
}

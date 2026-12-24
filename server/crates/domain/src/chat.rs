//! What is said in chats, and what comes with it.

use serde::Serialize;

use crate::ops::Level;
use crate::{Error, Kind, Result};

/// The files one attachment of a message holds: a file, or a folder of them.
pub struct Attachment {
    pub name: String,
    pub kind: String,
    /// Path below the attachment, and content.
    pub files: Vec<(String, Vec<u8>)>,
}

/// A session that an engine's own tool ran on this machine.
#[derive(Debug, Clone, Serialize)]
pub struct ExternalSession {
    pub id: String,
    pub engine: String,
    pub title: String,
    pub snippet: String,
    pub cwd: String,
    pub messages: i64,
    pub created_at: String,
    pub updated_at: String,
    pub space_id: Option<String>,
    pub worktree_id: Option<String>,
    pub resume_command: String,
}

#[derive(Debug, Default)]
pub struct ExternalFilter {
    pub space_id: Option<String>,
    pub worktree_id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Session,
    Agent,
    Issue,
}

impl ChatKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Agent => "agent_chat",
            Self::Issue => "issue",
        }
    }
}

/// What the rules of a chat need to know of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatInfo {
    pub kind: ChatKind,
    pub id: String,
    /// The agent of a direct chat, else empty.
    pub agent_id: String,
    pub space_id: String,
    pub source_id: Option<String>,
    pub goal_id: String,
    /// Its own level, before what is stored now is looked at.
    pub access: Option<Level>,
    pub read_only: bool,
}

impl ChatInfo {
    /// Where clients follow this chat.
    pub fn topic(&self) -> String {
        match self.kind {
            ChatKind::Session => format!("session:{}", self.id),
            ChatKind::Agent => format!("agent:{}", self.agent_id),
            ChatKind::Issue => format!("issue:{}", self.id),
        }
    }
}

/// The level a client sends.
pub fn parse_level(value: Option<&str>) -> Result<Level> {
    value
        .and_then(|value| Level::named(value).ok())
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                "level must be plan, accept-edits or full-access",
            )
        })
}

/// What applies in a chat, and whether it or the workspace says so.
#[derive(Debug, Clone, Copy)]
pub struct Access {
    pub own: Option<Level>,
    pub default: Level,
}

impl Access {
    pub fn level(self) -> Level {
        self.own.unwrap_or(self.default)
    }
    pub fn source(self) -> &'static str {
        match self.own {
            Some(_) => "chat",
            None => "default",
        }
    }
}

/// The engine is held to reading: it must be able to do that itself.
pub fn strict_read_only(
    kind: ChatKind,
    read_only: bool,
    engine_read_only: bool,
    plan: bool,
) -> bool {
    plan || (read_only && (engine_read_only || kind == ChatKind::Issue))
}

/// A direct chat on an engine that cannot be held to reading: the user is asked for every change.
pub fn ask_mode(kind: ChatKind, read_only: bool, engine_read_only: bool) -> bool {
    read_only && !engine_read_only && kind != ChatKind::Issue
}

/// What an engine says it is about to do.
#[derive(Debug, Clone, Default)]
pub struct Tool {
    pub kind: String,
    pub title: String,
    pub command: String,
    /// The MCP server, when the engine says it.
    pub server: Option<String>,
    /// Its input names a command, a path or an address.
    pub reaches_out: bool,
}

/// The tools of Studio that change nothing, by chat kind.
pub fn is_safe_studio_tool(kind: ChatKind, tool: &Tool) -> bool {
    if matches!(tool.kind.as_str(), "edit" | "delete" | "move") || tool.reaches_out {
        return false;
    }
    if tool
        .server
        .as_ref()
        .is_some_and(|server| !server.eq_ignore_ascii_case("legos"))
    {
        return false;
    }
    let title = tool.title.trim();
    let name = title
        .strip_prefix("mcp.legos.")
        .or_else(|| title.strip_prefix("mcp__legos__"))
        .or_else(|| title.strip_prefix("legos/"));
    match kind {
        ChatKind::Issue => matches!(name, Some("issue_report" | "memory_search")),
        ChatKind::Session | ChatKind::Agent => matches!(
            name,
            Some("draft_propose" | "goal_propose" | "ask_user" | "handoff" | "memory_search")
        ),
    }
}

/// Whether a command may send work away from this machine.
pub fn sends_work_away(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| matches!(word, "gh" | "push"))
}

/// A command that may be allowed for good.
pub fn may_be_remembered(tool: &Tool) -> bool {
    tool.kind == "execute"
        && !tool.command.trim().is_empty()
        && tool.command.trim().len() <= 4096
        && !sends_work_away(tool.command.trim())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Reject,
    Ask { can_remember: bool },
}

/// Whether a tool runs, is refused, or the user is asked. `can_allow`: the engine offers a yes.
pub fn decide(
    chat: &ChatInfo,
    engine_read_only: bool,
    tool: &Tool,
    level: Level,
    can_allow: bool,
) -> Decision {
    if is_safe_studio_tool(chat.kind, tool) {
        return if can_allow {
            Decision::Allow
        } else {
            Decision::Reject
        };
    }
    let ask = ask_mode(chat.kind, chat.read_only, engine_read_only);
    if (chat.read_only && !ask) || !can_allow {
        return Decision::Reject;
    }
    // Only known harmless reads pass by themselves; the input of an adapter can hide a shell.
    let ordinary = tool.kind == "read" && tool.command.is_empty();
    let mutation =
        matches!(tool.kind.as_str(), "edit" | "delete" | "move") && tool.command.is_empty();
    if level == Level::Plan {
        return if ordinary {
            Decision::Allow
        } else {
            Decision::Reject
        };
    }
    let hard = sends_work_away(&tool.command) || sends_work_away(&tool.title);
    if ordinary || (!ask && (mutation || (level == Level::FullAccess && !hard))) {
        return Decision::Allow;
    }
    Decision::Ask {
        can_remember: !ask && may_be_remembered(tool),
    }
}

/// A typed yes or no, as the kind of option it picks.
pub fn typed_answer(text: &str) -> Option<&'static str> {
    let normalized = text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    match normalized.as_str() {
        "yes" | "run them" | "yes, run them" | "allow once" => Some("allow_"),
        "no" | "reject" | "deny" => Some("reject_"),
        _ => None,
    }
}

/// One answer an engine offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub kind: String,
}

pub fn choice<'a>(choices: &'a [Choice], prefix: &str) -> Option<&'a str> {
    choices
        .iter()
        .find(|choice| choice.kind.starts_with(prefix))
        .map(|choice| choice.id.as_str())
}

/// A command the user allowed for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub fingerprint: String,
    pub agent_id: String,
    pub space_id: String,
    pub source_id: Option<String>,
    pub engine_id: String,
    pub pattern: String,
}

/// A question of an engine, waiting for the user or answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub id: String,
    pub session_id: String,
    pub agent_id: String,
    /// The tool call and the options as the engine sent them, JSON.
    pub tool_call: String,
    pub options: String,
    pub choices: Vec<Choice>,
    pub can_remember: bool,
    pub pending: bool,
    pub outcome: Option<String>,
    pub answered_by: Option<String>,
    pub selected_option_id: Option<String>,
    pub requested_at: String,
    pub expires_at: String,
    pub rule: Option<Rule>,
}

pub const ANSWER_SECONDS: i64 = 300;

/// A rule as the list of the owner shows it.
#[derive(Debug, Clone, Serialize)]
pub struct StoredRule {
    pub id: String,
    pub agent_id: Option<String>,
    pub space_id: Option<String>,
    pub source_id: Option<String>,
    pub engine_id: Option<String>,
    pub tool_kind: Option<String>,
    pub pattern: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Event {
    AccessChanged {
        topic: String,
        access: Access,
    },
    PermissionRequested {
        topic: String,
        permission: Box<Permission>,
    },
    PermissionResolved {
        topic: String,
        id: String,
        outcome: String,
        option_id: Option<String>,
        by: Option<String>,
    },
}

/// Which runs to list.
#[derive(Debug, Default)]
pub struct RunFilter {
    pub space_id: Option<String>,
    pub agent_id: Option<String>,
    pub issue_id: Option<String>,
    pub session_id: Option<String>,
    pub from: Option<String>,
    pub until: Option<String>,
    pub limit: i64,
}

/// Tokens of a run, as clients read them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
}

impl Usage {
    /// An engine that names no total has the sum of what it names.
    pub fn new(input: Option<i64>, output: Option<i64>, total: Option<i64>) -> Self {
        let total = total.or_else(|| {
            (input.is_some() || output.is_some())
                .then(|| input.unwrap_or(0).saturating_add(output.unwrap_or(0)))
        });
        Self {
            input_tokens: input,
            output_tokens: output,
            total_tokens: total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(kind: ChatKind) -> ChatInfo {
        ChatInfo {
            kind,
            id: "c".into(),
            agent_id: String::new(),
            space_id: "s".into(),
            source_id: None,
            goal_id: String::new(),
            access: None,
            read_only: kind == ChatKind::Agent,
        }
    }

    fn tool(kind: &str, title: &str, command: &str) -> Tool {
        Tool {
            kind: kind.into(),
            title: title.into(),
            command: command.into(),
            ..Tool::default()
        }
    }

    #[test]
    fn the_level_decides_edits_and_commands() {
        use Decision::{Allow, Ask, Reject};
        use Level::{AcceptEdits, FullAccess, Plan};
        let edit = tool("edit", "edit", "");
        let run = tool("execute", "run", "echo hi");
        let push = tool("execute", "run", "git push origin main");
        let read = tool("read", "read", "");
        let remember = Ask { can_remember: true };
        let once = Ask {
            can_remember: false,
        };
        let session = chat(ChatKind::Session);
        for (level, tool, want) in [
            (Plan, &read, Allow),
            (Plan, &edit, Reject),
            (Plan, &run, Reject),
            (AcceptEdits, &edit, Allow),
            (AcceptEdits, &run, remember),
            (AcceptEdits, &push, once),
            (FullAccess, &run, Allow),
            (FullAccess, &push, once),
        ] {
            let got = decide(&session, true, tool, level, true);
            assert_eq!(got, want, "{level:?} {tool:?}");
        }
        assert_eq!(decide(&session, true, &edit, FullAccess, false), Reject);
    }

    #[test]
    fn a_direct_chat_asks_on_an_engine_that_cannot_only_read() {
        let chat = chat(ChatKind::Agent);
        let edit = tool("edit", "edit", "");
        assert_eq!(
            decide(&chat, false, &edit, Level::FullAccess, true),
            Decision::Ask {
                can_remember: false
            }
        );
        assert_eq!(
            decide(&chat, true, &edit, Level::FullAccess, true),
            Decision::Reject
        );
    }

    #[test]
    fn a_total_is_made_from_the_parts_when_it_is_missing() {
        let cases = [
            ((Some(3), Some(4), None), Some(7)),
            ((Some(3), None, None), Some(3)),
            ((Some(3), Some(4), Some(9)), Some(9)),
            ((None, None, None), None),
        ];
        for ((input, output, total), want) in cases {
            assert_eq!(Usage::new(input, output, total).total_tokens, want);
        }
    }

    #[test]
    fn only_harmless_studio_tools_pass_by_themselves() {
        let safe = |kind, title: &str, reaches_out| {
            let mut tool = tool("execute", title, "");
            tool.reaches_out = reaches_out;
            is_safe_studio_tool(kind, &tool)
        };
        assert!(safe(ChatKind::Issue, "mcp.legos.issue_report", false));
        assert!(!safe(ChatKind::Session, "mcp.legos.issue_report", false));
        assert!(safe(ChatKind::Session, "mcp__legos__goal_propose", false));
        assert!(safe(ChatKind::Session, "legos/draft_propose", false));
        assert!(!safe(ChatKind::Issue, "mcp.legos.memory_save", false));
        assert!(!safe(ChatKind::Issue, "mcp.legos.issue_report", true));
        assert!(!safe(
            ChatKind::Issue,
            "mcp.codex_apps.github.get_pr_info",
            false
        ));
    }
}

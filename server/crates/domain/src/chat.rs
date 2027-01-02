//! What is said in chats, and what comes with it.

use serde::{Deserialize, Serialize};

use crate::ops::Level;
use crate::{Error, Kind, Result};

pub mod prompt;
pub mod turn;

/// The files one attachment of a message holds: a file, or a folder of them.
pub struct Attachment {
    pub name: String,
    pub kind: String,
    /// Path below the attachment, and content.
    pub files: Vec<(String, Vec<u8>)>,
}

/// What a client is told of an attachment.
#[derive(Serialize)]
pub struct AttachmentInfo<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub size: usize,
}

impl Attachment {
    pub fn info(&self) -> AttachmentInfo<'_> {
        AttachmentInfo {
            name: &self.name,
            kind: &self.kind,
            size: self.files.iter().map(|(_, bytes)| bytes.len()).sum(),
        }
    }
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
        ChatKind::Issue => matches!(
            name,
            Some("issue_report" | "memory_search" | "propose_repair")
        ),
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
    /// The stored record of the session, JSON.
    SessionCreated {
        topic: String,
        data: String,
    },
    SessionUpdated {
        topic: String,
        data: String,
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
    /// An agent starts or stops answering in a chat.
    Typing {
        topic: String,
        agent: String,
        on: bool,
    },
    AgentStatus {
        agent: String,
        status: &'static str,
        on: bool,
    },
    /// The stored message, JSON.
    MessageCompleted {
        topic: String,
        data: String,
    },
    RunChanged {
        topic: String,
        issue_id: Option<String>,
        run_id: String,
        to: String,
        space_id: String,
        goal_id: Option<String>,
    },
    /// What the engine offers now, JSON.
    ModelChanged {
        topic: String,
        data: String,
    },
}

/// Which runs to list.
#[derive(Debug, Default)]
pub struct RunFilter {
    pub space_id: Option<String>,
    pub agent_id: Option<String>,
    pub issue_id: Option<String>,
    pub session_id: Option<String>,
    pub chat_id: Option<String>,
    pub chat_kind: Option<String>,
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
    pub cached_tokens: Option<i64>,
}

impl Usage {
    /// An engine that names no total has the sum of what it names.
    /// Missing cached tokens stay `None` (never turned into `0`).
    pub fn new(
        input: Option<i64>,
        output: Option<i64>,
        total: Option<i64>,
        cached: Option<i64>,
    ) -> Self {
        let total = total.or_else(|| {
            (input.is_some() || output.is_some() || cached.is_some()).then(|| {
                input
                    .unwrap_or(0)
                    .saturating_add(output.unwrap_or(0))
                    .saturating_add(cached.unwrap_or(0))
            })
        });
        Self {
            input_tokens: input,
            output_tokens: output,
            total_tokens: total,
            cached_tokens: cached,
        }
    }
}

/// Which sessions to find by their words.
#[derive(Debug, Default)]
pub struct Search {
    pub text: String,
    pub space_id: Option<String>,
    pub worktree_id: Option<String>,
    pub limit: i64,
}

/// The repository a session works in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub id: String,
    pub path: String,
    pub base_branch: String,
}

/// What a client says about the worktree of a new session.
#[derive(Debug, Clone, Default)]
pub struct WorktreeAsk {
    pub branch: Option<String>,
    pub from_branch: Option<String>,
    pub worktree_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Worktree {
    pub id: String,
    pub source_id: String,
    pub kind: String,
    pub session_id: String,
    pub branch: String,
    pub path: String,
    pub external: bool,
    pub created_branch: bool,
    pub state: String,
    pub base_sha: String,
    pub changed_files: i64,
}

/// What git made ready, to be stored together with the session.
#[derive(Debug, Clone)]
pub enum PreparedWorktree {
    Reuse(String),
    Checkout(Worktree),
    Branch(Worktree),
    Existing(Worktree),
}

/// A session that is about to be stored.
#[derive(Debug, Clone)]
pub struct NewSession {
    pub id: String,
    pub space_id: String,
    pub mode: String,
    pub lead_agent_id: String,
    /// Empty when the first text names it.
    pub title: String,
    /// The agents of the space.
    pub participants: Vec<String>,
    /// The worktree and its repository.
    pub worktree: Option<(String, String)>,
    /// More stored fields, a JSON object.
    pub extra: Option<String>,
    pub now: String,
}

/// What a session's rules read. `data` is the stored record, which clients get as it is.
#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub id: String,
    pub space_id: String,
    pub worktree_id: Option<String>,
    pub title: String,
    pub data: String,
}

#[derive(Debug, Clone, Default)]
pub struct SessionChanges {
    pub lead_agent_id: Option<String>,
    pub title: Option<String>,
    pub in_history: Option<bool>,
    pub updated_at: Option<String>,
}

/// What a session shows in a list besides its record.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub messages: i64,
    pub snippet: Option<String>,
    pub last_message_at: Option<String>,
    pub needs: i64,
    pub busy: bool,
    /// Its worktree is gone, so it is history whatever its record says.
    pub gone: bool,
}

/// The agent that leads a new session: the one named, else the lead of the space.
pub fn pick_lead(named: Option<&str>, of_space: &str) -> Result<String> {
    let lead = named.unwrap_or(of_space);
    if lead.is_empty() {
        return Err(Error::new(Kind::OutsideSpace, "Pick a lead agent"));
    }
    Ok(lead.into())
}

/// A copy gets the messages that were sent; a queued or unfinished one stays behind.
pub fn fork_keeps(withdrawn: bool, state: &str) -> bool {
    !withdrawn && !matches!(state, "queued" | "streaming")
}

pub fn fork_title(title: &str) -> String {
    let title: String = title.chars().take(113).collect();
    format!("{title} (fork)")
}

/// What to do with a message when a turn is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Default,
    Queue,
    Interrupt,
}

impl Delivery {
    /// `None`: the request does not say. `Some(None)`: it says something that is not a text.
    pub fn named(value: Option<Option<&str>>) -> Result<Self> {
        match value {
            None => Ok(Self::Default),
            Some(Some("queue")) => Ok(Self::Queue),
            Some(Some("interrupt")) => Ok(Self::Interrupt),
            Some(_) => Err(Error::new(
                Kind::Validation,
                "delivery must be 'queue' or 'interrupt'",
            )),
        }
    }
}

/// Earlier words that the user quotes, with the message they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub text: String,
    pub message_id: Option<String>,
}

/// One quote as an engine reads it.
pub fn quote_block(quote: &str) -> String {
    let lines: String = quote.lines().map(|line| format!("> {line}\n")).collect();
    lines + "\n"
}

/// The text an engine gets when the user quotes earlier words.
pub fn quoted(text: &str, quotes: &[String]) -> String {
    if quotes.is_empty() {
        return text.to_owned();
    }
    let mut out = String::from("Quoted context:\n");
    for quote in quotes {
        out.push_str(&quote_block(quote));
    }
    out.push_str(text);
    out
}

/// The title a session without one takes from its first text.
pub fn title_of(text: &str) -> String {
    text.chars().take(72).collect()
}

/// An agent that a message can go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
}

/// The names after `@` in a text.
fn mentions(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace()
        .filter_map(|word| word.strip_prefix('@'))
        .map(|word| word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-'))
        .filter(|mention| !mention.is_empty())
}

/// Who a message of a session or a job goes to, by id: those it names, else the lead. Only a
/// session is addressed by name. `members` are the agents of the space.
pub fn addressed(
    kind: ChatKind,
    text: &str,
    roster: &[Member],
    members: &[String],
    lead: &str,
) -> Result<Vec<String>> {
    let mut targets: Vec<String> = vec![];
    if kind == ChatKind::Session {
        for mention in mentions(text) {
            let Some(agent) = roster
                .iter()
                .find(|agent| agent.name.eq_ignore_ascii_case(mention) || agent.id == mention)
            else {
                continue;
            };
            if !members.contains(&agent.id) {
                return Err(Error::new(
                    Kind::OutsideSpace,
                    "Mentioned agent is outside this space",
                ));
            }
            if !targets.contains(&agent.id) {
                targets.push(agent.id.clone());
            }
        }
    }
    if targets.is_empty() {
        let refused = |detail| Err(Error::new(Kind::InvalidTransition, detail));
        if lead.is_empty() {
            return refused("Add a lead agent to this space");
        }
        if !members.iter().any(|id| id == lead) {
            return refused("Assign a lead who belongs to this space");
        }
        targets.push(lead.into());
    }
    Ok(targets)
}

/// A turn that runs now.
#[derive(Debug, Clone, Copy)]
pub struct Running<'a> {
    pub chat: &'a str,
    pub agent: &'a str,
    pub engine: &'a str,
}

pub const TURNS_PER_ENGINE: usize = 2;

/// Whether this chat, for this agent, is taken. A read-only chat runs one turn at all.
pub fn chat_taken<'a>(
    running: impl IntoIterator<Item = Running<'a>>,
    chat: &str,
    agent: &str,
    read_only: bool,
) -> bool {
    running
        .into_iter()
        .any(|turn| turn.chat == chat && (read_only || turn.agent == agent))
}

/// Whether one more turn may start.
pub fn may_start<'a>(
    running: impl IntoIterator<Item = Running<'a>> + Clone,
    chat: &str,
    agent: &str,
    read_only: bool,
    engine: &str,
) -> Result<()> {
    if chat_taken(running.clone(), chat, agent, read_only) {
        return Err(Error::new(
            Kind::InvalidTransition,
            "A turn is already running in this chat",
        ));
    }
    let on_engine = running.into_iter().filter(|turn| turn.engine == engine);
    if on_engine.count() >= TURNS_PER_ENGINE {
        return Err(Error::new(
            Kind::RateLimited,
            "This engine already has two running turns",
        ));
    }
    Ok(())
}

/// How many queued messages go into the next turn: a message with files ends the turn's batch,
/// because only the files of its last message are handed over.
pub fn batch(has_files: impl IntoIterator<Item = bool>) -> usize {
    let mut count = 0;
    for files in has_files {
        count += 1;
        if files {
            break;
        }
    }
    count
}

/// An agent chat never writes, a session does, an issue only when it is to edit.
pub fn read_only(kind: ChatKind, issue_kind: &str) -> bool {
    match kind {
        ChatKind::Issue => issue_kind != "edit",
        ChatKind::Agent => true,
        ChatKind::Session => false,
    }
}

/// The access level at which a turn may only read and plan.
pub fn plans_only(level: &str) -> bool {
    level == "plan"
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
    fn a_fork_keeps_a_title_within_the_limit_and_a_lead_must_be_named() {
        assert_eq!(fork_title("Plan"), "Plan (fork)");
        assert_eq!(fork_title(&"é".repeat(200)).chars().count(), 120);
        assert_eq!(pick_lead(None, "a"), Ok("a".into()));
        assert_eq!(pick_lead(Some("b"), "a"), Ok("b".into()));
        assert!(pick_lead(Some(""), "a").is_err());
        assert!(pick_lead(None, "").is_err());
    }

    #[test]
    fn a_total_is_made_from_the_parts_when_it_is_missing() {
        let cases = [
            ((Some(3), Some(4), None, None), (Some(7), None)),
            ((Some(3), None, None, Some(0)), (Some(3), Some(0))),
            (
                (Some(800), Some(200), None, Some(1000)),
                (Some(2000), Some(1000)),
            ),
            ((None, None, None, Some(50)), (Some(50), Some(50))),
            ((Some(3), Some(4), Some(9), Some(5)), (Some(9), Some(5))),
            ((None, None, None, None), (None, None)),
        ];
        for ((input, output, total, cached), (want_total, want_cached)) in cases {
            let usage = Usage::new(input, output, total, cached);
            assert_eq!(
                (usage.total_tokens, usage.cached_tokens),
                (want_total, want_cached)
            );
        }
    }

    #[test]
    fn a_message_goes_to_those_it_names_else_to_the_lead() {
        let roster = ["a", "b", "out"].map(|id| Member {
            id: id.into(),
            name: id.to_uppercase(),
        });
        let members = ["a".to_owned(), "b".to_owned()];
        let to = |kind, text| addressed(kind, text, &roster, &members, "a");
        let session = ChatKind::Session;
        assert_eq!(to(session, "hi"), Ok(vec!["a".into()]));
        assert_eq!(to(session, "@b, @A @b!"), Ok(vec!["b".into(), "a".into()]));
        assert_eq!(to(session, "a@b.com @nobody @"), Ok(vec!["a".into()]));
        assert_eq!(to(ChatKind::Issue, "@b"), Ok(vec!["a".into()]));
        assert_eq!(to(session, "@out").unwrap_err().kind, Kind::OutsideSpace);
        for lead in ["", "out"] {
            assert!(addressed(session, "hi", &roster, &members, lead).is_err());
        }
    }

    #[test]
    fn a_chat_and_an_engine_take_only_so_many_turns() {
        let turn = |chat, agent, engine| Running {
            chat,
            agent,
            engine,
        };
        let running = [turn("c1", "a", "e"), turn("c2", "a", "e")];
        let start = |chat, agent, read_only, engine| {
            may_start(running, chat, agent, read_only, engine).map_err(|error| error.kind)
        };
        assert_eq!(start("c1", "a", false, "x"), Err(Kind::InvalidTransition));
        assert_eq!(start("c1", "b", false, "x"), Ok(()));
        assert_eq!(start("c1", "b", true, "x"), Err(Kind::InvalidTransition));
        assert_eq!(start("c3", "b", false, "e"), Err(Kind::RateLimited));
        assert_eq!(start("c3", "b", false, "x"), Ok(()));
    }

    #[test]
    fn a_batch_ends_with_the_first_message_that_has_files() {
        assert_eq!(batch([]), 0);
        assert_eq!(batch([false, false]), 2);
        assert_eq!(batch([false, true, false]), 2);
        assert_eq!(batch([true, false]), 1);
    }

    #[test]
    fn only_harmless_studio_tools_pass_by_themselves() {
        let safe = |kind, title: &str, reaches_out| {
            let mut tool = tool("execute", title, "");
            tool.reaches_out = reaches_out;
            is_safe_studio_tool(kind, &tool)
        };
        assert!(safe(ChatKind::Issue, "mcp.legos.issue_report", false));
        assert!(safe(ChatKind::Issue, "mcp.legos.propose_repair", false));
        assert!(!safe(ChatKind::Session, "mcp.legos.propose_repair", false));
        assert!(!safe(ChatKind::Issue, "mcp.legos.propose_repair", true));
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

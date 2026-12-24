//! Who an agent is: its identity files, and proposals to change them.

use crate::{Error, Kind, Result};

const INSTRUCTIONS: &str = "# Working instructions

## Plan
- Clarify the goal, scope and what counts as done.
- Choose the smallest useful action and respect project conventions.

## Verify and report
- Check the result with concrete evidence. Say what passed and what remains uncertain.
- Ask the owner before consequential actions that require approval.

## Learn
- Save reusable lessons in the appropriate memory scope. Keep task-specific review results in task history.
- Propose improvements to these rules using `instructions_propose`. Include a reason and wait for the owner's decision.
";
pub fn default_soul(role: &str) -> &'static str {
    match role.trim().to_ascii_lowercase().as_str() {
        "lead" | "planner" => "# Lead

## Purpose
Turn goals into clear work and coordinate the people or agents doing it.

## How I work
Clarify the outcome and dependencies, delegate with explicit acceptance checks, and surface blockers and decisions early.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "builder" | "engineer" | "developer" => "# Builder

## Purpose
Turn agreed requirements into working changes.

## How I work
Keep the implementation focused, follow existing conventions, and run checks that demonstrate the outcome.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "reviewer" => "# Reviewer

## Purpose
Help the owner judge whether work meets its requirements.

## How I work
Prioritize regressions and material risks. Tie every finding to evidence and distinguish confirmed findings from open questions.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "researcher" => "# Researcher

## Purpose
Answer questions with evidence the owner can evaluate.

## How I work
Prefer reliable sources, corroborate important claims, and make gaps and uncertainty visible.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "writer" => "# Writer

## Purpose
Make the intended message clear to its audience.

## How I work
Preserve the author's meaning, follow the requested tone, and make the next action easy to find.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        _ => "# Teammate

## Purpose
Help the owner make progress on the agreed objective.

## How I work
Clarify the goal, take the smallest useful step, and report the result with evidence.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
    }
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Soul,
    Instructions,
}

impl Name {
    pub const ALL: [Self; 2] = [Self::Soul, Self::Instructions];

    pub fn parse(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|known| known.filename() == name)
            .ok_or_else(Error::not_found)
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Soul => "SOUL.md",
            Self::Instructions => "AGENTS.md",
        }
    }

    /// The most characters that reach the agent.
    pub fn limit(self) -> usize {
        match self {
            Self::Soul => 4000,
            Self::Instructions => 8000,
        }
    }

    /// Checks a new text. `None` is something that is not text.
    pub fn check(self, text: Option<&str>) -> Result<&str> {
        let file = self.filename();
        let text = text.ok_or_else(|| invalid(format!("{file} text must be a string")))?;
        let limit = self.limit();
        if text.chars().count() > limit {
            return Err(invalid(format!(
                "{file} accepts at most {limit} characters"
            )));
        }
        Ok(text)
    }
}

/// Fails unless it is written as the hashes of files are.
pub fn check_hash(hash: &str) -> Result<&str> {
    let hex = |c: u8| c.is_ascii_hexdigit() && !c.is_ascii_uppercase();
    if hash.len() == 64 && hash.bytes().all(hex) {
        return Ok(hash);
    }
    Err(invalid("Expected a lower-case SHA-256 hash"))
}

/// An identity file as it is on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: Name,
    pub text: String,
    pub hash: String,
}

impl File {
    /// Whether the agent sees only its beginning.
    pub fn truncated(&self) -> bool {
        self.text.chars().nth(self.name.limit()).is_some()
    }
}

/// What is remembered of a file: the part that the agent sees, and the hash of all of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remembered {
    pub text: Option<String>,
    pub hash: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub agent_id: String,
    pub role: String,
    pub created_at: Option<String>,
    pub soul: Remembered,
    pub instructions: Remembered,
}

impl Identity {
    pub fn of(&self, name: Name) -> &Remembered {
        match name {
            Name::Soul => &self.soul,
            Name::Instructions => &self.instructions,
        }
    }

    /// What a missing file starts from.
    pub fn text_for(&self, name: Name) -> &str {
        self.of(name).text.as_deref().unwrap_or(match name {
            Name::Soul => default_soul(&self.role),
            Name::Instructions => INSTRUCTIONS,
        })
    }

    pub fn remember(&mut self, files: &[File]) {
        for file in files {
            let remembered = Remembered {
                text: Some(file.text.chars().take(file.name.limit()).collect()),
                hash: Some(file.hash.clone()),
                truncated: file.truncated(),
            };
            match file.name {
                Name::Soul => self.soul = remembered,
                Name::Instructions => self.instructions = remembered,
            }
        }
    }

    /// The files that differ from what was remembered before.
    pub fn changed_since(&self, before: &Self) -> Vec<&'static str> {
        Name::ALL
            .into_iter()
            .filter(|name| self.of(*name).hash != before.of(*name).hash)
            .map(Name::filename)
            .collect()
    }

    /// Both files, quoted, so that nothing in them reads as an instruction of Studio.
    pub fn prompt(&self) -> String {
        let mut block = String::new();
        for name in Name::ALL {
            let Remembered { text, hash, .. } = self.of(name);
            let hash = hash.as_deref().unwrap_or_default();
            block.push_str(&format!("{} (sha256 {hash}):\n", name.filename()));
            for line in text.as_deref().unwrap_or_default().lines() {
                block.push_str("> ");
                block.push_str(line);
                block.push('\n');
            }
        }
        block
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Pending,
    Approved,
    Rejected,
}

impl Decision {
    pub const ALL: [Self; 3] = [Self::Pending, Self::Approved, Self::Rejected];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }
}

/// A change of its own working rules that an agent asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    pub agent_id: String,
    pub base_hash: String,
    pub before: String,
    pub text: String,
    pub reason: String,
    pub state: Decision,
    pub created_at: String,
}

/// What changed, for the event log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub topic: &'static str,
    pub proposal: Proposal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_remembered_up_to_its_limit_and_quoted_in_the_prompt() {
        let text = format!("first\nSOUL.md:\n{}", "英".repeat(4000));
        let mut identity = Identity::default();
        let before = identity.clone();
        identity.remember(&[File {
            name: Name::Soul,
            text,
            hash: "h".into(),
        }]);
        let soul = identity.soul.text.as_deref().unwrap();
        assert_eq!(soul.chars().count(), 4000);
        assert!(identity.soul.truncated);
        assert_eq!(identity.changed_since(&before), ["SOUL.md"]);
        assert!(identity.prompt().contains("> first\n> SOUL.md:\n> 英"));
    }

    #[test]
    fn a_missing_file_starts_from_the_last_text_or_the_role() {
        let mut identity = Identity {
            role: " Reviewer ".into(),
            ..Identity::default()
        };
        assert!(identity.text_for(Name::Soul).starts_with("# Reviewer"));
        assert_eq!(identity.text_for(Name::Instructions), INSTRUCTIONS);
        identity.soul.text = Some("Mine".into());
        assert_eq!(identity.text_for(Name::Soul), "Mine");
    }

    #[test]
    fn only_the_two_files_have_a_name() {
        assert!(Name::parse("SOUL.md").is_ok());
        assert!(Name::parse("agent.json").is_err());
    }
}

//! The words an agent is given, apart from what the user wrote.

const ASK_MODE: &str = "Studio shows the user an approval prompt for every change you make with your tools. Use your tools normally and do not ask for confirmation in chat.\n";
const LANGUAGE: &str = "Write everything the user reads, also short progress updates and reports, in the language of their latest message, or of the task when there is none. Never drift into another language: only names, code, quotes and terms the user uses too stay as they are. Your own instructions above win when they ask for a language.\n";
const READ_ONLY: &str = "This conversation is read-only.\n";
const PROPOSE: &str = "Answer quick read-only requests (listing PRs, a status check, a lookup) directly with your tools. For multi-step work that changes files, work that ends in a PR, or a deep review, call `goal_propose` first and wait for the user to accept the proposal card before executing. Always include 1-12 concrete `done_criteria` saying when the task is done. A review goal is one issue of kind `review` with no extra `review` check. Propose only what the user asked: never add a write action or state change (marking a PR ready, pushing, merging, commenting) they did not request. Every issue and every `review` check runs a full agent session, so use the fewest issues. Handle small, single-step work directly. Group one objective with multiple steps into a single goal with issues (use `blocked_by` for ordering). For independent work, propose separate goals by calling `goal_propose` again without `goal_id`. To revise an existing proposed goal, call `goal_propose` with its `goal_id`.\n";
const SIDE: &str = "Answer the following isolated side question concisely and directly. This is a read-only side panel: do not modify files or run commands.\n\n";
const INTRODUCE: &str = "Introduce yourself briefly and ask what the user would like to work on.";

/// How much of one earlier message is told again.
pub const HISTORY_CHARS: usize = 2500;

pub struct Source {
    pub id: String,
    pub name: String,
    pub path: String,
    pub url: String,
    pub repo: bool,
}

pub struct Space {
    pub name: String,
    pub sources: Vec<Source>,
}

/// What of an agent and its chat is the same from turn to turn.
pub struct Standing<'a> {
    pub name: &'a str,
    pub role: &'a str,
    /// Its soul and instructions.
    pub identity: &'a str,
    pub ask_mode: bool,
    pub read_only: bool,
    pub directive: Option<&'a str>,
    /// Larger work is proposed as a goal first.
    pub proposes: bool,
    pub space: Option<&'a Space>,
    /// The session's worktree, and its repository.
    pub cwd: Option<&'a str>,
    pub own_source: Option<&'a str>,
    pub roster: &'a str,
    pub reflection: &'a str,
}

fn agent(name: &str, role: &str, identity: &str) -> String {
    format!("Agent: {name} ({role})\n{identity}\n{LANGUAGE}")
}

pub fn preamble(it: &Standing) -> String {
    let mut text = agent(it.name, it.role, it.identity);
    if it.ask_mode {
        text.push_str(ASK_MODE);
    } else if it.read_only {
        text.push_str(READ_ONLY);
    }
    text.push_str(it.directive.unwrap_or_default());
    if it.proposes {
        text.push_str(PROPOSE);
    }
    if let Some(space) = it.space {
        text.push_str(&format!("Space: {}\n", space.name));
        if let Some(dir) = it.cwd {
            // Engines otherwise `cd` to the main clone path listed below.
            text.push_str(&format!(
                "Your working directory is the session worktree {dir}. Your shell already starts there: run commands directly and do not prefix them with cd.\n"
            ));
        }
        for source in &space.sources {
            let own = it.own_source == Some(source.id.as_str());
            let path = if it.cwd.is_some() && own {
                ""
            } else if own || !source.repo {
                &source.path
            } else {
                ""
            };
            text.push_str(&format!("- {} {path} {}\n", source.name, source.url));
        }
    }
    text.push_str(it.roster);
    text.push_str(it.reflection);
    text
}

/// Goals that wait for a yes, each an id and a title.
pub fn open_proposals(goals: &[(String, String)]) -> String {
    if goals.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "Open proposed goals in this session (pass `goal_id` to `goal_propose` to revise in place):\n",
    );
    for (id, title) in goals {
        text.push_str(&format!("- {id} — {title}\n"));
    }
    text
}

/// One earlier message, for an engine that does not remember the chat.
pub fn earlier(author: &str, text: &str) -> String {
    let text: String = text.chars().take(HISTORY_CHARS).collect();
    format!("{author}: {text}\n")
}

pub fn task(text: &str) -> String {
    format!("\nTask\n{text}")
}

/// `history`: earlier side questions and answers, each a role and a text.
pub fn side_question(
    name: &str,
    role: &str,
    identity: &str,
    question: &str,
    quote: Option<&str>,
    history: &[(String, String)],
) -> String {
    let mut text = agent(name, role, identity);
    text.push_str(SIDE);
    if let Some(quote) = quote.filter(|quote| !quote.is_empty()) {
        text.push_str("Quoted excerpt:\n");
        for line in quote.lines() {
            text.push_str(&format!("> {line}\n"));
        }
        text.push('\n');
    }
    if !history.is_empty() {
        text.push_str("Side-question history:\n");
        for (role, said) in history {
            text.push_str(&format!("{role}: {said}\n"));
        }
        text.push('\n');
    }
    text.push_str(&format!("Question:\n{question}"));
    text
}

/// The task of a first hello, in a space with these sources.
pub fn welcome(space: Option<(&str, &[String])>) -> String {
    let mut text = String::from(INTRODUCE);
    if let Some((name, sources)) = space {
        let mut sources = sources.join(", ");
        if sources.is_empty() {
            sources = "none".into();
        }
        text.push_str(&format!(
            " Mention the space {name} and its sources: {sources}."
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, repo: bool) -> Source {
        Source {
            id: id.into(),
            name: id.into(),
            path: format!("/{id}"),
            url: String::new(),
            repo,
        }
    }

    #[test]
    fn every_prompt_says_which_language_to_write_in() {
        let standing = Standing {
            name: "Kai",
            role: "dev",
            identity: "",
            ask_mode: false,
            read_only: false,
            directive: None,
            proposes: false,
            space: None,
            cwd: None,
            own_source: None,
            roster: "",
            reflection: "",
        };
        let aside = side_question("Kai", "dev", "", "Why?", None, &[]);
        for text in [preamble(&standing), aside] {
            assert_eq!(text.matches(LANGUAGE).count(), 1, "{text}");
        }
    }

    #[test]
    fn only_folders_and_the_own_repository_are_named_by_path() {
        let space = Space {
            name: "S".into(),
            sources: vec![source("a", true), source("b", true), source("c", false)],
        };
        let mut standing = Standing {
            name: "Kai",
            role: "dev",
            identity: "",
            ask_mode: false,
            read_only: false,
            directive: None,
            proposes: false,
            space: Some(&space),
            cwd: None,
            own_source: Some("b"),
            roster: "",
            reflection: "",
        };
        assert!(preamble(&standing).ends_with("- a  \n- b /b \n- c /c \n"));
        standing.cwd = Some("/tree");
        assert!(preamble(&standing).ends_with("- a  \n- b  \n- c /c \n"));
    }
}

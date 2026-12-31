//! The engines in the host. It reads what they say, numbers it and keeps it until the server has saved it.

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdout};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;

use super::wire::{EngineOrder, ToServer};
use crate::process;

/// The longest line an engine may say.
const LINE: u64 = 8 * 1024 * 1024;
/// What is kept of one engine while nobody saves it.
const UNSAVED: usize = 64 * 1024 * 1024;
const COMPLAINTS: usize = 8 * 1024;

pub enum Event {
    Line(String),
    Complaint(String),
    Ended,
}

fn now() -> Option<i64> {
    Some(chrono::Utc::now().timestamp_millis())
}

struct Line {
    number: u64,
    text: String,
    /// The engine asked something here and has its answer.
    answered: bool,
    at: Option<i64>,
}

struct Engine {
    /// The turn it works on. An engine without one ends with its server.
    note: String,
    input: mpsc::UnboundedSender<String>,
    lines: VecDeque<Line>,
    said: u64,
    size: usize,
    complaints: String,
    stop: Arc<Notify>,
    ended: Option<Option<i64>>,
}

pub struct Engines {
    held: HashMap<String, Engine>,
    tell: mpsc::Sender<(String, Event)>,
    events: mpsc::Receiver<(String, Event)>,
    tasks: JoinSet<()>,
}

impl Default for Engines {
    fn default() -> Self {
        // Small, so that an engine waits for a server that is slow to take what it says.
        let (tell, events) = mpsc::channel(64);
        Self {
            held: HashMap::new(),
            tell,
            events,
            tasks: JoinSet::new(),
        }
    }
}

async fn read_lines(out: ChildStdout, id: &str, tell: &mpsc::Sender<(String, Event)>) {
    let mut out = BufReader::new(out);
    loop {
        let mut line = vec![];
        let read = (&mut out).take(LINE + 1).read_until(b'\n', &mut line).await;
        if !matches!(read, Ok(1..)) || line.len() as u64 > LINE {
            return;
        }
        let line = String::from_utf8_lossy(line.trim_ascii_end()).into_owned();
        if tell.send((id.to_owned(), Event::Line(line))).await.is_err() {
            return;
        }
    }
}

/// Lets the engine and all it started end, and makes them when they do not.
async fn end(child: &mut Child) {
    let group = child.id().and_then(|id| i32::try_from(id).ok());
    let signal = |signal| {
        if let Some(group) = group.filter(|group| *group > 0) {
            // SAFETY: only a signal to the group that this host made.
            unsafe { libc::kill(-group, signal) };
        }
    };
    signal(libc::SIGTERM);
    let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
    signal(libc::SIGKILL);
}

async fn watch_over(
    mut child: Child,
    id: String,
    mut say: mpsc::UnboundedReceiver<String>,
    stop: Arc<Notify>,
    tell: mpsc::Sender<(String, Event)>,
) {
    let (Some(mut input), Some(out), Some(err)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return;
    };
    let write = async {
        while let Some(line) = say.recv().await {
            let line = format!("{line}\n");
            if input.write_all(line.as_bytes()).await.is_err() || input.flush().await.is_err() {
                break;
            }
        }
        std::future::pending::<()>().await;
    };
    let whose = id.clone();
    let complain = async {
        let mut err = BufReader::new(err);
        let mut part = vec![];
        while matches!(
            (&mut err)
                .take(COMPLAINTS as u64)
                .read_until(b'\n', &mut part)
                .await,
            Ok(1..)
        ) {
            let text = String::from_utf8_lossy(&part).into_owned();
            let _ = tell.send((whose.clone(), Event::Complaint(text))).await;
            part.clear();
        }
        std::future::pending::<()>().await;
    };
    tokio::pin!(complain);
    tokio::select! {
        // Its output ends when it does, or when it says a line that is too long.
        () = read_lines(out, &id, &tell) => (),
        () = stop.notified() => (),
        () = write => (),
        () = &mut complain => (),
    }
    end(&mut child).await;
    // Its last words.
    let _ = tokio::time::timeout(Duration::from_millis(100), complain).await;
    let _ = child.wait().await;
    let _ = tell.send((id, Event::Ended)).await;
}

impl Engines {
    pub fn start(&mut self, order: EngineOrder) {
        let mut command = process::command(&order.program);
        command
            .args(&order.args)
            .env_clear()
            .envs(order.env)
            .current_dir(&order.cwd)
            .process_group(0)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (input, say) = mpsc::unbounded_channel();
        let stop = Arc::new(Notify::new());
        let (tell, id) = (self.tell.clone(), order.id.clone());
        match command.spawn() {
            Ok(child) => {
                self.tasks
                    .spawn(watch_over(child, id, say, stop.clone(), tell));
            }
            Err(error) => {
                let why = format!("could not start {}: {error}", order.program);
                self.tasks.spawn(async move {
                    let _ = tell.send((id.clone(), Event::Complaint(why))).await;
                    let _ = tell.send((id, Event::Ended)).await;
                });
            }
        }
        let engine = Engine {
            note: String::new(),
            input,
            lines: VecDeque::new(),
            said: 0,
            size: 0,
            complaints: String::new(),
            stop,
            ended: None,
        };
        self.held.insert(order.id, engine);
    }

    /// `None` when only something about the engines that end has changed. Cancel safe.
    pub async fn next(&mut self) -> Option<(String, Event)> {
        tokio::select! {
            event = self.events.recv() => event,
            Some(_) = self.tasks.join_next(), if !self.tasks.is_empty() => None,
        }
    }

    /// Keeps what an engine did, and what the server is told of it.
    pub fn take_in(&mut self, id: String, event: Event) -> Option<ToServer> {
        let engine = self.held.get_mut(&id)?;
        Some(match event {
            Event::Line(line) => {
                engine.said += 1;
                engine.size += line.len();
                let at = now();
                engine.lines.push_back(Line {
                    at,
                    number: engine.said,
                    text: line.clone(),
                    answered: false,
                });
                if engine.size > UNSAVED {
                    engine
                        .complaints
                        .push_str("too much output that nobody saved\n");
                    engine.stop.notify_one();
                }
                ToServer::Said {
                    id,
                    number: engine.said,
                    line,
                    answered: false,
                    at,
                }
            }
            Event::Complaint(text) => {
                engine.complaints.push_str(&text);
                let extra = engine.complaints.len().saturating_sub(COMPLAINTS);
                let cut = (extra..).find(|at| engine.complaints.is_char_boundary(*at));
                engine.complaints.drain(..cut.unwrap_or_default());
                ToServer::Complained { id, text }
            }
            Event::Ended => {
                let at = now();
                engine.ended = Some(at);
                ToServer::EngineEnded { id, at }
            }
        })
    }

    pub fn say(&mut self, id: &str, line: String, answers: Option<u64>, note: Option<String>) {
        let Some(engine) = self.held.get_mut(id) else {
            return;
        };
        if let Some(number) = answers {
            // Saved already, or answered by the server before.
            let asked = engine.lines.iter_mut().find(|line| line.number == number);
            match asked {
                Some(asked) if !asked.answered => asked.answered = true,
                _ => return,
            }
        }
        if let Some(note) = note {
            engine.note = note;
        }
        let _ = engine.input.send(line);
    }

    /// Its turn is over. It waits for the next one, and ends with the server.
    pub fn rest(&mut self, id: &str) {
        if let Some(engine) = self.held.get_mut(id) {
            engine.note.clear();
        }
    }

    pub fn saved(&mut self, id: &str, upto: u64) {
        let Some(engine) = self.held.get_mut(id) else {
            return;
        };
        while let Some(line) = engine.lines.pop_front_if(|line| line.number <= upto) {
            engine.size -= line.text.len();
        }
    }

    pub fn let_go(&mut self, id: &str) {
        if let Some(engine) = self.held.remove(id) {
            engine.stop.notify_one();
        }
    }

    pub fn let_all_go(&mut self) {
        for (_, engine) in self.held.drain() {
            engine.stop.notify_one();
        }
    }

    /// Without a server only those go on that work on a turn.
    pub fn left_alone(&mut self) {
        self.held.retain(|_, engine| {
            if engine.note.is_empty() {
                engine.stop.notify_one();
            }
            !engine.note.is_empty()
        });
    }

    /// Also those that were let go have ended, with all that they started.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty() && self.tasks.is_empty()
    }

    pub fn work(&self) -> bool {
        self.held.values().any(|engine| engine.ended.is_none())
    }

    /// What the next server is told first: which engines there are.
    pub fn found(&self) -> Vec<ToServer> {
        let engine = |(id, engine): (&String, &Engine)| ToServer::Engine {
            id: id.clone(),
            note: engine.note.clone(),
        };
        self.held.iter().map(engine).collect()
    }

    /// And then all that nobody saved.
    pub fn unsaved(&self) -> Vec<ToServer> {
        let mut told = vec![];
        for (id, engine) in &self.held {
            let id = || id.clone();
            if !engine.complaints.is_empty() {
                let text = engine.complaints.clone();
                told.push(ToServer::Complained { id: id(), text });
            }
            told.extend(engine.lines.iter().map(|line| ToServer::Said {
                id: id(),
                number: line.number,
                line: line.text.clone(),
                answered: line.answered,
                at: line.at,
            }));
            if let Some(at) = engine.ended {
                told.push(ToServer::EngineEnded { id: id(), at });
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo() -> Engines {
        let mut engines = Engines::default();
        engines.start(EngineOrder {
            id: "eng_1".into(),
            program: "/bin/cat".into(),
            args: vec![],
            cwd: "/".into(),
            env: vec![],
        });
        engines
    }

    /// Whether the engine is stopped after this many of the longest lines.
    async fn stopped(lines: u64, saved: bool, turn: Option<&str>) -> bool {
        let mut engines = echo();
        engines.say("eng_1", String::new(), None, turn.map(str::to_owned));
        for number in 1..=lines {
            let line = Event::Line("x".repeat(LINE as usize));
            engines.take_in("eng_1".into(), line);
            if saved {
                engines.saved("eng_1", number);
            }
        }
        let complains = engines.held["eng_1"].complaints.contains("nobody saved");
        let stopped = tokio::time::timeout(Duration::from_millis(300), async {
            while !engines.tasks.is_empty() {
                engines.tasks.join_next().await;
            }
        });
        assert_eq!(stopped.await.is_ok(), complains);
        complains
    }

    #[tokio::test]
    async fn an_engine_ends_when_too_much_of_it_is_not_saved() {
        let limit = UNSAVED as u64 / LINE;
        let turn = Some("msg_1");
        assert!(!stopped(limit, false, turn).await);
        assert!(stopped(limit + 1, false, turn).await);
        assert!(!stopped(limit + 1, true, turn).await);
    }

    /// The server reads the question only when it listens again, after it has sent the prompt.
    #[tokio::test]
    async fn a_question_from_before_the_turn_is_kept_and_answered_once() {
        let mut engines = echo();
        engines.take_in("eng_1".into(), Event::Line("may I?".into()));
        engines.say("eng_1", "prompt".into(), None, Some("msg_1".into()));
        let kept = format!("{:?}", engines.unsaved());
        assert!(kept.contains("may I?"), "{kept}");
        for answer in ["yes", "yes again", "last"] {
            let answers = (answer != "last").then_some(1);
            engines.say("eng_1", answer.into(), answers, None);
        }
        let mut heard = vec![];
        while heard.last().is_none_or(|line| line != "last") {
            let next = tokio::time::timeout(Duration::from_secs(2), engines.next());
            if let Some((_, Event::Line(line))) = next.await.expect("an echo") {
                heard.push(line);
            }
        }
        assert_eq!(heard, ["prompt", "yes", "last"]);
    }
}

//! The rules of sending, with a desk that only remembers what was asked of it.

use std::pin::pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Context, Poll, Waker};

use super::*;

fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the fakes never wait"),
    }
}

/// What a test sets up, and everything that happened, in order.
#[derive(Default)]
struct Fake {
    log: Mutex<Vec<String>>,
    /// Agents whose turn runs.
    running: Mutex<Vec<String>>,
    queue: Mutex<Vec<Item>>,
    stored: Mutex<Option<(String, String, String)>>,
    /// The same request arrives once more while the running turn is being stopped.
    repeated_at_stop: bool,
    /// The running turn ends while the message is being stored.
    ends_while_stored: bool,
    commits: std::sync::Arc<AtomicU32>,
    permission: Option<&'static str>,
    question: Option<&'static str>,
    goal: Option<bool>,
    broke: bool,
    plan: bool,
    missing: bool,
    limit: bool,
}

#[derive(Clone)]
struct Item {
    agent: &'static str,
    message: String,
    text: String,
    files: bool,
}

#[derive(Default)]
struct Db(std::sync::Arc<AtomicU32>);
struct Tx(std::sync::Arc<AtomicU32>);

impl Database for Db {
    type Tx = Tx;
    async fn begin(&self) -> Result<Tx> {
        Ok(Tx(self.0.clone()))
    }
    async fn read(&self) -> Result<Tx> {
        Ok(Tx(self.0.clone()))
    }
}

impl Transaction for Tx {
    async fn commit(self) -> Result<()> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

fn named(id: &str) -> &'static str {
    ["kai", "tess"]
        .into_iter()
        .find(|a| *a == id)
        .unwrap_or("?")
}

impl Fake {
    fn add(&self, what: impl Into<String>) {
        self.log.lock().unwrap().push(what.into());
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
    fn item(agent: &'static str, text: &str, files: bool) -> Item {
        Item {
            agent,
            message: format!("msg_{text}"),
            text: text.into(),
            files,
        }
    }
}

impl Gate<Tx> for Fake {
    type Chat = ChatKind;
    type Agent = &'static str;
    type Engine = ();
    type Slot = String;
    type Error = Error;

    fn about(&self, chat: &ChatKind) -> About {
        About {
            id: "c".into(),
            kind: *chat,
            read_only: false,
            unnamed: true,
        }
    }
    fn facts(&self, _: &()) -> EngineFacts {
        EngineFacts {
            id: "e".into(),
            name: "E".into(),
            read_only: false,
            startable: !self.missing,
        }
    }
    async fn budget(&self, _: &mut Tx, _: &ChatKind, _: &&str, _: &()) -> Result<Option<Card>> {
        Ok(self.broke.then(|| Card {
            id: "bgt".into(),
            scope: domain::ops::Scope::Space,
            scope_id: "s".into(),
            name: "S".into(),
            limit: domain::ops::Amount::Tokens(1),
            spent: domain::ops::Amount::Tokens(1),
            resets_at: String::new(),
            open: true,
            created_at: String::new(),
        }))
    }
    async fn plan_only(&self, _: &mut Tx, _: &ChatKind) -> Result<bool> {
        Ok(self.plan)
    }
    fn reserve(&self, _: &ChatKind, agent: &&'static str, _: &()) -> Result<String> {
        if self.limit {
            return Err(Error::new(Kind::RateLimited, "two turns"));
        }
        if self.running.lock().unwrap().iter().any(|a| a == agent) {
            return Err(Error::new(Kind::InvalidTransition, "running"));
        }
        Ok((*agent).into())
    }
}

impl Desk<Tx> for Fake {
    type Question = &'static str;
    type Item = Item;

    fn agent(&self, agent: &&'static str) -> AgentFacts {
        AgentFacts {
            id: (*agent).into(),
            name: agent.to_uppercase(),
            engine_id: "e".into(),
            soul: "soul".into(),
            skills: vec![],
        }
    }
    async fn replay(
        &self,
        _: &mut Tx,
        _: &str,
        _: &str,
    ) -> Result<Option<(String, String, String)>> {
        Ok(self.stored.lock().unwrap().clone())
    }
    async fn keep(&self, _: &mut Tx, _: &str, key: &str, _: &str, _: &str, _: &str) -> Result<()> {
        self.add(format!("keep {key}"));
        if self.ends_while_stored {
            self.running.lock().unwrap().clear();
        }
        Ok(())
    }
    fn fingerprint(&self, request: &str) -> String {
        request.into()
    }
    async fn open(&self, _: &mut Tx, kind: ChatKind, _: &str) -> Result<ChatKind> {
        Ok(kind)
    }
    async fn targets(&self, _: &mut Tx, _: &ChatKind, _: &str) -> Result<Vec<&'static str>> {
        Ok(vec!["kai"])
    }
    async fn find_agent(&self, _: &mut Tx, id: &str) -> Result<&'static str> {
        Ok(named(id))
    }
    async fn answer_permission(
        &self,
        _: &mut Tx,
        _: &str,
        _: &ChatKind,
        _: &str,
    ) -> Result<Option<String>> {
        Ok(self.permission.map(Into::into))
    }
    async fn question(&self, _: &mut Tx, _: &ChatKind) -> Result<Option<(String, &'static str)>> {
        Ok(self.question.map(|id| ("tess".into(), id)))
    }
    async fn answer_question(&self, _: &mut Tx, id: &'static str, _: &str) -> Result<String> {
        self.add("answer question");
        Ok(id.into())
    }
    async fn goal(&self, _: &mut Tx, _: &ChatKind, _: &str) -> Result<Option<GoalReply>> {
        Ok(self.goal.map(|clear| {
            if clear {
                GoalReply::Started("gol".into())
            } else {
                GoalReply::Ambiguous("which?".into())
            }
        }))
    }
    async fn reconcile(&self, _: &mut Tx, _: &ChatKind, agent: &str) -> Result<()> {
        self.add(format!("reconcile {agent}"));
        Ok(())
    }
    async fn post(&self, _: &mut Tx, _: &ChatKind, post: Post<'_>) -> Result<(String, String)> {
        match post {
            Post::User { text, queued, .. } => {
                self.add(format!(
                    "user {text}{}",
                    if queued { " (queued)" } else { "" }
                ));
            }
            Post::System(text) => self.add(format!("system {text}")),
        }
        Ok(("msg".into(), "{}".into()))
    }
    async fn save_files(&self, _: &mut Tx, _: &str, _: Vec<Attachment>) -> Result<()> {
        Ok(())
    }
    async fn typed(&self, _: &mut Tx, _: &ChatKind) -> Result<()> {
        Ok(())
    }
    async fn name_session(&self, _: &mut Tx, _: &ChatKind, title: &str) -> Result<()> {
        self.add(format!("title {title}"));
        Ok(())
    }
    async fn change_engine(&self, _: &mut Tx, _: &&'static str, engine: &str) -> Result<()> {
        self.add(format!("engine {engine}"));
        Ok(())
    }
    async fn finish(
        &self,
        _: &mut Tx,
        _: &ChatKind,
        items: &[Item],
        state: &str,
        error: Option<&str>,
    ) {
        for item in items {
            self.add(format!(
                "{state} {} {}",
                item.text,
                error.unwrap_or_default()
            ));
        }
    }
    async fn turn_failed(&self, _: &mut Tx, _: &ChatKind, agent: &str, _: &str) {
        self.add(format!("failed turn of {agent}"));
    }
    async fn withdraw(&self, _: &mut Tx, _: &ChatKind, message: &str) -> Result<Option<String>> {
        Ok(Some(message.into()))
    }
    fn engine(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn status(&self, _: &str) -> &'static str {
        if self.running.lock().unwrap().is_empty() {
            "idle"
        } else {
            "working"
        }
    }
    fn slot_agent(&self, slot: &String) -> String {
        slot.clone()
    }
    fn busy_for(&self, _: &ChatKind, agent: &str) -> bool {
        self.running.lock().unwrap().iter().any(|a| a == agent)
    }
    fn take_queued(&self, _: &str, agent: &str) -> Vec<Item> {
        let mut queue = self.queue.lock().unwrap();
        let (taken, kept) = queue.drain(..).partition(|item| item.agent == agent);
        *queue = kept;
        taken
    }
    fn cancel_queued(&self, _: &str, message: &str) -> bool {
        let mut queue = self.queue.lock().unwrap();
        let before = queue.len();
        queue.retain(|item| item.message != message);
        queue.len() < before
    }
    fn item(
        &self,
        _: &ChatKind,
        agent: &&'static str,
        _: &(),
        message: &str,
        text: &str,
        files: bool,
    ) -> Item {
        Item {
            agent,
            message: message.into(),
            text: text.into(),
            files,
        }
    }
    fn waiting<'a>(&self, item: &'a Item) -> Waiting<'a> {
        Waiting {
            agent_id: item.agent,
            message_id: &item.message,
            text: &item.text,
            has_files: item.files,
        }
    }
    fn item_turn<'a>(&self, item: &'a Item) -> (&'a &'static str, &'a ()) {
        (&item.agent, &())
    }
    fn enqueue(&self, item: Item) -> Result<()> {
        self.add(format!("enqueue {}", item.text));
        self.queue.lock().unwrap().push(item);
        Ok(())
    }
    fn stop(&self, _: &str) {
        self.add("stop");
        // The stopped turn wakes the queue, which takes whatever still waits.
        for item in self.queue.lock().unwrap().drain(..) {
            self.add(format!("drained {}", item.text));
        }
        if self.repeated_at_stop {
            *self.stored.lock().unwrap() =
                Some(("session:ses".into(), "now".into(), "first".into()));
        }
    }
    async fn pause(&self) {
        // The stopped turn lets go after the first wait.
        self.running.lock().unwrap().clear();
    }
    fn launch(&self, _: &ChatKind, slot: String, text: String, _: String) {
        self.add(format!("launch {slot}: {text}"));
    }
    fn drain(&self, _: &ChatKind, agent: String) {
        self.add(format!("drain {agent}"));
    }
    fn start_goal(&self, goal: &str) {
        self.add(format!("start {goal}"));
    }
    fn tell(&self) {
        self.add("tell");
    }
    fn budget_error(&self, _: &Card) -> Error {
        Error::new(Kind::Forbidden, "no money")
    }
    fn budget_detail(&self, _: &Card) -> String {
        "no money".into()
    }
    fn detail(&self, error: &Error) -> String {
        error.detail.clone()
    }
}

fn message(text: &str, delivery: Delivery) -> Incoming {
    Incoming {
        kind: ChatKind::Session,
        external: "ses".into(),
        device: "dev".into(),
        key: "k".into(),
        request: text.into(),
        text: text.into(),
        delivery,
        quotes: vec![],
        files: vec![],
    }
}

fn render(sent: &Sent) -> String {
    format!(
        "{:?} {:?} {}",
        sent.routed_to, sent.answered_card, sent.queued
    )
}

fn db(desk: &Fake) -> Db {
    Db(desk.commits.clone())
}

fn say(desk: &Fake, incoming: Incoming) -> std::result::Result<String, Kind> {
    now(send(&db(desk), desk, incoming, render)).map_err(|error| error.kind)
}

fn busy() -> Fake {
    Fake {
        running: Mutex::new(vec!["kai".into()]),
        ..Fake::default()
    }
}

#[test]
fn a_command_a_permission_a_question_and_a_goal_take_the_text_in_this_order() {
    struct Case {
        name: &'static str,
        desk: Fake,
        text: &'static str,
        answer: &'static str,
        log: &'static [&'static str],
    }
    let all = || Fake {
        permission: Some("prm"),
        question: Some("qst"),
        goal: Some(true),
        ..Fake::default()
    };
    let cases = [
        Case {
            name: "a command",
            desk: all(),
            text: "/goal",
            answer: "[] None false",
            log: &[
                "user /goal",
                "system No active goal",
                "title /goal",
                "keep k",
                "tell",
            ],
        },
        Case {
            name: "a typed permission",
            desk: all(),
            text: "yes",
            answer: "[] Some(\"prm\") false",
            log: &["user yes", "title yes", "keep k", "tell"],
        },
        Case {
            name: "a question is answered by the one who asked",
            desk: Fake {
                permission: None,
                ..all()
            },
            text: "blue",
            answer: "[\"tess\"] Some(\"qst\") false",
            log: &[
                "answer question",
                "user blue",
                "title blue",
                "keep k",
                "tell",
                "launch tess: blue",
            ],
        },
        Case {
            name: "a goal starts",
            desk: Fake {
                goal: Some(true),
                ..Fake::default()
            },
            text: "go",
            answer: "[] Some(\"gol\") false",
            log: &["user go", "title go", "keep k", "tell", "start gol"],
        },
        Case {
            name: "an unclear goal is asked about",
            desk: Fake {
                goal: Some(false),
                ..Fake::default()
            },
            text: "go",
            answer: "[] None false",
            log: &["user go", "system which?", "title go", "keep k", "tell"],
        },
        Case {
            name: "else the agent runs",
            desk: Fake::default(),
            text: "hi",
            answer: "[\"kai\"] None false",
            log: &["user hi", "title hi", "keep k", "tell", "launch kai: hi"],
        },
    ];
    for case in cases {
        let got = say(&case.desk, message(case.text, Delivery::Default));
        assert_eq!(got.as_deref(), Ok(case.answer), "{}", case.name);
        assert_eq!(case.desk.take(), case.log, "{}", case.name);
    }
}

#[test]
fn a_busy_chat_refuses_queues_or_stops() {
    let desk = busy();
    assert_eq!(
        say(&desk, message("hi", Delivery::Default)),
        Err(Kind::InvalidTransition)
    );
    assert!(desk.take().is_empty(), "nothing is stored");

    let got = say(&desk, message("hi", Delivery::Queue));
    assert_eq!(got.as_deref(), Ok("[\"kai\"] None true"));
    assert_eq!(
        desk.take(),
        [
            "user hi (queued)",
            "title hi",
            "keep k",
            "tell",
            "enqueue hi"
        ]
    );

    // The turn that stops hands over what waited up to the first file, which stays queued.
    let desk = busy();
    *desk.queue.lock().unwrap() = vec![
        Fake::item("kai", "one", false),
        Fake::item("kai", "file", true),
        Fake::item("kai", "after", false),
    ];
    let got = say(&desk, message("now", Delivery::Interrupt));
    assert_eq!(got.as_deref(), Ok("[\"kai\"] None false"));
    assert_eq!(
        desk.take(),
        [
            "stop",
            "completed one ",
            "user now",
            "title now",
            "keep k",
            "tell",
            "enqueue file",
            "enqueue after",
            "launch kai: one\n\nnow",
        ]
    );
}

#[test]
fn a_turn_that_ended_meanwhile_leaves_no_message_behind() {
    let desk = Fake {
        ends_while_stored: true,
        ..busy()
    };
    let got = say(&desk, message("hi", Delivery::Queue));
    assert_eq!(got.as_deref(), Ok("[\"kai\"] None true"));
    assert_eq!(desk.take()[3..], ["tell", "enqueue hi", "drain kai"]);
}

#[test]
fn an_interrupt_that_was_answered_meanwhile_sends_nothing() {
    let desk = Fake {
        repeated_at_stop: true,
        ..busy()
    };
    let got = say(&desk, message("now", Delivery::Interrupt));
    assert_eq!(got.as_deref(), Ok("first"));
    assert_eq!(desk.take(), ["stop"]);
}

#[test]
fn one_key_means_one_message() {
    let stored = |request: &str| Fake {
        stored: Mutex::new(Some(("session:ses".into(), request.into(), "first".into()))),
        ..Fake::default()
    };
    let desk = stored("hi");
    assert_eq!(
        say(&desk, message("hi", Delivery::Default)).as_deref(),
        Ok("first")
    );
    assert!(desk.take().is_empty());
    assert_eq!(
        say(&stored("other"), message("hi", Delivery::Default)),
        Err(Kind::IdempotencyConflict)
    );
}

#[test]
fn a_turn_needs_money_a_level_the_engine_can_keep_and_its_program() {
    let cases = [
        (
            Fake {
                broke: true,
                ..Fake::default()
            },
            Kind::Forbidden,
            &["reconcile kai", "tell"][..],
        ),
        (
            Fake {
                plan: true,
                ..Fake::default()
            },
            Kind::EngineUnsupported,
            &[][..],
        ),
        (
            Fake {
                missing: true,
                ..Fake::default()
            },
            Kind::Engine,
            &[][..],
        ),
        (
            Fake {
                limit: true,
                ..Fake::default()
            },
            Kind::RateLimited,
            &[][..],
        ),
    ];
    for (desk, kind, log) in cases {
        // A limit of the engine is not waited for, unlike a chat that is busy.
        assert_eq!(say(&desk, message("hi", Delivery::Queue)), Err(kind));
        assert_eq!(desk.take(), log, "{kind:?}");
        // What the limits decided about a refused turn is kept, nothing else of the message.
        let kept = u32::from(kind == Kind::Forbidden);
        assert_eq!(desk.commits.load(Ordering::Relaxed), kept, "{kind:?}");
    }
}

#[test]
fn an_engine_command_changes_an_idle_agent_only() {
    let command = |desk: &Fake, text: &str| {
        let mut incoming = message(text, Delivery::Default);
        incoming.kind = ChatKind::Agent;
        say(desk, incoming)
    };
    let desk = Fake::default();
    assert!(command(&desk, "/engine x").is_ok());
    assert_eq!(
        desk.take()[..3],
        ["engine e", "user /engine x", "system Engine set to E"]
    );
    assert_eq!(command(&busy(), "/engine x"), Err(Kind::InvalidTransition));
}

#[test]
fn the_queue_becomes_one_turn_that_ends_with_the_first_file() {
    let filled = |desk: Fake| {
        *desk.queue.lock().unwrap() = vec![
            Fake::item("kai", "a", false),
            Fake::item("kai", "b", true),
            Fake::item("kai", "c", false),
            Fake::item("tess", "d", false),
        ];
        desk
    };
    let drain = |desk: &Fake| now(next(&db(desk), desk, &ChatKind::Session, "kai"));
    let left = |desk: &Fake| {
        desk.queue
            .lock()
            .unwrap()
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>()
    };

    let desk = filled(Fake::default());
    assert_eq!(
        drain(&desk),
        Some(("kai".into(), "a\n\nb".into(), "msg_b".into()))
    );
    assert_eq!(left(&desk), ["d", "c"]);
    assert_eq!(
        desk.take(),
        ["completed a ", "completed b ", "enqueue c", "tell"]
    );

    // A chat that is busy again keeps them all, in their order.
    let desk = filled(busy());
    assert_eq!(drain(&desk), None);
    assert_eq!(left(&desk), ["d", "a", "b", "c"]);

    // Any other refusal ends them, and says why.
    let desk = filled(Fake {
        broke: true,
        ..Fake::default()
    });
    assert_eq!(drain(&desk), None);
    assert_eq!(left(&desk), ["d"]);
    assert_eq!(
        desk.take(),
        [
            "reconcile kai",
            "failed a no money",
            "failed b no money",
            "failed c no money",
            "failed turn of kai",
            "tell",
        ]
    );

    assert_eq!(drain(&Fake::default()), None);
}

#[test]
fn only_a_message_that_still_waits_is_taken_back() {
    let desk = Fake::default();
    *desk.queue.lock().unwrap() = vec![Fake::item("kai", "a", false)];
    let take_back = |id: &str| {
        now(cancel(&db(&desk), &desk, ChatKind::Session, "ses", id)).map_err(|error| error.kind)
    };
    assert_eq!(take_back("msg_a"), Ok("msg_a".into()));
    assert_eq!(take_back("msg_a"), Err(Kind::NotFound));
}

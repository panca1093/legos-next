//! The rules of engines, with programs and a store that only remember what was asked of them.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::task::{Context, Poll, Waker};

use domain::engines::{Ending, PollResult, Recipe, UsageWindow, presets};

use super::ports::Page;
use super::*;

fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the fakes never wait"),
    }
}

/// Everything that happened, in order.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn add(&self, what: impl Into<String>) {
        self.0.lock().unwrap().push(what.into());
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

type Hook = Box<dyn Fn() + Send + Sync>;

#[derive(Clone, Default)]
struct Store {
    log: Log,
    head: Arc<AtomicI64>,
    broken: Arc<AtomicBool>,
    probe: Arc<Mutex<Probe>>,
    before_head: Arc<Mutex<Option<Hook>>>,
}

impl Database for Store {
    type Tx = Self;
    async fn begin(&self) -> Result<Self> {
        Ok(self.clone())
    }
    async fn read(&self) -> Result<Self> {
        Ok(self.clone())
    }
}

impl Transaction for Store {
    async fn commit(self) -> Result<()> {
        Ok(())
    }
}

impl Moment for Store {
    async fn head(&mut self) -> Result<i64> {
        let hook = self.before_head.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        Ok(self.head.load(Ordering::Relaxed))
    }
    fn now(&self) -> String {
        "2026-12-24T00:00:00.000Z".into()
    }
}

impl Probes for Store {
    async fn probe(&mut self, _: &Engine) -> Result<(Probe, i64)> {
        Ok((self.probe.lock().unwrap().clone(), 1))
    }
}

impl Events<Event> for Store {
    async fn publish(&mut self, event: &Event) -> Result<()> {
        if self.broken.load(Ordering::Relaxed) {
            return Err(Error::internal());
        }
        self.head.fetch_add(1, Ordering::Relaxed);
        self.log.add(match event {
            Event::Prepare { prepared, .. } => format!("{} {:?}", prepared.state, prepared.cause),
            Event::SignIn(step) => format!("sign-in {}", step.state),
            Event::Usage(item) => format!("usage {:?}", item.percent),
        });
        Ok(())
    }
}

struct Tools {
    log: Log,
    status: Mutex<Status>,
    has_key: AtomicBool,
    installs: bool,
    needs_sign_in: bool,
    percent: Mutex<f64>,
}

struct Tool(Option<Page>);

impl SignIn for Tool {
    fn kind(&self) -> &'static str {
        "browser_code"
    }
    async fn next(&mut self) -> Option<Page> {
        self.0.take()
    }
    async fn open(&mut self, _: &Page) {}
    async fn finish(&mut self) -> Ending {
        Ending::Exited {
            clean: true,
            submitted: true,
        }
    }
    fn release(&self) {}
}

fn used(percent: f64) -> PollResult {
    PollResult::Ok {
        plan: None,
        windows: vec![UsageWindow {
            window: "5h".into(),
            percent,
            resets_at: None,
        }],
    }
}

impl Programs for Tools {
    type SignIn = Tool;

    fn is_installed(&self, _: &Engine) -> bool {
        true
    }
    async fn install_if_missing(&self, _: &Engine) -> std::result::Result<(), Failure> {
        if self.installs {
            return Ok(());
        }
        Err(Failure("offline", "a detail for the log".into()))
    }
    async fn needs_sign_in(&self, _: &Engine) -> std::result::Result<bool, Failure> {
        Ok(self.needs_sign_in)
    }
    async fn poll(&self, engines: &[Engine]) -> Vec<(String, PollResult)> {
        let percent = *self.percent.lock().unwrap();
        engines
            .iter()
            .map(|engine| (engine.id(), used(percent)))
            .collect()
    }
    async fn status(&self, engine: &Engine, _: &Recipe, with_key: bool) -> Status {
        if with_key && self.has_key(engine) {
            return Status::ApiKey;
        }
        std::mem::replace(&mut *self.status.lock().unwrap(), Status::Unknown)
    }
    fn has_screen(&self) -> bool {
        true
    }
    async fn sign_in(&self, _: &Engine, _: &Recipe, _: bool, _: bool) -> Result<Tool> {
        self.log.add("tool started");
        Ok(Tool(None))
    }
    fn active(&self, _: &str) -> Option<Active> {
        None
    }
    async fn submit(&self, _: &str, code: &str) -> Result<&'static str> {
        self.log.add(format!("typed {code}"));
        Ok("browser_code")
    }
    async fn cancel(&self, _: &str) {
        self.log.add("cancel");
    }
    fn takes_key(&self, _: &Engine) -> bool {
        true
    }
    fn has_key(&self, _: &Engine) -> bool {
        self.has_key.load(Ordering::Relaxed)
    }
    async fn check_key(&self, _: &Engine, _: &str) -> Result<()> {
        self.log.add("check key");
        Ok(())
    }
    fn save_key(&self, _: &Engine, _: &str) -> Result<()> {
        self.log.add("save key");
        Ok(())
    }
    fn delete_key(&self, _: &Engine) -> Result<()> {
        self.log.add("delete key");
        Ok(())
    }
}

struct Here {
    log: Log,
    engines: Vec<Engine>,
}

impl Changes for Here {
    fn notify(&self) {
        self.log.add("notify");
    }
}

impl Node for Here {
    fn engines(&self) -> &[Engine] {
        &self.engines
    }
    fn is_local(&self) -> bool {
        true
    }
    fn restart_engines(&self) {
        self.log.add("restart");
    }
}

struct Fakes;

impl Adapters for Fakes {
    type Db = Store;
    type Programs = Tools;
    type Node = Here;
}

const ID: &str = "eng_claude";
const DESKTOP: Caller = Caller {
    same_machine: true,
    desktop: true,
};

/// One engine, Claude Code, installed and signed out.
fn engines() -> (Engines<Fakes>, Log) {
    let log = Log::default();
    let engines = Engines {
        db: Store {
            log: log.clone(),
            ..Store::default()
        },
        programs: Tools {
            log: log.clone(),
            status: Mutex::new(Status::Out),
            has_key: AtomicBool::new(false),
            installs: true,
            needs_sign_in: false,
            percent: Mutex::new(10.0),
        },
        node: Here {
            log: log.clone(),
            engines: presets().into_iter().filter(|e| e.id() == ID).collect(),
        },
        usage: Usage::default(),
        preparing: Preparing::default(),
    };
    (engines, log)
}

#[test]
fn an_account_sign_in_removes_a_stored_key() {
    for (has_key, status, want) in [
        (
            true,
            Status::In(None),
            vec!["delete key", "restart", "sign-in signed_in", "notify"],
        ),
        (false, Status::In(None), vec!["sign-in signed_in", "notify"]),
        (true, Status::Out, vec!["sign-in failed", "notify"]),
    ] {
        let (engines, log) = engines();
        engines.programs.has_key.store(has_key, Ordering::Relaxed);
        *engines.programs.status.lock().unwrap() = status;
        let engine = engines.engine(ID).unwrap().clone();
        now(engines.follow(engine, Tool(None)));
        assert_eq!(log.take(), want);
    }
}

#[test]
fn a_key_is_saved_after_a_running_sign_in_ended_and_engines_start_again() {
    let (engines, log) = engines();
    now(engines.save_key(ID, DESKTOP, Ok("key"))).unwrap();
    assert_eq!(
        log.take(),
        [
            "check key",
            "cancel",
            "save key",
            "restart",
            "sign-in signed_in",
            "notify"
        ]
    );
    now(engines.delete_key(ID, DESKTOP)).unwrap();
    assert_eq!(log.take(), ["delete key", "restart"]);
}

#[test]
fn nothing_that_ends_a_line_is_typed_into_the_sign_in() {
    let (engines, log) = engines();
    for code in ["a\rb", "a\nb", "a\u{1b}b"] {
        assert_eq!(
            now(engines.submit_code(ID, Ok(code))).unwrap_err().kind,
            Kind::Validation
        );
        let refused = now(engines.save_key(ID, DESKTOP, Ok(code))).err();
        assert_eq!(refused.unwrap().kind, Kind::Validation);
    }
    assert!(log.take().is_empty());
    now(engines.submit_code(ID, Ok("good"))).unwrap();
    assert_eq!(log.take(), ["typed good", "sign-in finishing", "notify"]);
}

#[test]
fn a_sign_in_starts_only_when_it_is_known_to_be_needed() {
    let force = How {
        force: true,
        manual: false,
    };
    for (status, how, want) in [
        (Status::Out, How::default(), Ok("running")),
        (Status::In(None), How::default(), Ok("already")),
        (Status::ApiKey, How::default(), Ok("already")),
        (Status::Unknown, How::default(), Err(Kind::Engine)),
        (Status::Unknown, force, Ok("running")),
    ] {
        let (engines, _) = engines();
        *engines.programs.status.lock().unwrap() = status;
        let got = now(engines.sign_in(ID, DESKTOP, Ok(how)));
        let got = got.map(|started| match started {
            Started::Already(_) => "already",
            Started::Running(..) => "running",
        });
        assert_eq!(got.map_err(|error| error.kind), want);
    }
}

#[test]
fn a_preparation_runs_once_and_tells_how_it_ended() {
    for (installs, needs_sign_in, want) in [
        (true, false, "ready None"),
        (true, true, "needs_login None"),
        (false, false, "failed Some(\"offline\")"),
    ] {
        let (mut engines, log) = engines();
        engines.programs.installs = installs;
        engines.programs.needs_sign_in = needs_sign_in;
        let slot = engines.start_preparing(ID).unwrap().unwrap();
        assert!(
            engines.start_preparing(ID).unwrap().is_none(),
            "it runs already"
        );
        now(engines.prepare(slot));
        assert_eq!(log.take(), ["preparing None", "notify", want, "notify"]);
        assert!(
            engines.start_preparing(ID).unwrap().is_some(),
            "it may run again"
        );
    }
}

#[test]
fn usage_is_told_when_it_changed_and_again_after_a_failure() {
    let (engines, log) = engines();
    now(engines.poll_usage()).unwrap();
    assert_eq!(log.take(), ["usage Some(10.0)", "notify"]);
    now(engines.poll_usage()).unwrap();
    assert!(log.take().is_empty(), "nothing changed");

    *engines.programs.percent.lock().unwrap() = 20.0;
    engines.db.broken.store(true, Ordering::Relaxed);
    assert!(now(engines.poll_usage()).is_err());
    assert!(log.take().is_empty());
    engines.db.broken.store(false, Ordering::Relaxed);
    assert_eq!(now(engines.usage()).unwrap().0[0].percent, Some(10.0));
    now(engines.poll_usage()).unwrap();
    assert_eq!(log.take(), ["usage Some(20.0)", "notify"]);
}

#[test]
fn usage_is_asked_for_only_so_often_and_only_of_engines_that_work() {
    let (engines, _) = engines();
    assert_eq!(now(engines.refresh_usage()).unwrap().len(), 1);
    let again = now(engines.refresh_usage()).unwrap_err();
    assert_eq!(again.kind, Kind::RateLimited);
    for (ok, want) in [(None, 1), (Some(true), 1), (Some(false), 0)] {
        engines.db.probe.lock().unwrap().ok = ok;
        assert_eq!(now(engines.poll_usage()).unwrap().len(), want, "{ok:?}");
    }
}

#[test]
fn a_client_never_gets_old_usage_with_the_number_of_a_newer_event() {
    let db = Store::default();
    let usage = Arc::new(Usage::default());
    let engine: Vec<Engine> = presets().into_iter().take(1).collect();
    let id = engine[0].id();
    now(usage.update(&db, vec![(id.clone(), used(1.0))])).unwrap();
    // The change comes in while the client reads.
    let (usage2, db2) = (usage.clone(), db.clone());
    *db.before_head.lock().unwrap() = Some(Box::new(move || {
        now(usage2.update(&db2, vec![(id.clone(), used(2.0))])).unwrap();
    }));
    let (items, head) = now(usage.shown(&db, &engine)).unwrap();
    assert_eq!((items[0].percent, head), (Some(2.0), 2));
}

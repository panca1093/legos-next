//! What settings, budgets, metrics and the activity log need from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::ops::{
    Bucket, Cap, Card, Entry, Event, Period, Point, Sample, Scope, Settings, Totals, Waiting, Whose,
};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// What runs cost and how long they took, and the log, inside one transaction.
pub trait Ledger: Send {
    fn period(&mut self) -> impl Future<Output = Result<Period>> + Send;
    fn totals(
        &mut self,
        from: &str,
        until: Option<&str>,
        whose: Whose<'_>,
    ) -> impl Future<Output = Result<Totals>> + Send;
    /// Whether this engine, or any, has ended runs of which none reported a cost.
    fn has_unpriced(&mut self, engine: Option<&str>) -> impl Future<Output = Result<bool>> + Send;
    fn samples(
        &mut self,
        from: &str,
        whose: Whose<'_>,
    ) -> impl Future<Output = Result<Vec<Sample>>> + Send;
    fn activity(
        &mut self,
        filter: &ActivityFilter,
    ) -> impl Future<Output = Result<Vec<Entry>>> + Send;
    /// Whether something measured changed since clients were last told.
    fn metrics_changed(&mut self) -> impl Future<Output = Result<bool>> + Send;
    /// Seconds until clients may be told again; not above zero means now.
    fn tick_delay(&mut self) -> impl Future<Output = Result<i64>> + Send;
    fn clear_metrics_changed(&mut self) -> impl Future<Output = Result<()>> + Send;
}

/// The settings, the cards of reached limits, and the work that waits for them.
pub trait Limits: Send {
    /// The settings and their version, which is 0 until they are first changed.
    fn settings(&mut self) -> impl Future<Output = Result<(Settings, i64)>> + Send;
    fn save_settings(&mut self, settings: &Settings) -> impl Future<Output = Result<()>> + Send;
    fn cards(&mut self) -> impl Future<Output = Result<Vec<Card>>> + Send;
    fn save_card(&mut self, card: &Card) -> impl Future<Output = Result<()>> + Send;
    fn waiting(&mut self) -> impl Future<Output = Result<Vec<Waiting>>> + Send;
    fn stop_waiting(&mut self, issue: &str) -> impl Future<Output = Result<()>> + Send;
}

pub struct Agent {
    pub id: String,
    pub name: String,
    pub space_ids: Vec<String>,
    pub engine_id: String,
}

pub struct Issue {
    pub agent_id: String,
    pub space_id: String,
    pub status: String,
    pub updated_at: String,
}

/// Questions to the areas right of ops, answered inside the same transaction.
pub trait Neighbours: Send {
    /// The limit of a space or agent that is there, not archived, and has one.
    fn cap(&mut self, scope: Scope, id: &str) -> impl Future<Output = Result<Option<Cap>>> + Send;
    fn agent(&mut self, id: &str) -> impl Future<Output = Result<Option<Agent>>> + Send;
    fn agents(&mut self) -> impl Future<Output = Result<Vec<Agent>>> + Send;
    /// Issues that changed since then.
    fn issues(&mut self, from: &str) -> impl Future<Output = Result<Vec<Issue>>> + Send;
    fn goals_done(
        &mut self,
        from: &str,
        space: Option<&str>,
    ) -> impl Future<Output = Result<i64>> + Send;
    /// Whether the goal still runs and the issue has not started.
    fn can_start(&mut self, waiting: &Waiting) -> impl Future<Output = Result<bool>> + Send;
}

/// The running node.
pub trait Node: Changes {
    fn has_engine(&self, id: &str) -> bool;
    /// Drives a goal on in the background.
    fn start_goal(&self, goal: &str);
    /// Applies changed settings to engines, tells clients, and lets waiting work try again.
    fn settings_changed(&self);
}

/// Time where the node runs.
pub trait Calendar: Send + Sync {
    /// The time this many hours ago.
    fn hours_ago(&self, hours: i64) -> String;
    /// Runs and finished issues per hour, day or month since `from`, empty ones included.
    fn group(
        &self,
        from: &str,
        bucket: Bucket,
        runs: &[Sample],
        issues_done: &[String],
    ) -> Result<Vec<Point>>;
}

#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    pub space_id: Option<String>,
    pub actor: Option<String>,
    pub entity: Option<String>,
    pub entity_id: Option<String>,
    pub action: Option<String>,
    /// The new state of a transition.
    pub to: Option<String>,
    pub from: Option<String>,
    pub until: Option<String>,
    pub after_seq: i64,
    pub limit: i64,
    /// The newest matching rows instead of the oldest.
    pub latest: bool,
}

/// All of it on one connection, which may be inside a transaction of a caller.
pub trait OpsStore: Moment + Ledger + Limits + Neighbours + Events<Event> {}
impl<T: Moment + Ledger + Limits + Neighbours + Events<Event>> OpsStore for T {}

/// The adapters that ops runs on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: OpsStore + Transaction>;
    type Node: Node;
    type Calendar: Calendar;
}

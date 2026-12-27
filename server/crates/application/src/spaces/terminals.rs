//! Who may open a terminal, where it starts, and what is told about it.

use domain::security::{may_use_terminals, terminal_target};
use domain::spaces::{Given, OpenTerminal, Terminal, dimension};
use domain::{Error, Kind, Result};

use super::ports::{Adapters, Ended, Event, Node, Records, Repos, Shells};
use super::{Spaces, conflict, invalid};
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::security::ports::Devices as _;
use crate::security::{self, authenticate};

const MAX_RUNNING: usize = 16;

/// A new terminal as the request describes it.
pub struct Open {
    pub cols: Option<u64>,
    pub rows: Option<u64>,
    pub worktree: Given<String>,
    pub source: Given<String>,
    pub title: Given<String>,
}

pub type Shell<A> = <<A as Adapters>::Shells as Shells>::Shell;

/// A shell that was started. It has to be followed, also when it could not be announced.
pub enum Opened<A: Adapters> {
    Ran(Box<Terminal>, Shell<A>),
    Failed(Error, Shell<A>),
}

type Raw<A> = <<<A as Adapters>::Db as Database>::Tx as Records>::Raw;

fn named(field: &Given<String>) -> bool {
    !matches!(field, Given::Absent | Given::Null)
}

fn outside(detail: &str) -> Error {
    Error::new(Kind::OutsideSpace, detail)
}

impl<A: Adapters> Spaces<A> {
    /// The terminal switch and the permission of the device, read after waiting for the lock.
    async fn authorized(&self, token: Option<&str>) -> Result<<A::Node as Node>::Switch<'_>> {
        let switch = self.node.hold_switch().await;
        let device = authenticate(&self.devices, token).await?;
        may_use_terminals(A::Node::terminals_enabled(&switch), device.terminal)?;
        Ok(switch)
    }

    /// `asked` is what the request says, or why it could not be read.
    pub async fn open_terminal(
        &self,
        token: Option<&str>,
        asked: Result<Open>,
    ) -> Result<Opened<A>> {
        let _paths = self.node.hold_paths().await;
        let switch = self.node.hold_switch().await;
        let device = authenticate(&self.devices, token).await?;
        if self.node.is_stopping() {
            return Err(Error::new(Kind::ShuttingDown, "The node is shutting down"));
        }
        if let Err(error) = may_use_terminals(A::Node::terminals_enabled(&switch), device.terminal)
        {
            let mut tx = self.db.begin().await?;
            tx.record_denied(&error.detail).await?;
            tx.commit().await?;
            return Err(error);
        }
        let asked = asked?;
        let cols = dimension(asked.cols, "cols")?;
        let rows = dimension(asked.rows, "rows")?;
        let (worktree_id, source_id, path, studio, space_id) = {
            let mut tx = self.db.read().await?;
            match (named(&asked.worktree), named(&asked.source)) {
                (true, false) => {
                    let id = asked.worktree.required("worktree_id", 128)?;
                    let tree = tx.worktree(id).await?;
                    if !tree.active {
                        return Err(conflict("The worktree is no longer available"));
                    }
                    let source = tx.source(&tree.source_id).await?;
                    let studio = (!tree.external).then(|| id.to_owned());
                    (
                        Some(id.to_owned()),
                        None,
                        tree.path,
                        studio,
                        source.space_id,
                    )
                }
                (false, true) => {
                    let id = asked.source.required("source_id", 128)?;
                    let source = tx.source(id).await?;
                    if !matches!(source.kind.as_str(), "repo" | "folder") {
                        return Err(outside("Choose a local repository or folder"));
                    }
                    (
                        None,
                        Some(id.to_owned()),
                        source.path,
                        None,
                        source.space_id,
                    )
                }
                _ => return Err(invalid("Choose exactly one worktree_id or source_id")),
            }
        };
        let cwd = self.repos.terminal_dir(&path, studio.as_deref())?;
        if self.shells.occupied() >= MAX_RUNNING {
            return Err(Error::new(
                Kind::RateLimited,
                "Close a terminal before opening another",
            ));
        }
        let shell = self.shells.program();
        let title = if named(&asked.title) {
            asked.title.required("title", 128)?.to_owned()
        } else {
            shell.rsplit('/').next().unwrap_or_default().to_owned()
        };
        let (id, created_at) = {
            let tx = self.db.read().await?;
            (tx.new_id("trm"), tx.now())
        };
        let terminal = Terminal {
            id,
            space_id,
            worktree_id,
            source_id,
            cwd,
            shell,
            title,
            cols,
            rows,
            state: "running",
            exit_code: None,
            created_at,
        };
        let shell = self.shells.spawn(terminal.clone(), &device.id).await?;
        let created = Event::<Raw<A>>::TerminalCreated(terminal.clone());
        let saved = async {
            let mut tx = self.db.begin().await?;
            tx.publish(&created).await?;
            tx.commit().await
        };
        if let Err(error) = saved.await {
            self.shells.discard(&shell);
            return Ok(Opened::Failed(error, shell));
        }
        self.shells.keep(&shell);
        self.node.notify();
        Ok(Opened::Ran(Box::new(terminal), shell))
    }

    /// Takes over the terminals that ran on without a server. All of them have to be followed;
    /// those whose device may not use terminals any more are ending.
    pub async fn resume_terminals(&self) -> Vec<Shell<A>> {
        let switch = self.node.hold_switch().await;
        let enabled = A::Node::terminals_enabled(&switch);
        let resumed = self.shells.resume().await;
        let mut shells = vec![];
        let mut failed = None;
        let mut left = vec![];
        for (owner, shell) in resumed.running {
            self.shells.keep(&shell);
            // Not knowing is no reason to leave a shell open.
            if !enabled
                || !self
                    .devices
                    .may_use_terminals(&owner)
                    .await
                    .unwrap_or(false)
            {
                let Ok((terminal, _)) = self.shells.close(self.shells.id(&shell), 4009) else {
                    continue;
                };
                let told = self.record_closed(vec![(terminal.space_id, terminal.id)]);
                failed = failed.or(told.await.err());
            }
            shells.push(shell);
        }
        for Ended { terminal, code, .. } in resumed.ended {
            let (space, id) = (terminal.space_id, terminal.id);
            left.extend(terminal.worktree_id);
            let code = code.flatten();
            let told = self.publish_one(Event::TerminalExited { space, id, code });
            failed = failed.or(told.await.err());
        }
        drop(switch);
        for worktree in left {
            let _ = self.cleanup_delivered(&worktree, false).await;
        }
        // The shells have to be followed all the same.
        if let Some(error) = failed {
            eprintln!("terminals: {}", error.detail);
        }
        shells
    }

    /// Runs as long as the shell does.
    pub async fn follow(&self, shell: Shell<A>) {
        let Ended {
            terminal,
            code,
            goes_on,
        } = self.shells.follow(shell).await;
        if goes_on {
            return;
        }
        if let Some(code) = code {
            let event = Event::<Raw<A>>::TerminalExited {
                space: terminal.space_id,
                id: terminal.id,
                code,
            };
            if self.publish_one(event).await.is_err() {
                eprintln!("terminal: the end of a shell could not be told");
            }
        }
        if let Some(id) = terminal.worktree_id {
            let _ = self.cleanup_delivered(&id, false).await;
        }
    }

    async fn publish_one(&self, event: Event<Raw<A>>) -> Result<()> {
        let mut tx = self.db.begin().await?;
        tx.publish(&event).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    /// Tells that terminals were closed, each with its space.
    pub async fn record_closed(&self, closed: Vec<(String, String)>) -> Result<()> {
        for (space, id) in closed {
            self.publish_one(Event::TerminalClosed { space, id })
                .await?;
        }
        Ok(())
    }

    pub async fn terminals(
        &self,
        token: Option<&str>,
        space: Option<&str>,
        worktree: Option<&str>,
    ) -> Result<Vec<OpenTerminal>> {
        let _switch = self.authorized(token).await?;
        let mut items = self.shells.list().await;
        items.retain(|OpenTerminal { terminal: t, .. }| {
            space.is_none_or(|id| t.space_id == id)
                && worktree.is_none_or(|id| t.worktree_id.as_deref() == Some(id))
        });
        Ok(items)
    }

    pub async fn terminal(&self, token: Option<&str>, id: &str) -> Result<Terminal> {
        let _switch = self.authorized(token).await?;
        self.shells.detail(id, None)
    }

    pub async fn rename_terminal(
        &self,
        token: Option<&str>,
        id: &str,
        title: Result<Given<String>>,
    ) -> Result<Terminal> {
        let _switch = self.authorized(token).await?;
        let title = title?;
        self.shells.detail(id, Some(title.required("title", 128)?))
    }

    pub async fn resize_terminal(
        &self,
        token: Option<&str>,
        id: &str,
        size: Result<(Option<u64>, Option<u64>)>,
    ) -> Result<()> {
        let _switch = self.authorized(token).await?;
        let (cols, rows) = size?;
        self.shells
            .resize(id, dimension(cols, "cols")?, dimension(rows, "rows")?)
    }

    /// With `only_idle` a terminal stays open while a command runs in it.
    pub async fn close_terminal(
        &self,
        token: Option<&str>,
        id: &str,
        only_idle: bool,
    ) -> Result<()> {
        let _switch = self.authorized(token).await?;
        if only_idle && let Some(command) = self.shells.command(id).await {
            return Err(Error::new(
                Kind::ConfirmationRequired,
                format!("{command} is still running"),
            ));
        }
        let (terminal, was_running) = self.shells.close(id, 1000)?;
        if was_running {
            self.record_closed(vec![(terminal.space_id, id.to_owned())])
                .await?;
        }
        Ok(())
    }

    /// A socket on a terminal. The single-use ticket is its proof.
    pub async fn attach_terminal(
        &self,
        ticket: &str,
        id: &str,
    ) -> Result<<A::Shells as Shells>::View> {
        let switch = self.node.hold_switch().await;
        let device = security::use_ticket(&self.db, ticket, &terminal_target(id)).await?;
        may_use_terminals(A::Node::terminals_enabled(&switch), device.terminal)?;
        self.shells.view(id, device.id)
    }
}

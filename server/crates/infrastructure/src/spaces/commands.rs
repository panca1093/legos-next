//! What runs in a terminal, read from the process table.

use std::process::Stdio;
use std::time::Duration;

use crate::process;

const LONGEST: usize = 200;
/// Something runs, though the process table does not show what.
pub const UNKNOWN: &str = "a command";

pub struct Process {
    pid: i32,
    parent: i32,
    group: i32,
    tty: String,
    command: String,
}

/// All processes of this computer. `None` when they could not be read.
pub async fn processes() -> Option<Vec<Process>> {
    let mut command = process::without_tokens("ps");
    command
        .args(["-axo", "pid=,ppid=,pgid=,tty=,args="])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(2), command.output()).await;
    let output = output.ok()?.ok().filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    Some(text.lines().filter_map(parse).collect())
}

fn parse(line: &str) -> Option<Process> {
    let mut rest = line;
    let mut word = || {
        let (word, after) = rest.trim_start().split_once(' ')?;
        rest = after;
        Some(word)
    };
    let mut number = || word()?.parse().ok();
    let (pid, parent, group) = (number()?, number()?, number()?);
    let tty = word()?.to_owned();
    Some(Process {
        pid,
        parent,
        group,
        tty,
        command: rest.trim().chars().take(LONGEST).collect(),
    })
}

/// The shell of a terminal, and what has the terminal now.
pub struct Seat<'a> {
    pub shell: i32,
    pub program: &'a str,
    pub foreground: i32,
    pub line_mode: bool,
}

/// The command in the foreground, or else a job of the shell in the background. Helpers that a shell
/// starts for itself are not its direct children, share its group, or have a terminal of their own.
pub fn running(processes: &[Process], seat: &Seat) -> Option<String> {
    let name = |text: &str| {
        let word = text.split(' ').next().unwrap_or_default();
        let word = word.rsplit('/').next().unwrap_or_default();
        word.trim_start_matches('-').to_owned()
    };
    let first = |wanted: &dyn Fn(&Process) -> bool| {
        let found = processes.iter().find(|process| wanted(process));
        found.map(|process| process.command.clone())
    };
    if seat.foreground > 0 && seat.foreground != seat.shell {
        return first(&|p| p.pid == seat.foreground)
            .or_else(|| first(&|p| p.group == seat.foreground))
            .or(Some(UNKNOWN.into()));
    }
    // `exec` puts a command in the place of the shell.
    first(&|p| p.pid == seat.shell && name(&p.command) != name(seat.program))
        .or_else(|| {
            let shell = processes.iter().find(|p| p.pid == seat.shell)?;
            first(&|p| p.parent == shell.pid && p.group != shell.pid && p.tty == shell.tty)
        })
        .or_else(|| {
            // A loop or function of the shell itself. Other shells never switch the line mode off.
            let edits = ["zsh", "bash", "fish"].contains(&name(seat.program).as_str());
            (edits && seat.foreground > 0 && seat.line_mode).then(|| UNKNOWN.into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_works_with_a_command_in_front_or_a_job_behind_it() {
        let table = "
            10     1    10 ttys001 -zsh
            11     1    11 ttys002 -zsh
            12    11    11 ttys002 gitstatusd -G v1
            20    10    20 ttys001 npm run dev
            21    20    20 ttys001 node vite
            30    11    30 ttys002 sleep 300
            40     1    40 ttys003 -zsh
            41    40    41 ttys009 /bin/zsh -l
            50     1    50 ttys004 ssh staging
            60     1    60 ttys005 /bin/zsh -l";
        let processes: Vec<_> = table.lines().filter_map(parse).collect();
        assert_eq!(processes.len(), 10);
        for (name, shell, foreground, want) in [
            ("a command in front", 10, 20, Some("npm run dev")),
            ("a job behind it", 11, 11, Some("sleep 300")),
            (
                "a prompt whose helper has a terminal of its own",
                40,
                40,
                None,
            ),
            ("in front, but not in the table", 40, 99, Some("a command")),
            ("a terminal that is gone", 40, -1, None),
            (
                "a command in place of the shell",
                50,
                50,
                Some("ssh staging"),
            ),
            ("the shell by its path", 60, 60, None),
        ] {
            let seat = Seat {
                shell,
                program: "/bin/zsh",
                foreground,
                line_mode: false,
            };
            let found = running(&processes, &seat);
            assert_eq!(found.as_deref(), want, "{name}");
        }
        for (program, want) in [("/bin/bash", Some(UNKNOWN)), ("/bin/dash", None)] {
            let seat = Seat {
                shell: 40,
                program,
                foreground: 40,
                line_mode: true,
            };
            let table = [parse(&format!("40 1 40 ttys003 {program}")).unwrap()];
            assert_eq!(running(&table, &seat).as_deref(), want, "{program}");
        }
    }
}

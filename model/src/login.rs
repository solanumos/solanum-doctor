use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use solanum_common::paths;
use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::visit::Visit;
use crate::{crashes, points, time};

pub const WORD: &str = "login";
const GROUP: Group = Group::Desktop;
const NOW: &str = "session/sway.log";
const BEFORE: &str = "session/sway.log.1";
const DESKTOP: &str = "sway";
const SLACK: i64 = 60;
const TAIL: u64 = 64 << 10;
const SHOWN: usize = 3;
const WRONG: [&str; 12] = [
    "error",
    "critical",
    "fatal",
    "fail",
    "abort",
    "assert",
    "segmentation",
    "terminate called",
    "cannot",
    "couldn't",
    "can't",
    "unable",
];

struct Login {
    log: PathBuf,
    from: i64,
    until: i64,
}

fn tail(path: &Path) -> io::Result<String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let info = file.metadata()?;
    if !info.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    file.seek(SeekFrom::Start(info.len().saturating_sub(TAIL)))?;
    let mut data = Vec::new();
    file.take(TAIL).read_to_end(&mut data)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn errors(log: &Path) -> Vec<String> {
    let text = tail(log).unwrap_or_default();
    let wrong = |line: &&str| {
        let line = line.to_lowercase();
        WRONG.iter().any(|word| line.contains(word))
    };
    let lines: Vec<&str> = text.lines().filter(wrong).collect();
    let last = lines.len().saturating_sub(SHOWN);
    lines[last..].iter().map(|line| line.to_string()).collect()
}

fn began(log: &Path) -> Option<i64> {
    let info = fs::symlink_metadata(log).ok()?;
    let born = info.created().or_else(|_| info.modified()).ok()?;
    Some(time::seconds(born))
}

fn last(up: bool) -> Option<Login> {
    let now = paths::state().join(NOW);
    let (log, until) = match up {
        true => (paths::state().join(BEFORE), began(&now)?),
        false => (now, time::now()),
    };
    Some(Login {
        from: began(&log)?,
        until,
        log,
    })
}

impl Login {
    fn crash(&self) -> Option<i64> {
        let since = format!("--since=@{}", self.from - SLACK);
        let until = format!("--until=@{}", self.until + SLACK);
        let found = crashes::within(&[&since, &until]).unwrap_or_default();
        let desktop = found.iter().filter(|crash| crash.program == DESKTOP);
        desktop.map(|crash| crash.at).max()
    }
}

fn way_back() -> String {
    let logs = t(
        "solanum-telemetry report packs the logs to send, and Ctrl+Alt+F1 brings back the login screen",
        &[],
    );
    let back = match points::before_update() {
        Some(point) => t(
            "solanum-restore back %d restores the system from before the last update",
            &[&point],
        ),
        None => t("solanum-restore lists the points you can go back to", &[]),
    };
    format!("{back}; {logs}")
}

fn found(up: bool) -> Finding {
    let Some(login) = last(up) else {
        let words = match up {
            true => "There's no log of a login before this one",
            false => "No login has left a log yet",
        };
        return GROUP.skip(WORD, &t(words, &[]));
    };
    let errors = errors(&login.log);
    if let Some(at) = login.crash() {
        let words = t(
            "The last login ended when Sway crashed, on %s",
            &[&time::when(at)],
        );
        let found = match up {
            true => GROUP.warn(WORD, &words),
            false => GROUP.fail(WORD, &words),
        };
        return found.notes(&errors).fix(&way_back());
    }
    if up {
        return GROUP.pass(
            WORD,
            &t("The login before this one ended without a crash", &[]),
        );
    }
    if errors.is_empty() {
        let words = "Nothing tells why the last login ended: no crash, and no error in its log";
        return GROUP.skip(WORD, &t(words, &[]));
    }
    GROUP
        .warn(WORD, &t("The last login's own log names an error", &[]))
        .notes(&errors)
        .fix(&way_back())
}

pub fn look(visit: &Visit) -> Vec<Finding> {
    match visit.session() {
        Ok(session) if session.here && !visit.root => vec![found(session.up)],
        _ => Vec::new(),
    }
}

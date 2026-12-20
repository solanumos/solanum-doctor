use serde_json::Value;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Finding, Group, tidy};
use crate::outside::{said, there};
use crate::visit::Visit;

pub const WORD: &str = "crashes";
const GROUP: Group = Group::Desktop;
const KEEPER: &str = "coredumpctl";
const REPORTER: &str = "solanum-telemetry";
const COREDUMP: &str = "MESSAGE_ID=fc2e22bc6ee647b6b90729ab34a250b1";
const FIELDS: &str = "--output-fields=COREDUMP_COMM,COREDUMP_EXE,_SYSTEMD_UNIT";
const FROM: &str = "systemd-coredump@";
const GONE: &str = " (deleted)";
const SHUT: &str = "insufficient permissions";
const LIMIT: u64 = 30;
const MOST: usize = 16 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub program: String,
    pub at: i64,
}

fn read(line: &str) -> Option<Crash> {
    let entry: Value = serde_json::from_str(line).ok()?;
    let field = |key: &str| entry[key].as_str().unwrap_or_default();
    if !field("_SYSTEMD_UNIT").starts_with(FROM) {
        return None;
    }
    let path = field("COREDUMP_EXE");
    let path = path.strip_suffix(GONE).unwrap_or(path);
    let name = path.rsplit('/').next().filter(|name| !name.is_empty());
    let program = tidy(name.unwrap_or(field("COREDUMP_COMM")));
    let micros: i64 = field("__REALTIME_TIMESTAMP").parse().ok()?;
    (!program.is_empty()).then_some(Crash {
        program,
        at: micros / 1_000_000,
    })
}

pub fn within(span: &[&str]) -> Result<Vec<Crash>, String> {
    let mut args = vec!["--no-pager", "--quiet", "--output=json", FIELDS];
    args.extend_from_slice(span);
    args.push(COREDUMP);
    let text = said(Limit::secs(LIMIT).most(MOST), "journalctl", &args)?;
    Ok(text.lines().filter_map(read).collect())
}

fn counted(crashes: &[Crash]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for crash in crashes {
        let name = crash.program.as_str();
        match counts.iter_mut().find(|(each, _)| *each == name) {
            Some((_, count)) => *count += 1,
            None => counts.push((name, 1)),
        }
    }
    let named = |(name, count): &(&str, usize)| match count {
        1 => name.to_string(),
        _ => format!("{name} ({count})"),
    };
    counts.iter().map(named).collect::<Vec<_>>().join(", ")
}

pub fn look(visit: &Visit) -> Vec<Finding> {
    if !there(KEEPER) {
        let words = t("Crashes aren't kept: systemd-coredump isn't installed", &[]);
        let fix = t("sudo apt install systemd-coredump keeps them", &[]);
        return vec![GROUP.skip(WORD, &words).fix(&fix)];
    }
    let crashes = match within(&["--boot"]) {
        Ok(crashes) => crashes,
        Err(why) if why.contains(SHUT) => {
            let words = "Your account can't read the journal, so no crash is known here";
            return vec![GROUP.skip(WORD, &t(words, &[]))];
        }
        Err(why) => return vec![GROUP.unsure(WORD, &t("for crashes", &[]), &why)],
    };
    if crashes.is_empty() {
        let words = match visit.root {
            true => "No program has crashed since the start",
            false => "No program of yours has crashed since the start",
        };
        return vec![GROUP.pass(WORD, &t(words, &[]))];
    }
    let names = counted(&crashes);
    let words = t("Programs that crashed since the start: %s", &[&names]);
    let fix = match there(REPORTER) {
        true => {
            "solanum-telemetry crashes lists what's kept of them, and solanum-telemetry report packs it to send"
        }
        false => "coredumpctl info NAME says what happened",
    };
    vec![GROUP.warn(WORD, &words).fix(&t(fix, &[]))]
}

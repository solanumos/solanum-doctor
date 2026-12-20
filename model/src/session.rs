use solanum_common::words::t;

use crate::finding::{Does, Finding, Group};
use crate::systemd::{self, Unit, plain};
use crate::visit::Visit;

pub const WORD: &str = "session";
const GROUP: Group = Group::Desktop;
const TARGET: &str = "solanum-session.target";
const KINDS: [&str; 4] = [".service", ".timer", ".socket", ".path"];
const KEYS: [&str; 10] = [
    "Description",
    "LoadState",
    "ActiveState",
    "SubState",
    "Result",
    "ConditionResult",
    "ConditionTimestampMonotonic",
    "InactiveExitTimestampMonotonic",
    "ExecMainCode",
    "ExecMainStatus",
];
const EXITED: &str = "1";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub here: bool,
    pub up: bool,
    pub parts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Missing,
    Unreadable,
    Failed,
    Ending,
    Stopped,
    Waiting,
}

impl Session {
    pub fn read() -> Result<Session, String> {
        let keys = ["LoadState", "ActiveState", "Wants"];
        let found = systemd::show(true, &keys, &[TARGET.to_string()])?;
        let target = found.into_iter().next().unwrap_or_default();
        let wanted = target.get("Wants").split_whitespace();
        let mut parts: Vec<String> = wanted
            .filter(|name| KINDS.iter().any(|kind| name.ends_with(kind)))
            .map(String::from)
            .collect();
        parts.sort();
        Ok(Session {
            here: target.is("LoadState", "loaded"),
            up: target.is("ActiveState", "active"),
            parts,
        })
    }
}

fn never(unit: &Unit, key: &str) -> bool {
    matches!(unit.get(key), "" | "0")
}

fn fault(unit: &Unit) -> Option<Fault> {
    match unit.get("LoadState") {
        "loaded" => {}
        "masked" => return None,
        "not-found" => return Some(Fault::Missing),
        _ => return Some(Fault::Unreadable),
    }
    match unit.get("ActiveState") {
        "failed" => return Some(Fault::Failed),
        "activating" if unit.get("SubState").starts_with("auto-restart") => {
            return Some(Fault::Ending);
        }
        "inactive" => {}
        _ => return None,
    }
    let unmet = unit.is("ConditionResult", "no") && !never(unit, "ConditionTimestampMonotonic");
    let passed_over = unmet || unit.is("Result", "exec-condition");
    let ended = unit.is("ExecMainCode", EXITED) && unit.is("ExecMainStatus", "0");
    match () {
        () if passed_over => None,
        () if never(unit, "InactiveExitTimestampMonotonic") => Some(Fault::Waiting),
        () if ended => None,
        () => Some(Fault::Stopped),
    }
}

fn finding(unit: &Unit, fault: Fault) -> Finding {
    let name = unit.name();
    let shown = plain(name);
    let id = format!("{WORD}.{name}");
    let why = t(
        "journalctl --user -b -u %s says why; starting it again often helps",
        &[&shown],
    );
    let again = t("Start %s again", &[&shown]);
    let start = Does::RestartOwn(name.to_string());
    let found = match fault {
        Fault::Missing => GROUP
            .fail(
                &id,
                &t("%s starts with the desktop, but it isn't installed", &[&shown]),
            )
            .fix(&t(
                "Reinstall the package it came in: sudo apt install --reinstall puts its files back",
                &[],
            )),
        Fault::Unreadable => GROUP
            .fail(&id, &t("systemd can't read %s", &[&shown]))
            .fix(&t("systemctl --user status %s says why", &[&shown])),
        Fault::Failed => GROUP
            .fail(&id, &t("%s has failed", &[&shown]))
            .fix(&why)
            .offers(&again, start),
        Fault::Ending => GROUP
            .fail(&id, &t("%s keeps ending, and systemd keeps starting it", &[&shown]))
            .fix(&t("journalctl --user -b -u %s says why it ends", &[&shown])),
        Fault::Stopped => GROUP
            .fail(&id, &t("%s isn't running", &[&shown]))
            .fix(&t(
                "Start it again; systemctl --user mask %s keeps it off without this line",
                &[&shown],
            ))
            .offers(&again, start),
        Fault::Waiting => GROUP
            .warn(&id, &t("%s hasn't started yet", &[&shown]))
            .fix(&t("It starts at the next login, or now", &[]))
            .offers(&t("Start %s", &[&shown]), start),
    };
    match unit.get("Description") {
        about if about == name => found,
        about => found.note(about),
    }
}

pub fn look(visit: &Visit) -> Vec<Finding> {
    if visit.root {
        let words = "Your desktop isn't checked as root: run solanum-doctor without sudo";
        return vec![GROUP.skip(WORD, &t(words, &[]))];
    }
    let found = visit.session().and_then(|session| match session.up {
        true => systemd::show(true, &KEYS, &session.parts).map(Ok),
        false => Ok(Err(session.here)),
    });
    let units = match found {
        Err(why) => return vec![GROUP.unsure(WORD, &t("the desktop's parts", &[]), &why)],
        Ok(Err(here)) => {
            let words = match here {
                true => "The desktop isn't running, so its parts weren't checked",
                false => "Solanum's desktop isn't installed",
            };
            return vec![GROUP.skip(WORD, &t(words, &[]))];
        }
        Ok(Ok(units)) => units,
    };
    let faults: Vec<Finding> = units
        .iter()
        .filter_map(|unit| Some(finding(unit, fault(unit)?)))
        .collect();
    if !faults.is_empty() {
        return faults;
    }
    let words = t("All %d parts of the desktop are running", &[&units.len()]);
    vec![GROUP.pass(WORD, &words)]
}

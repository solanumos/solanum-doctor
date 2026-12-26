use solanum_common::words::t;

use crate::finding::{Does, Finding, Group};
use crate::systemd::{self, Unit};
use crate::visit::Visit;

pub const WORD: &str = "service";
pub const OWN: &str = "own";
const GROUP: Group = Group::Desktop;
const KEYS: [&str; 4] = ["Description", "ActiveState", "Transient", "CanStart"];
const KINDS: [&str; 7] = [
    ".service",
    ".socket",
    ".timer",
    ".path",
    ".mount",
    ".automount",
    ".swap",
];
const LEFT_ALONE: [&str; 9] = [
    "systemd-suspend.service",
    "systemd-hibernate.service",
    "systemd-hybrid-sleep.service",
    "systemd-suspend-then-hibernate.service",
    "systemd-poweroff.service",
    "systemd-reboot.service",
    "systemd-halt.service",
    "systemd-kexec.service",
    "systemd-soft-reboot.service",
];

pub fn read(mine: bool, names: &[String]) -> Result<Vec<Unit>, String> {
    systemd::show(mine, &KEYS, names)
}

pub fn left_alone(unit: &Unit) -> Option<String> {
    let name = unit.name();
    if LEFT_ALONE.contains(&name) {
        return Some(t(
            "Restarting %s would put the computer to sleep or switch it off at once, so it's left alone",
            &[&name],
        ));
    }
    if unit.is("Transient", "yes") {
        return Some(t(
            "%s was one command, started by hand, so it isn't run again",
            &[&name],
        ));
    }
    let starts = KINDS.iter().any(|kind| name.ends_with(kind)) && !unit.is("CanStart", "no");
    (!starts).then(|| t("%s can't be started on its own", &[&name]))
}

fn finding(unit: &Unit, mine: bool) -> Finding {
    let name = unit.name();
    let (word, ask) = match mine {
        true => (OWN, "systemctl --user"),
        false => (WORD, "systemctl"),
    };
    let id = format!("{word}.{name}");
    let about = unit.get("Description");
    let (shown, note) = match about.is_empty() || about == name {
        true => (name, ""),
        false => (about, name),
    };
    let found = GROUP.fail(&id, &t("%s has failed", &[&shown])).note(note);
    if let Some(why) = left_alone(unit) {
        return found
            .note(&why)
            .fix(&t("%s status %s says why it failed", &[&ask, &name]));
    }
    let does = match mine {
        true => Does::RestartOwn(name.to_string()),
        false => Does::Restart(name.to_string()),
    };
    let fix = "Restarting it often helps; %s status %s says why it failed";
    found
        .fix(&t(fix, &[&ask, &name]))
        .offers(&t("Restart %s", &[&name]), does)
}

pub fn look(_: &Visit) -> Vec<Finding> {
    let found = systemd::failed(false).and_then(|names| read(false, &names));
    match found {
        Err(why) => vec![GROUP.unsure(WORD, &t("the services", &[]), &why)],
        Ok(units) if units.is_empty() => {
            vec![GROUP.pass(WORD, &t("No service of the system has failed", &[]))]
        }
        Ok(units) => units.iter().map(|unit| finding(unit, false)).collect(),
    }
}

pub fn look_own(visit: &Visit) -> Vec<Finding> {
    if visit.root {
        return Vec::new();
    }
    let parts = visit.session().unwrap_or_default();
    let parts = if parts.up { parts.parts } else { Vec::new() };
    let found = systemd::failed(true).and_then(|mut names| {
        names.retain(|name| !parts.contains(name));
        read(true, &names)
    });
    match found {
        Err(why) => vec![GROUP.unsure(OWN, &t("your own services", &[]), &why)],
        Ok(units) if units.is_empty() => {
            vec![GROUP.pass(OWN, &t("No service of yours has failed", &[]))]
        }
        Ok(units) => units.iter().map(|unit| finding(unit, true)).collect(),
    }
}

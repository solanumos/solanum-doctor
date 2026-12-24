use std::fs;
use std::path::Path;

use serde_json::Value;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Does, Finding, Group};
use crate::outside::{said, there};
use crate::visit::Visit;
use crate::{mounts, systemd, time};

pub const WORD: &str = "points";
pub const TIMERS: [&str; 2] = ["snapper-timeline.timer", "snapper-cleanup.timer"];
pub const CONFIG: &str = "/etc/snapper/configs/root";
const GROUP: Group = Group::Storage;
const TOOL: &str = "solanum-restore";
const DEFAULTS: &str = "/etc/default/snapper";
const OFF: &str = "DISABLE_APT_SNAPSHOT=";
const WENT_BACK: &str = "/run/solanum/restore-point";
const UPTIME: &str = "/proc/uptime";
const LIMIT: u64 = 30;
const MOST: usize = 16 << 20;
const OLD: i64 = 2;
const SETTLING: i64 = 2 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Point {
    number: u64,
    at: i64,
    update: bool,
}

pub fn went_back() -> bool {
    Path::new(WENT_BACK).exists()
        || mounts::at("/").is_some_and(|mount| mount.root.starts_with("/@-"))
}

pub fn set_up() -> bool {
    Path::new(CONFIG).exists()
}

pub fn off() -> bool {
    let text = fs::read_to_string(DEFAULTS).unwrap_or_default();
    let said = text.lines().filter_map(|line| line.strip_prefix(OFF));
    said.last()
        .is_some_and(|said| said.trim_matches(['"', '\'']) == "yes")
}

pub fn resting() -> Result<Vec<String>, String> {
    let units = systemd::show(false, &["ActiveState"], &TIMERS.map(String::from))?;
    let resting = units
        .iter()
        .filter(|unit| !unit.is("ActiveState", "active"));
    Ok(resting.map(|unit| unit.name().to_string()).collect())
}

fn point(value: &Value) -> Option<Point> {
    Some(Point {
        number: value["number"].as_u64()?,
        at: time::parse(value["date"].as_str()?)?,
        update: value["kind"] == "update",
    })
}

fn listed() -> Result<Vec<Point>, String> {
    let text = said(Limit::secs(LIMIT).most(MOST), TOOL, &["list", "--json"])?;
    let found: Value = serde_json::from_str(&text).unwrap_or_default();
    let points = found["points"].as_array().into_iter().flatten();
    Ok(points.filter_map(point).collect())
}

pub fn before_update() -> Option<u64> {
    let points = listed().unwrap_or_default();
    let updates = points.iter().filter(|point| point.update);
    updates
        .max_by_key(|point| point.at)
        .map(|point| point.number)
}

fn just_started() -> bool {
    let text = fs::read_to_string(UPTIME).unwrap_or_default();
    let seconds = text.split(['.', ' ']).next().unwrap_or_default();
    seconds.parse().is_ok_and(|seconds: i64| seconds < SETTLING)
}

fn taken() -> Finding {
    let points = match listed() {
        Ok(points) => points,
        Err(why) => {
            let words = t("The restore point timers are running", &[]);
            return GROUP.pass(WORD, &words).note(&why);
        }
    };
    let Some(newest) = points.iter().map(|point| point.at).max() else {
        return GROUP
            .warn(WORD, &t("There's no restore point yet", &[]))
            .fix(&t("solanum-restore take takes one", &[]));
    };
    let days = (time::now() - newest) / time::DAY;
    if days > OLD && !just_started() {
        return GROUP
            .warn(
                WORD,
                &t("The newest restore point is %d days old", &[&days]),
            )
            .fix(&t(
                "sudo journalctl -u snapper-timeline says why they stopped",
                &[],
            ));
    }
    let when = time::when(newest);
    GROUP.pass(
        WORD,
        &t("Restore points are taken, the newest on %s", &[&when]),
    )
}

fn found() -> Finding {
    if went_back() {
        let words = "You went back to an earlier restore point, and haven't restarted since";
        let fix = "Restart first: nothing is mended until then";
        return GROUP.warn(WORD, &t(words, &[])).fix(&t(fix, &[]));
    }
    let kind = mounts::at("/").map_or_else(String::new, |mount| mount.kind);
    if kind != "btrfs" {
        return GROUP.skip(WORD, &t("Restore points need btrfs, and / is %s", &[&kind]));
    }
    if !there(TOOL) {
        return GROUP
            .warn(
                WORD,
                &t(
                    "No restore point is taken: solanum-restore isn't installed",
                    &[],
                ),
            )
            .fix(&t("sudo apt install solanum-restore sets them up", &[]));
    }
    if !set_up() {
        return GROUP
            .fail(WORD, &t("Restore points aren't set up", &[]))
            .fix(&t(
                "solanum-restore setup sets them up, or says why it can't",
                &[],
            ));
    }
    if off() {
        return GROUP
            .skip(WORD, &t("Restore points are turned off", &[]))
            .fix(&t("solanum-restore on turns them back on", &[]));
    }
    match resting() {
        Err(why) => GROUP.unsure(WORD, &t("the restore point timers", &[]), &why),
        Ok(resting) if resting.is_empty() => taken(),
        Ok(resting) => GROUP
            .fail(WORD, &t("The restore point timers aren't running", &[]))
            .fix(&t(
                "Turn them back on: sudo systemctl enable --now %s",
                &[&resting.join(" ")],
            ))
            .offers(
                &t("Turn the restore point timers back on", &[]),
                Does::Timers,
            ),
    }
}

pub fn look(_: &Visit) -> Vec<Finding> {
    vec![found()]
}

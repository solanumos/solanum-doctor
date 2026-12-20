use std::path::Path;

use doctor_model::disks::{self, Disk, FULL};
use doctor_model::outside::said;
use doctor_model::points;
use solanum_common::apt::Run;
use solanum_common::events::{self, Kind};
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::work::{self, Done, say, told};

const LIMIT: u64 = 20 * 60;
const SYNCING: u64 = 5 * 60;
const BUS: &str = "/run/dbus/system_bus_socket";
const DAYS: u64 = 14;

fn step(doing: &str, done: &str, work: impl FnOnce() -> Result<(), String>) {
    if events::stopped() {
        return;
    }
    say(Kind::Busy, doing);
    match work() {
        Ok(()) => say(Kind::Ok, done),
        Err(why) => say(Kind::Warn, &format!("{doing}: {why}")),
    }
}

fn trim_points() -> Result<(), String> {
    for kind in ["number", "timeline"] {
        let mut args = vec!["--config=root", "cleanup", kind];
        if !Path::new(BUS).exists() {
            args.insert(0, "--no-dbus");
        }
        said(Limit::secs(LIMIT), "snapper", &args)?;
    }
    let _ = said(Limit::secs(SYNCING), "btrfs", &["subvolume", "sync", "/"]);
    Ok(())
}

fn trim_logs() -> Result<(), String> {
    let age = format!("--vacuum-time={DAYS}d");
    said(Limit::secs(LIMIT), "journalctl", &["--quiet", &age]).map(drop)
}

fn measured(before: &[Disk]) -> Vec<Disk> {
    let after = disks::read();
    for disk in &after {
        let was = before.iter().find(|old| old.place == disk.place);
        let was = was.map_or(disk.percent, |old| old.percent);
        let words = t(
            "%s was %d%% full, and now it's %d%%",
            &[&disk.place, &was, &disk.percent],
        );
        say(Kind::Ok, &words);
    }
    after
        .into_iter()
        .filter(|disk| disk.percent >= FULL)
        .collect()
}

pub fn free(_: &Call) -> Done {
    let before = disks::read();
    if before.iter().all(|disk| disk.percent < FULL) {
        return Err(t("No disk is %d%% full, so nothing was cleared", &[&FULL]).into());
    }
    let _held = work::hold()?;
    let cleared = Run::new().clean();
    if let Err(ending) = cleared.run(|event| events::send(&event), events::stopped) {
        if ending.stopped {
            return Err(Box::new(ending));
        }
    }
    if points::set_up() {
        let done = t("Restore points past their limits are gone", &[]);
        step(&t("Trimming old restore points", &[]), &done, trim_points);
    }
    let done = t("Logs older than %d days are gone", &[&DAYS]);
    step(&t("Trimming old logs", &[]), &done, trim_logs);
    let full = measured(&before);
    if full.is_empty() {
        return Ok(());
    }
    let words = "Still too full: the rest is your own files, or restore points you can delete with solanum-restore. du -sh ~/* shows your biggest folders";
    say(Kind::Fail, &t(words, &[]));
    Err(told())
}

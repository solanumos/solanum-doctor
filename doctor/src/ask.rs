use std::sync::Arc;
use std::time::Duration;

use doctor_model::finding::Group;
use doctor_model::read::Read;
use doctor_model::visit::Visit;
use solanum_common::events::{Ending, Event, Kind};
use solanum_common::log;
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED, Root};
use solanum_common::words::t;

const FRESH: Duration = Duration::from_secs(5 * 60);
pub const RECENT: Duration = Duration::from_secs(60 * 60);

pub fn root(parts: &[&str]) -> Root {
    privilege::root("doctor").verb("read", parts)
}

pub fn not_allowed(code: Option<i32>) -> bool {
    matches!(code, Some(DISMISSED | NOT_ALLOWED))
}

pub fn why(ending: &Ending) -> String {
    match ending.errors.trim() {
        _ if not_allowed(ending.code) => t("No administrator allowed it", &[]),
        "" => ending.to_string(),
        errors => errors.to_string(),
    }
}

pub fn answer(event: &Event) -> Option<Read> {
    match event.kind {
        Kind::Text => serde_json::from_str(&event.text).ok(),
        _ => None,
    }
}

pub fn keep(read: &Read) {
    if let Err(error) = read.keep() {
        log::warn(format_args!("what root read can't be kept: {error}"));
    }
}

fn read(parts: &[&str], told: &mut dyn FnMut(&Event)) -> Result<Read, String> {
    let mut started = root(parts)
        .run()
        .map_err(|error| t("doctor-helper can't start: %s", &[&error]))?;
    let mut found = None;
    for event in started.by_ref() {
        match answer(&event) {
            Some(read) => found = Some(read),
            None => told(&event),
        }
    }
    let ending = started.end();
    found.ok_or_else(|| why(&ending))
}

pub fn visit(only: Option<Group>, told: &mut dyn FnMut(&Event)) -> Arc<Visit> {
    let parts = Read::parts(only);
    let kept = Read::kept(FRESH);
    if parts.iter().all(|part| kept.has(part)) {
        return Arc::new(Visit::new(kept));
    }
    Arc::new(Visit::new(match read(&parts, told) {
        Ok(read) => {
            keep(&read);
            read
        }
        Err(why) => {
            let left = "%s, so the drives, the disk's key and the kernel's log weren't read";
            told(&Event::new(Kind::Skip, &t(left, &[&why])));
            Read::kept(RECENT)
        }
    }))
}

pub fn unasked(only: Option<Group>) -> Arc<Visit> {
    let visit = Visit::new(Read::kept(RECENT));
    match visit.root {
        true => self::visit(only, &mut |_| {}),
        false => Arc::new(visit),
    }
}

use std::process::ExitCode;

use doctor_model::checks;
use doctor_model::finding::{Counts, Finding, Group};
use solanum_common::events::{self, Answer, Event, Kind};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::act::{self, Teller};
use crate::{ask, show};

fn kind(status: Status) -> Kind {
    match status {
        Status::Pass => Kind::Ok,
        Status::Warn => Kind::Warn,
        Status::Fail => Kind::Fail,
        _ => Kind::Skip,
    }
}

fn report(finding: &Finding) {
    let mut items = vec![finding.id.as_str(), finding.fix.as_str()];
    items.extend(finding.offer.iter().map(|offer| offer.words.as_str()));
    events::send(&Event::new(kind(finding.status), &finding.text).with(&items));
    for note in &finding.notes {
        events::send(&Event::new(Kind::Note, note));
    }
    if !finding.fix.is_empty() {
        let fix = t("Fix: %s", &[&finding.fix]);
        events::send(&Event::new(Kind::Note, &fix));
    }
}

fn chosen(finding: &Finding, left: usize) -> Option<usize> {
    let offer = finding.offer.as_ref()?;
    let all = match left {
        0..=2 => t("Do this and the other fix", &[]),
        _ => t("Do this and the other %d fixes", &[&(left - 1)]),
    };
    let leave = t("Leave it as it is", &[]);
    let mut items = vec![offer.words.as_str()];
    if left > 1 {
        items.push(&all);
    }
    items.push(&leave);
    match events::ask(&Event::new(Kind::Choose, &finding.text).with(&items)) {
        Answer::Given(answer) if answer == offer.words => Some(1),
        Answer::Given(answer) if answer == all => Some(left),
        Answer::Given(_) => Some(0),
        Answer::Stopped => None,
    }
}

fn offered(found: &[Finding], teller: &Teller) -> Vec<String> {
    let offers: Vec<&Finding> = found.iter().filter(|one| one.offer.is_some()).collect();
    let (mut at, mut mended) = (0, Vec::new());
    while at < offers.len() {
        let Some(count) = chosen(offers[at], offers.len() - at) else {
            break;
        };
        let these = &offers[at..at + count];
        act::mend(these, teller);
        mended.extend(these.iter().map(|finding| finding.id.clone()));
        at += count.max(1);
    }
    mended
}

fn result(counts: &Counts) {
    let status = match (counts.fail, counts.warn) {
        (0, 0) => "PASS",
        (0, _) => "WARN",
        _ => "FAIL",
    };
    events::send(&Event::new(Kind::Result, &counts.words()).with(&[status]));
}

pub fn run(only: Option<Group>) -> ExitCode {
    let teller = Teller { events: true };
    let visit = ask::visit(only, &mut |event| teller.tell(event));
    let looking = t("Looking at the computer", &[]);
    let mut found = checks::look(&visit, only, &mut |done, total| {
        let (done, total) = (done as u64, total as u64);
        events::send(&Event::progress(&looking, done, total));
    });
    for group in Group::ALL {
        let mut here = found.iter().filter(|one| one.group == group).peekable();
        if here.peek().is_some() {
            events::send(&Event::new(Kind::Rule, &group.label()));
        }
        here.for_each(report);
    }
    let mended = offered(&found, &teller);
    if !mended.is_empty() {
        let ids: Vec<&str> = mended.iter().map(String::as_str).collect();
        found = checks::refreshed(&visit, found, &ids);
    }
    let counts = Counts::of(&found);
    result(&counts);
    show::exit(&counts)
}

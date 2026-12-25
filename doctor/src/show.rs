use std::process::ExitCode;

use doctor_model::brought;
use doctor_model::checks;
use doctor_model::finding::{Counts, Finding, Group, word};
use serde_json::{Value, json};
use solanum_common::events::{self, Event, Kind};
use solanum_common::print::{self, Told};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::ask;

fn quoted(id: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"@%+=:,./_-".contains(&byte);
    match id.bytes().all(plain) {
        true => id.to_string(),
        false => format!("'{}'", id.replace('\'', r"'\''")),
    }
}

fn headline(status: Status, text: &str) {
    let (square, word) = (status.square(), status.word());
    let across = print::under();
    let blank =
        " ".repeat(across.saturating_sub(square.chars().count() + 1 + word.chars().count()));
    let mark = match status {
        Status::Fail => format!("{square} \x1b[7m{word}\x1b[0m{blank}"),
        _ => format!("{square} {word}{blank}"),
    };
    let text = print::folded(&events::clean(text), across);
    for (at, line) in text.lines().enumerate() {
        match at {
            0 => println!("{mark}{}", print::bold(line)),
            _ => println!("{}{}", " ".repeat(across), print::bold(line.trim_start())),
        }
    }
}

fn shown(finding: &Finding) {
    let under = print::under();
    if print::lit() && finding.wrong() {
        println!();
        headline(finding.status, &finding.text);
    } else {
        print::listed(finding.status, &finding.text);
    }
    for note in &finding.notes {
        print::aside(under, note);
    }
    if !finding.fix.is_empty() {
        print::aside(under, &t("Fix: %s", &[&finding.fix]));
    }
    if let Some(offer) = &finding.offer {
        let command = format!("solanum-doctor fix {}", quoted(&finding.id));
        println!("{}{}: {command}", " ".repeat(under), offer.words);
    }
}

pub fn exit(counts: &Counts) -> ExitCode {
    match counts.fail {
        0 => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn grouped(found: &[Finding]) {
    for group in Group::ALL {
        let mut here = found.iter().filter(|one| one.group == group).peekable();
        if here.peek().is_none() {
            continue;
        }
        print::heading(&group.label());
        here.for_each(shown);
        println!();
    }
}

fn ranked(found: &[Finding]) {
    for status in [Status::NotRun, Status::Pass, Status::Warn, Status::Fail] {
        let here = found.iter().filter(|one| one.status == status);
        let here: Vec<&Finding> = here.collect();
        if here.is_empty() {
            continue;
        }
        print::heading(&Counts::of(here.iter().copied()).words());
        here.into_iter().for_each(shown);
        println!();
    }
}

pub fn plain(only: Option<Group>) -> ExitCode {
    let visit = ask::visit(only, &mut |event: &Event| {
        if matches!(event.kind, Kind::Warn | Kind::Fail | Kind::Skip) {
            eprintln!("{}", event.text);
        }
    });
    let mut told = Told::new();
    let looking = t("Looking at the computer", &[]);
    let found = checks::look(&visit, only, &mut |done, total| {
        told.heard(&Event::progress(&looking, done as u64, total as u64));
    });
    told.still();
    match print::lit() {
        true => ranked(&found),
        false => grouped(&found),
    }
    let counts = Counts::of(&found);
    print::strong(&counts.words());
    exit(&counts)
}

fn object(finding: &Finding) -> Value {
    let offer = finding.offer.as_ref().map(|offer| &offer.words);
    json!({
        "id": finding.id,
        "group": finding.group.word(),
        "section": finding.group.label(),
        "status": word(finding.status),
        "text": finding.text,
        "notes": finding.notes,
        "fix": finding.fix,
        "offer": offer,
    })
}

fn rank(status: Status) -> u8 {
    match status {
        Status::Fail => 0,
        Status::Warn => 1,
        _ => 2,
    }
}

fn page(found: &[Finding], counts: &Counts) -> Vec<Value> {
    let (skipped, mut seen): (Vec<&Finding>, Vec<&Finding>) = found
        .iter()
        .partition(|finding| finding.status == Status::NotRun);
    seen.sort_by_key(|finding| rank(finding.status));
    let mut rows = vec![json!({"id": "verdict", "text": counts.words()})];
    rows.extend(seen.into_iter().map(object));
    if !skipped.is_empty() {
        let texts: Vec<&str> = skipped.iter().map(|one| one.text.as_str()).collect();
        rows.push(json!({
            "id": "skipped",
            "text": t("%d not checked", &[&counts.skip]),
            "notes": texts.join("\n"),
        }));
    }
    rows
}

pub fn json(only: Option<Group>) -> ExitCode {
    let found = checks::look(&ask::unasked(only), only, &mut |_, _| {});
    let counts = Counts::of(&found);
    let findings: Vec<Value> = found.iter().map(object).collect();
    println!(
        "{}",
        json!({
            "findings": findings,
            "page": page(&found, &counts),
            "pass": counts.pass,
            "warn": counts.warn,
            "fail": counts.fail,
            "skip": counts.skip,
        })
    );
    exit(&counts)
}

pub fn list() -> ExitCode {
    for group in Group::ALL {
        let here = checks::ALL.iter().filter(|one| one.group == group);
        let rows: Vec<Vec<String>> = here
            .map(|check| vec![check.word.to_string(), t(check.about, &[])])
            .collect();
        if rows.is_empty() {
            continue;
        }
        let (label, word) = (group.label(), group.word());
        print::heading(&match label.to_lowercase() == word {
            true => label,
            false => format!("{label} ({word})"),
        });
        print::columns(print::indent(), &rows);
        println!();
    }
    let brought: Vec<String> = brought::all().into_iter().map(|one| one.name).collect();
    if !brought.is_empty() {
        let names = brought.join(", ");
        print::line(0, &t("Brought by other packages: %s", &[&names]));
    }
    ExitCode::SUCCESS
}

pub fn list_json() -> ExitCode {
    let checks: Vec<Value> = checks::ALL
        .iter()
        .map(|check| {
            json!({"check": check.word, "group": check.group.word(), "about": t(check.about, &[])})
        })
        .collect();
    let brought: Vec<String> = brought::all().into_iter().map(|one| one.name).collect();
    println!("{}", json!({"checks": checks, "brought": brought}));
    ExitCode::SUCCESS
}

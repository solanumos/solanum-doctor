use std::env;
use std::io::{self, IsTerminal};
use std::process::ExitCode;

use doctor_model::brought;
use doctor_model::checks;
use doctor_model::finding::{Counts, Finding, Group, word};
use serde_json::{Value, json};
use solanum_common::events::{Event, Kind};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::ask;

const INDENT: &str = "        ";

fn lit() -> bool {
    io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none()
}

fn quoted(id: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"@%+=:,./_-".contains(&byte);
    match id.bytes().all(plain) {
        true => id.to_string(),
        false => format!("'{}'", id.replace('\'', r"'\''")),
    }
}

fn lines(finding: &Finding, lit: bool) -> Vec<String> {
    let status = finding.status;
    let caps = word(status).to_uppercase();
    let first = format!("{} {caps}  {}", status.square(), finding.text);
    let mut lines = vec![match lit && status == Status::Fail {
        true => format!("\x1b[7m{first}\x1b[0m"),
        false => first,
    }];
    let under = |text: &str| format!("{INDENT}{text}");
    lines.extend(finding.notes.iter().map(|note| under(note)));
    if !finding.fix.is_empty() {
        lines.push(under(&t("Fix: %s", &[&finding.fix])));
    }
    if let Some(offer) = &finding.offer {
        let command = format!("solanum-doctor fix {}", quoted(&finding.id));
        lines.push(under(&format!("{}: {command}", offer.words)));
    }
    lines
}

pub fn exit(counts: &Counts) -> ExitCode {
    match counts.fail {
        0 => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

pub fn plain(only: Option<Group>) -> ExitCode {
    let visit = ask::visit(only, &mut |event: &Event| {
        if matches!(event.kind, Kind::Warn | Kind::Fail | Kind::Skip) {
            eprintln!("{}", event.text);
        }
    });
    let found = checks::look(&visit, only, &mut |_, _| {});
    let lit = lit();
    for group in Group::ALL {
        let here: Vec<&Finding> = found.iter().filter(|one| one.group == group).collect();
        if here.is_empty() {
            continue;
        }
        println!("{}", group.label());
        for line in here.iter().flat_map(|finding| lines(finding, lit)) {
            println!("  {line}");
        }
        println!();
    }
    let counts = Counts::of(&found);
    println!("{}", counts.words());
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
        let here: Vec<_> = checks::ALL
            .iter()
            .filter(|one| one.group == group)
            .collect();
        if here.is_empty() {
            continue;
        }
        println!("{} ({})", group.label(), group.word());
        for check in here {
            println!("  {:<9} {}", check.word, t(check.about, &[]));
        }
    }
    let brought: Vec<String> = brought::all().into_iter().map(|one| one.name).collect();
    if !brought.is_empty() {
        let names = brought.join(", ");
        println!("{}", t("Brought by other packages: %s", &[&names]));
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

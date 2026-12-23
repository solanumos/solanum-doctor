mod act;
mod ask;
mod guided;
mod page;
mod show;
mod tell;

use std::env;
use std::io;
use std::process::ExitCode;

use doctor_model::finding::Group;
use solanum_common::words::{self, t};
use solanum_common::{log, print, run, tui};

use crate::act::Teller;

const PROGRAM: &str = "solanum-doctor";
const HELP: &str = "\
solanum-doctor: look the computer over, and mend what it can

Usage: solanum-doctor [COMMAND]

  (no command)            open the Check page in Settings, or in the terminal
  --tui                   open it in this terminal

Look and mend
  check                   look at everything
  check --only GROUP      look at the desktop, storage, network, hardware or
                          packages alone
  fix ID...               do what the check offers for what it found
  list                    every check there is

For other programs
  --json                  check and list as JSON
  --events                check and fix as they go, a line of JSON each; check
                          asks about each fix

The check runs as you. An administrator's password is asked for once, to read
the drives, the disk's key slots and the kernel's log. What they say is kept
for five minutes. --json never asks: it uses what was read in the last hour.

It ends with 1 when anything failed.";

fn misused(words: &[&str]) -> ExitCode {
    print::misused(PROGRAM, &t(HELP, &[]), words);
    ExitCode::from(2)
}

fn only(words: &mut Vec<&str>) -> Result<Option<Group>, String> {
    let Some(at) = words.iter().position(|word| *word == "--only") else {
        return Ok(None);
    };
    words.remove(at);
    if at >= words.len() {
        return Err(t("--only takes a group", &[]));
    }
    let name = words.remove(at);
    let group = Group::named(name);
    let names = Group::ALL.map(Group::word).join(", ");
    group
        .map(Some)
        .ok_or_else(|| t("There's no group %s: the groups are %s", &[&name, &names]))
}

fn check(all: &[&str]) -> ExitCode {
    let mut words = all[1..].to_vec();
    let only = match only(&mut words) {
        Ok(only) => only,
        Err(why) => {
            eprintln!("solanum-doctor: {why}");
            return ExitCode::from(2);
        }
    };
    match words[..] {
        [] => show::plain(only),
        ["--json"] => show::json(only),
        ["--events"] => guided::run(only),
        _ => misused(all),
    }
}

fn none() -> ExitCode {
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        match run::detach("solanum-settings", &["open", "check"]) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                eprintln!("solanum-doctor: {error}");
                return ExitCode::FAILURE;
            }
            Err(_) => {}
        }
    }
    match tui::usable() {
        true => page::show(),
        false => misused(&[]),
    }
}

fn fits(ids: &[&str]) -> bool {
    !ids.is_empty() && ids.iter().all(|id| !id.starts_with('-'))
}

fn main() -> ExitCode {
    log::start("solanum-doctor");
    words::start("solanum-doctor");
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        [] => none(),
        ["--tui"] => page::show(),
        ["-h" | "--help"] => {
            print::help(&t(HELP, &[]));
            ExitCode::SUCCESS
        }
        ["check", ..] => check(&words),
        ["fix", ref ids @ .., "--events"] if fits(ids) => act::fix(ids, &Teller::new(true)),
        ["fix", ref ids @ ..] if fits(ids) => act::fix(ids, &Teller::new(false)),
        ["list"] => show::list(),
        ["list", "--json"] => show::list_json(),
        ["notice"] => tell::notice(),
        _ => misused(&words),
    }
}

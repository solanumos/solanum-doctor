mod ask;
mod show;

use std::env;
use std::process::ExitCode;

use doctor_model::finding::Group;
use solanum_common::log;
use solanum_common::words::{self, t};

const USAGE: &str = "usage: solanum-doctor check [--only GROUP] [--json]
                              look at the computer, or at one GROUP of it: desktop,
                              storage, network, hardware or packages
       solanum-doctor list [--json]
                              every check there is

The check runs as you. An administrator's password is asked for once, to read the
drives, the disk's key slots and the kernel's log, and what they say is kept for five
minutes. --json never asks: it uses what was read in the last hour. Anything that
failed ends it with 1.";

fn usage() -> ExitCode {
    eprintln!("{}", t(USAGE, &[]));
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

fn check(mut words: Vec<&str>) -> ExitCode {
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
        _ => usage(),
    }
}

fn main() -> ExitCode {
    log::start("solanum-doctor");
    words::start("solanum-doctor");
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["-h" | "--help"] => {
            println!("{}", t(USAGE, &[]));
            ExitCode::SUCCESS
        }
        ["check", ..] => check(words[1..].to_vec()),
        ["list"] => show::list(),
        ["list", "--json"] => show::list_json(),
        _ => usage(),
    }
}

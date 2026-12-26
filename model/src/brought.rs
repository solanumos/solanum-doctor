use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use solanum_common::run::{Limit, Output};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::finding::{Does, Finding, Group, status};
use crate::outside::{ran, runs, why};

const FOLDER: &str = "/usr/lib/solanum/doctor.d";
const LOOKING: u64 = 20;
const MENDING: u64 = 60;
const MOST: usize = 64 << 10;
const LINES: usize = 50;
const LONGEST: usize = 40;
const PATH: &str = "PATH=/usr/local/bin:/usr/bin:/bin";
const KEPT: [&str; 17] = [
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_MESSAGES",
    "SOLANUM_LANGUAGE",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
    "DBUS_SYSTEM_BUS_ADDRESS",
    "WAYLAND_DISPLAY",
    "SWAYSOCK",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    pub name: String,
    path: PathBuf,
}

fn named(text: &str) -> bool {
    text.len() <= LONGEST
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn all() -> Vec<Brought> {
    let entries = fs::read_dir(FOLDER).into_iter().flatten().flatten();
    let mut all: Vec<Brought> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| named(name))
        .map(|name| Brought {
            path: Path::new(FOLDER).join(&name),
            name,
        })
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

impl Brought {
    fn run(&self, limit: u64, words: &[&str]) -> Result<Output, String> {
        let kept = KEPT.iter().filter_map(|key| {
            let value = env::var(key).ok()?;
            Some(format!("{key}={value}"))
        });
        let mut args = vec!["-i".to_string(), "--chdir=/".to_string(), PATH.to_string()];
        args.extend(kept);
        args.push(self.path.to_string_lossy().into_owned());
        args.extend(words.iter().map(|word| word.to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        ran(Limit::secs(limit).most(MOST), "env", &args)
    }

    fn read(&self, line: &str) -> Result<Finding, String> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [id, group, word, text, rest @ ..] = fields.as_slice() else {
            return Err(t("a line has fewer than four fields: %s", &[&line]));
        };
        let group = Group::named(group).ok_or_else(|| t("there's no group %s", &[group]))?;
        let status = status(word).ok_or_else(|| t("there's no status %s", &[word]))?;
        if !named(id)
            || text.trim().is_empty()
            || line.contains(|one: char| one != '\t' && one.is_control())
        {
            return Err(t("a line has no plain id and text: %s", &[&line]));
        }
        let (fix, offer) = match rest {
            [] => ("", ""),
            [fix] => (*fix, ""),
            [fix, offer] => (*fix, *offer),
            _ => return Err(t("a line has more than six fields: %s", &[&line])),
        };
        let wrong = matches!(status, Status::Warn | Status::Fail);
        if !offer.trim().is_empty() && !wrong {
            return Err(t("%s needs no fix, yet it offers one", &[id]));
        }
        let finding = Finding {
            status,
            ..group.pass(&format!("{}.{id}", self.name), text).fix(fix)
        };
        Ok(match offer.trim() {
            "" => finding,
            offer => finding.offers(offer, Does::Package(self.name.clone(), id.to_string())),
        })
    }

    fn broken(&self, why: &str) -> Finding {
        let words = t(
            "The check solanum-%s brings didn't work: %s",
            &[&self.name, &why],
        );
        let fix = "Run %s to see what it says; reinstalling solanum-%s puts it back";
        Group::Packages
            .warn(&self.name, &words)
            .fix(&t(fix, &[&self.path.display(), &self.name]))
    }

    fn late(&self) -> Finding {
        Group::Packages
            .warn(
                &self.name,
                &t("The check solanum-%s brings took too long", &[&self.name]),
            )
            .fix(&t("Check again when the computer has less to do", &[]))
    }

    pub fn look(&self) -> Vec<Finding> {
        if !runs(&self.path) {
            return vec![self.broken(&t("it isn't a program", &[]))];
        }
        let output = match self.run(LOOKING, &[]) {
            Ok(output) => output,
            Err(why) => return vec![self.broken(&why)],
        };
        let mut problem = match output.ok() {
            true => None,
            false => Some(why(&self.name, &output)),
        };
        let mut found: Vec<Finding> = Vec::new();
        let text = output.text();
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        for line in lines.by_ref().take(LINES) {
            match self.read(line) {
                Ok(finding) if found.iter().any(|other| other.id == finding.id) => {
                    problem.get_or_insert_with(|| t("it names %s twice", &[&finding.id]));
                }
                Ok(finding) => found.push(finding),
                Err(why) => {
                    problem.get_or_insert(why);
                }
            }
        }
        if lines.next().is_some() {
            problem.get_or_insert_with(|| t("it prints more than %d lines", &[&LINES]));
        }
        found.extend(match output.timed_out {
            true => Some(self.late()),
            false => problem.map(|why| self.broken(&why)),
        });
        found
    }

    pub fn mend(&self, id: &str) -> Result<(), String> {
        let output = self.run(MENDING, &["fix", id])?;
        match output.ok() {
            true => Ok(()),
            false => Err(why(&self.name, &output)),
        }
    }
}

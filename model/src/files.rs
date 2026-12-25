use solanum_common::lock;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Does, Finding, Group};
use crate::outside::{ran, said, why};
use crate::visit::Visit;

pub const WORD: &str = "files";
const GROUP: Group = Group::Packages;
const ASKING: u64 = 20;
const COMPARING: u64 = 60;
const MOST: usize = 4 << 20;
const FORMAT: &str = "${db:Status-Abbrev}\t${Package}\n";
const NOTHING: i32 = 1;
const MISSING: &str = "missing";
const DENIED: &str = " (Permission denied)";
const SHOWN: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub whole: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    pub yours: usize,
    pub shut: usize,
}

fn ours(name: &str) -> bool {
    name == "solanum" || name.starts_with("solanum-")
}

fn package(line: &str) -> Option<Package> {
    let (state, name) = line.split_once('\t')?;
    let state = state.chars().nth(1)?;
    (ours(name) && !matches!(state, 'n' | 'c')).then(|| Package {
        name: name.to_string(),
        whole: state == 'i',
    })
}

pub fn installed() -> Result<Vec<Package>, String> {
    let args = ["-W", "-f", FORMAT, "solanum*"];
    let output = ran(Limit::secs(ASKING), "dpkg-query", &args)?;
    if !output.ok() && output.code != Some(NOTHING) {
        return Err(why("dpkg-query", &output));
    }
    Ok(output.text().lines().filter_map(package).collect())
}

impl Changes {
    fn heard(&mut self, line: &str) {
        let (Some(what), Some(path)) = (line.get(..9), line.get(12..)) else {
            return;
        };
        let compared = what.contains(|mark| !matches!(mark, '?' | '.'));
        match what.trim() {
            _ if !compared || path.ends_with(DENIED) => self.shut += 1,
            _ if line.as_bytes()[10] == b'c' => self.yours += 1,
            MISSING => self.missing.push(path.to_string()),
            _ => self.changed.push(path.to_string()),
        }
    }

    pub fn none(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty()
    }
}

pub fn compared(names: &[&str]) -> Result<Changes, String> {
    let mut args = vec!["--verify"];
    args.extend_from_slice(names);
    let text = said(Limit::secs(COMPARING).most(MOST), "dpkg", &args)?;
    let mut changes = Changes::default();
    text.lines().for_each(|line| changes.heard(line));
    Ok(changes)
}

fn sentence(name: &str, missing: usize, changed: usize) -> String {
    match (missing, changed) {
        (1, 0) => t("%s is missing 1 file", &[&name]),
        (_, 0) => t("%s is missing %d files", &[&name, &missing]),
        (0, 1) => t("%s has 1 changed file", &[&name]),
        (0, _) => t("%s has %d changed files", &[&name, &changed]),
        _ => t(
            "%s has %d files missing or changed",
            &[&name, &(missing + changed)],
        ),
    }
}

fn finding(package: &Package) -> Result<Option<Finding>, String> {
    let name = &package.name;
    let id = format!("{WORD}.{name}");
    let fix = "Reinstalling puts its files back, and leaves your own in ~/.config/solanum alone";
    let offered = |finding: Finding| {
        let words = t("Reinstall %s", &[name]);
        finding
            .fix(&t(fix, &[]))
            .offers(&words, Does::Reinstall(name.clone()))
    };
    if !package.whole {
        let words = t("%s is only half installed", &[name]);
        return Ok(Some(offered(GROUP.fail(&id, &words))));
    }
    let changes = compared(&[name])?;
    if changes.none() {
        return Ok(None);
    }
    let words = sentence(name, changes.missing.len(), changes.changed.len());
    let missing = changes.missing.iter().map(|path| t("Missing: %s", &[path]));
    let changed = changes.changed.iter().map(|path| t("Changed: %s", &[path]));
    let notes: Vec<String> = missing.chain(changed).take(SHOWN).collect();
    Ok(Some(offered(GROUP.fail(&id, &words).notes(&notes))))
}

fn found() -> Result<Vec<Finding>, String> {
    if let Some(holder) = lock::holder() {
        let words = t(
            "%s is changing the system now, so the installed files weren't compared",
            &[&holder],
        );
        return Ok(vec![GROUP.skip(WORD, &words)]);
    }
    let packages = installed()?;
    if packages.is_empty() {
        let words = t("No package of Solanum's is installed", &[]);
        return Ok(vec![GROUP.skip(WORD, &words)]);
    }
    let names: Vec<&str> = packages.iter().map(|one| one.name.as_str()).collect();
    let changes = compared(&names)?;
    if !changes.none() || packages.iter().any(|one| !one.whole) {
        let found: Result<Vec<_>, String> = packages.iter().map(finding).collect();
        return Ok(found?.into_iter().flatten().collect());
    }
    let words = t(
        "Every file of Solanum's %d packages is as it was installed",
        &[&packages.len()],
    );
    let notes = [
        (
            changes.yours,
            "Settings of theirs in /etc that you've changed: %d",
        ),
        (
            changes.shut,
            "Files your account can't read, so they weren't compared: %d",
        ),
    ];
    let notes = notes.into_iter().filter(|(count, _)| *count > 0);
    let notes: Vec<String> = notes.map(|(count, words)| t(words, &[&count])).collect();
    Ok(vec![GROUP.pass(WORD, &words).notes(&notes)])
}

pub fn look(_: &Visit) -> Vec<Finding> {
    found().unwrap_or_else(|why| {
        let what = t("the installed files", &[]);
        vec![GROUP.unsure(WORD, &what, &why)]
    })
}

use std::fs::File;
use std::io::{self, Read as _, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use doctor_model::finding::{Counts, Finding, Group, word};
use doctor_model::read::Read;
use doctor_model::visit::Visit;
use doctor_model::{checks, time};
use solanum_common::events::{Ending, Event, Events};
use solanum_common::privilege::PKEXEC;
use solanum_common::status::Status;
use solanum_common::tui::{self, Page, Row, Screen};
use solanum_common::words::t;

use crate::act::{self, Batch};
use crate::ask;

const PROGRAM: &str = "solanum-doctor";
const TICK: Duration = Duration::from_millis(400);
const LONGEST: Duration = Duration::from_secs(60 * 60);
const WIDE: usize = 60;

#[derive(Default)]
struct Seen {
    found: Vec<Finding>,
    parts: Vec<&'static str>,
    read: Read,
    at: Option<i64>,
    looking: Option<(usize, usize)>,
    looks: u64,
}

#[derive(Clone, Default)]
struct Look(Arc<Mutex<Seen>>);

impl Look {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self) -> (u64, Read, Vec<Finding>) {
        let mut seen = self.seen();
        seen.looks += 1;
        seen.looking = Some((0, 0));
        (seen.looks, seen.read.clone(), seen.found.clone())
    }

    fn end(&self, at: u64, found: Vec<Finding>) {
        let mut seen = self.seen();
        if seen.looks == at {
            seen.found = found;
            seen.looking = None;
        }
    }

    fn whole(&self) {
        let look = self.clone();
        let (at, read, _) = self.begin();
        thread::spawn(move || {
            let visit = match Visit::new(Read::default()).root {
                true => ask::unasked(None),
                false => Arc::new(Visit::new(read)),
            };
            let found = checks::look(&visit, None, &mut |done, total| {
                let mut seen = look.seen();
                if seen.looks == at {
                    seen.looking = Some((done, total));
                }
            });
            look.end(at, found);
        });
    }

    fn touched(&self, ids: Vec<String>) {
        let look = self.clone();
        let (at, read, found) = self.begin();
        thread::spawn(move || {
            let visit = Arc::new(Visit::new(read));
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            look.end(at, checks::refreshed(&visit, found, &ids));
        });
    }

    fn offers(&self) -> Vec<Finding> {
        let seen = self.seen();
        let offers = seen.found.iter().filter(|finding| finding.offer.is_some());
        offers.cloned().collect()
    }
}

fn caught(mut stream: UnixStream) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut said = Vec::new();
        let _ = stream.read_to_end(&mut said);
        String::from_utf8_lossy(&said).into_owned()
    })
}

fn asked(screen: &mut Screen, parts: &[&str]) -> Result<Read, String> {
    let failed = |error: io::Error| t("doctor-helper can't start: %s", &[&error]);
    let (said, out) = UnixStream::pair().map_err(failed)?;
    let (errors, err) = UnixStream::pair().map_err(failed)?;
    let terminal = File::from(io::stdout().as_fd().try_clone_to_owned().map_err(failed)?);
    let waiting = t("Waiting for an administrator's password", &[]);
    let waiting = format!("\n{waiting}\n\n");
    let mut command = Command::new(PKEXEC);
    command
        .arg(ask::root(parts).path())
        .arg("read")
        .args(parts)
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(out))
        .stderr(OwnedFd::from(err));
    unsafe {
        command.pre_exec(move || {
            let _ = (&terminal).write_all(waiting.as_bytes());
            Ok(())
        });
    }
    let (said, errors) = (caught(said), caught(errors));
    let ran = screen.hand(&mut command);
    drop(command);
    let (said, errors) = (said.join(), errors.join());
    let ending = Ending {
        code: ran.map_err(failed)?.code(),
        errors: errors.unwrap_or_default(),
        ..Ending::default()
    };
    let said = said.unwrap_or_default();
    let found = said.lines().filter_map(Event::parse);
    found
        .filter_map(|event| ask::answer(&event))
        .last()
        .ok_or_else(|| ask::why(&ending))
}

fn read(look: &Look, screen: &mut Screen) {
    let parts = look.seen().parts.clone();
    match asked(screen, &parts) {
        Ok(read) => {
            ask::keep(&read);
            let mut seen = look.seen();
            (seen.read, seen.at) = (read, Some(time::now()));
            drop(seen);
            look.whole();
        }
        Err(why) => screen.told(Status::Fail, &why),
    }
}

fn followed(screen: &mut Screen, batch: &Batch) -> io::Result<Ending> {
    let title = t("Mending what the check found", &[]);
    match batch {
        Batch::Root(verb, args) => screen.follow_root(&title, act::root(verb, args)),
        Batch::Mine(ids) => {
            let mut args = vec!["fix"];
            args.extend(ids.iter().map(String::as_str));
            args.push("--events");
            screen.follow(&title, Events::spawn(PROGRAM, &args, LONGEST)?)
        }
    }
}

fn mend(look: &Look, screen: &mut Screen, chosen: &[Finding]) {
    let all: Vec<&Finding> = chosen.iter().collect();
    for batch in act::batches(&all) {
        match followed(screen, &batch) {
            Ok(ending) if ask::not_allowed(ending.code) => {
                let words = "No administrator allowed it, so nothing changed";
                screen.told(Status::NotRun, &t(words, &[]));
                break;
            }
            Ok(_) => {}
            Err(error) => screen.told(Status::Fail, &t("The fix can't start: %s", &[&error])),
        }
    }
    look.touched(chosen.iter().map(|finding| finding.id.clone()).collect());
}

fn open(look: &Look, screen: &mut Screen, finding: &Finding) {
    let mut lines = vec![finding.text.clone()];
    lines.extend(finding.notes.iter().cloned());
    if !finding.fix.is_empty() {
        lines.push(t("Fix: %s", &[&finding.fix]));
    }
    let title = finding.group.label();
    let Some(offer) = &finding.offer else {
        let _ = screen.view(&title, &lines);
        return;
    };
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    if let Ok(true) = screen.confirm(&title, &lines, &offer.words) {
        mend(look, screen, std::slice::from_ref(finding));
    }
}

fn none(screen: &mut Screen) {
    let words = "Nothing here has a fix the doctor can do by itself";
    screen.notice(&t(words, &[]));
}

fn one(look: &Look, screen: &mut Screen) {
    let offers = look.offers();
    if let [finding] = offers.as_slice() {
        return open(look, screen, finding);
    }
    if offers.is_empty() {
        return none(screen);
    }
    let labels: Vec<String> = offers
        .iter()
        .filter_map(|finding| Some((finding, finding.offer.as_ref()?)))
        .map(|(finding, offer)| format!("{}: {}", offer.words, finding.text))
        .collect();
    let items: Vec<&str> = labels.iter().map(String::as_str).collect();
    let Ok(Some(picked)) = screen.choose(&t("Fix which one?", &[]), &[], &items) else {
        return;
    };
    let chosen = labels.iter().position(|label| *label == picked);
    if let Some(finding) = chosen.and_then(|at| offers.get(at)) {
        mend(look, screen, std::slice::from_ref(finding));
    }
}

fn all(look: &Look, screen: &mut Screen) {
    let offers = look.offers();
    if offers.is_empty() {
        return none(screen);
    }
    let words = offers.iter().filter_map(|finding| finding.offer.as_ref());
    let lines: Vec<&str> = words.map(|offer| offer.words.as_str()).collect();
    let title = t("Do every fix?", &[]);
    if let Ok(true) = screen.confirm(&title, &lines, &t("Do them all", &[])) {
        mend(look, screen, &offers);
    }
}

fn head(look: &Look, seen: &Seen) -> Vec<Row> {
    let mut rows = vec![match seen.looking {
        Some((done, total)) => {
            let count = format!("{done} / {total}");
            let count = if total > 0 { count } else { String::new() };
            Row::note(&t("Looking at the computer", &[]), &count).status(Some(Status::Running))
        }
        None => Row::note(&Counts::of(&seen.found).words(), ""),
    }];
    if seen.parts.is_empty() {
        return rows;
    }
    let (label, press) = match seen.at {
        Some(at) => (
            t(
                "The drives, the disk's key and the kernel's log, as of %s",
                &[&time::when(at)],
            ),
            t("Check again", &[]),
        ),
        None => (
            t(
                "The drives, the disk's key and the kernel's log aren't read yet",
                &[],
            ),
            t("Check", &[]),
        ),
    };
    let help = "It needs an administrator's password, which is kept for five minutes";
    let look = look.clone();
    let row = Row::button(&label, &press).help(&t(help, &[]));
    rows.push(row.on_change(move |_, screen| read(&look, screen)));
    rows
}

fn row(look: &Look, finding: &Finding) -> Row {
    let more = finding.text.chars().count() > WIDE
        || !finding.notes.is_empty()
        || !finding.fix.is_empty()
        || finding.offer.is_some();
    let row = match more {
        false => Row::note(&finding.text, ""),
        true => {
            let (look, finding) = (look.clone(), finding.clone());
            Row::button(&finding.text, &t("Open", &[]))
                .on_change(move |_, screen| open(&look, screen, &finding))
        }
    };
    row.help(&finding.fix)
        .keywords(&[word(finding.status), finding.group.word()])
        .status(Some(finding.status))
}

fn rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    let mut rows = head(look, &seen);
    for group in Group::ALL {
        let here: Vec<&Finding> = seen.found.iter().filter(|one| one.group == group).collect();
        if here.is_empty() {
            continue;
        }
        let counts = Counts::of(here.iter().copied());
        rows.push(Row::note(&group.label().to_uppercase(), &counts.words()));
        rows.extend(here.into_iter().map(|finding| row(look, finding)));
    }
    rows
}

pub fn show() -> ExitCode {
    let look = Look::default();
    if !Visit::new(Read::default()).root {
        let mut seen = look.seen();
        seen.parts = Read::parts(None);
        seen.read = Read::kept(ask::RECENT);
        seen.at = Read::when(ask::RECENT).map(time::seconds);
    }
    look.whole();
    let (filled, first, every, again) = (look.clone(), look.clone(), look.clone(), look);
    let page = Page::new(&t("Check", &[]))
        .fill(move || rows(&filled))
        .every(TICK)
        .key('f', &t("fixes one", &[]), move |screen| one(&first, screen))
        .key('F', &t("fixes all", &[]), move |screen| all(&every, screen))
        .key('r', &t("looks again", &[]), move |_| again.whole());
    match tui::run(page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", t("The screen didn't work: %s", &[&error]));
            ExitCode::FAILURE
        }
    }
}

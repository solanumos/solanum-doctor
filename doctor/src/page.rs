use std::fs::File;
use std::io::{self, Read as _, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use doctor_model::finding::{Counts, Finding, word};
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
    let title = t("Fixing what the check found", &[]);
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
                screen.notice(&t(words, &[]));
                break;
            }
            Ok(_) => {}
            Err(error) => screen.told(Status::Fail, &t("The fix can't start: %s", &[&error])),
        }
    }
    look.touched(chosen.iter().map(|finding| finding.id.clone()).collect());
}

fn open(look: &Look, screen: &mut Screen, finding: &Finding) {
    let mut lines = finding.notes.clone();
    if !finding.fix.is_empty() {
        lines.push(t("Fix: %s", &[&finding.fix]));
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let offer = finding.offer.as_ref().map(|offer| offer.words.as_str());
    let offers: Vec<&str> = offer.into_iter().collect();
    if let Ok(Some(_)) = screen.choose(&finding.text, &lines, &offers) {
        mend(look, screen, std::slice::from_ref(finding));
    }
}

fn none(look: &Look, screen: &mut Screen) {
    let seen = look.seen();
    let words = if seen.found.is_empty() {
        "Looking at the computer"
    } else if seen.found.iter().any(Finding::wrong) {
        "None of these can be fixed from here. Open one to read what helps"
    } else if seen.at.is_none() && !seen.parts.is_empty() {
        "Nothing found so far needs fixing"
    } else {
        "Nothing needs fixing"
    };
    drop(seen);
    screen.notice(&t(words, &[]));
}

fn one(look: &Look, screen: &mut Screen) {
    let offers = look.offers();
    if let [finding] = offers.as_slice() {
        return open(look, screen, finding);
    }
    if offers.is_empty() {
        return none(look, screen);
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
        return none(look, screen);
    }
    let words = offers.iter().filter_map(|finding| finding.offer.as_ref());
    let lines: Vec<&str> = words.map(|offer| offer.words.as_str()).collect();
    let title = t("Do every fix?", &[]);
    if let Ok(true) = screen.confirm(&title, &lines, &t("Do them all", &[])) {
        mend(look, screen, &offers);
    }
}

fn root(look: &Look, seen: &Seen) -> Option<(Status, Row)> {
    if seen.parts.is_empty() {
        return None;
    }
    let (label, press, status) = match seen.at {
        Some(at) => (
            t(
                "The drives, the disk's key and the kernel's log, at %s",
                &[&time::clock(at)],
            ),
            t("Check again", &[]),
            Status::Pass,
        ),
        None => (
            t(
                "The drives, the disk's key and the kernel's log aren't read yet",
                &[],
            ),
            t("Check", &[]),
            Status::NotRun,
        ),
    };
    let help = "It needs an administrator's password, which is kept for five minutes";
    let look = look.clone();
    let row = Row::button(&label, &press).help(&t(help, &[]));
    let row = row.status(Some(status));
    Some((status, row.on_change(move |_, screen| read(&look, screen))))
}

fn row(look: &Look, finding: &Finding) -> Row {
    let more = !finding.notes.is_empty() || !finding.fix.is_empty() || finding.offer.is_some();
    let row = match more {
        false => Row::note(&finding.text, ""),
        true => {
            let (look, finding) = (look.clone(), finding.clone());
            Row::opens(&finding.text).on_change(move |_, screen| open(&look, screen, &finding))
        }
    };
    row.help(&finding.fix)
        .keywords(&[word(finding.status), &finding.group.label()])
        .status(Some(finding.status))
}

fn section(look: &Look, seen: &Seen, statuses: &[Status], root: Option<(Status, Row)>) -> Vec<Row> {
    let stale = seen.at.is_none() || seen.looking.is_some();
    let unread = stale && !seen.parts.is_empty();
    let mut found = Vec::new();
    for status in statuses {
        let here = seen.found.iter().filter(|one| one.status == *status);
        found.extend(here.filter(|one| !(unread && one.unread)));
    }
    let mut counts = Counts::of(found.iter().copied());
    match root {
        Some((Status::Pass, _)) => counts.pass += 1,
        Some(_) => counts.skip += 1,
        None => {}
    }
    let rows = found.into_iter().map(|finding| row(look, finding));
    let root = root.map(|(_, row)| row);
    let rows: Vec<Row> = root.into_iter().chain(rows).collect();
    match rows.is_empty() {
        true => rows,
        false => std::iter::once(Row::heading(&counts.words()))
            .chain(rows)
            .collect(),
    }
}

fn rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    if seen.found.is_empty() {
        let looking = t("Looking at the computer", &[]);
        return vec![Row::note(&looking, "").status(Some(Status::Running))];
    }
    let (passed, skipped) = match seen.at {
        Some(_) => (root(look, &seen), None),
        None => (None, root(look, &seen)),
    };
    let mut rows = section(look, &seen, &[Status::Fail, Status::Warn], None);
    rows.extend(section(look, &seen, &[Status::Pass], passed));
    rows.extend(section(look, &seen, &[Status::NotRun], skipped));
    rows
}

fn state(look: &Look) -> String {
    match look.seen().looking {
        Some((done, total)) if total > 0 => t("Looking, %d of %d", &[&done, &total]),
        Some(_) => t("Looking", &[]),
        None => String::new(),
    }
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
    let (filled, stated, first) = (look.clone(), look.clone(), look.clone());
    let (every, again) = (look.clone(), look);
    let about = "The desktop, the storage, the network, the hardware and the packages";
    let page = Page::new(&t("System check", &[]))
        .about(&t(about, &[]))
        .state(move || state(&stated))
        .fill(move || rows(&filled))
        .every(TICK)
        .key('f', &t("fix one", &[]), move |screen| one(&first, screen))
        .key('F', &t("fix all", &[]), move |screen| all(&every, screen))
        .key('r', &t("look again", &[]), move |_| again.whole());
    match tui::run(page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", t("The screen didn't work: %s", &[&error]));
            ExitCode::FAILURE
        }
    }
}

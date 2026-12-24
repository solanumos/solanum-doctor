use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use doctor_model::brought;
use doctor_model::checks;
use doctor_model::finding::{Does, Finding};
use doctor_model::read::Read;
use doctor_model::systemd;
use doctor_model::visit::Visit;
use solanum_common::events::{self, Event, Events, Kind};
use solanum_common::print::Told;
use solanum_common::privilege::{self, Root};
use solanum_common::words::t;

use crate::ask;

const TICK: Duration = Duration::from_millis(100);
const LONGEST: Duration = Duration::from_secs(3 * 60 * 60);
const MOST: usize = 20;

type Done = Result<(), Option<String>>;

pub struct Teller {
    events: bool,
    told: RefCell<Told>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Batch {
    Root(&'static str, Vec<String>),
    Mine(Vec<String>),
}

impl Teller {
    pub fn new(events: bool) -> Teller {
        Teller {
            events,
            told: RefCell::default(),
        }
    }

    pub fn tell(&self, event: &Event) {
        match event.kind {
            _ if self.events => events::send(event),
            _ if self.told.borrow_mut().heard(event) => {}
            Kind::Log | Kind::Progress | Kind::Done => {}
            Kind::Warn | Kind::Fail => eprintln!("{}", event.text),
            _ => println!("{}", event.text),
        }
    }

    pub fn say(&self, kind: Kind, text: &str) {
        self.tell(&Event::new(kind, text));
    }

    fn stopped(&self) -> bool {
        self.events && events::stopped()
    }
}

pub fn root(verb: &str, args: &[String]) -> Root {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = privilege::root("doctor").action("fix");
    root.verb(verb, &args).within(LONGEST)
}

pub fn batches(chosen: &[&Finding]) -> Vec<Batch> {
    let (mut units, mut packages, mut mine) = (Vec::new(), Vec::new(), Vec::new());
    let mut all = Vec::new();
    for finding in chosen {
        match finding.offer.as_ref().map(|offer| &offer.does) {
            Some(Does::Restart(unit)) => units.push(unit.clone()),
            Some(Does::Reinstall(package)) => packages.push(package.clone()),
            Some(Does::Space) => all.push(Batch::Root("space", Vec::new())),
            Some(Does::Timers) => all.push(Batch::Root("timers", Vec::new())),
            Some(Does::RestartOwn(_) | Does::Package(..)) => mine.push(finding.id.clone()),
            None => {}
        }
    }
    for (verb, names) in [("restart", units), ("reinstall", packages)] {
        let parts = names.chunks(MOST);
        all.extend(parts.map(|part| Batch::Root(verb, part.to_vec())));
    }
    if !mine.is_empty() {
        all.push(Batch::Mine(mine));
    }
    all
}

fn followed(mut started: Events, teller: &Teller) -> Done {
    let mut told = false;
    while !started.ended() {
        if teller.stopped() {
            started.stop();
        }
        if let Some(event) = started.wait(TICK) {
            told |= matches!(event.kind, Kind::Fail | Kind::Skip);
            teller.tell(&event);
        }
    }
    let ending = started.end();
    match (ending.ok(), told) {
        (true, _) => Ok(()),
        (false, true) => Err(None),
        (false, false) if ask::not_allowed(ending.code) => Err(Some(t(
            "No administrator allowed it, so nothing changed",
            &[],
        ))),
        (false, false) => Err(Some(ask::why(&ending))),
    }
}

fn mine(finding: &Finding, teller: &Teller) -> Result<(), String> {
    let Some(offer) = &finding.offer else {
        return Ok(());
    };
    teller.say(Kind::Busy, &offer.words);
    let done = match &offer.does {
        Does::RestartOwn(unit) => systemd::restart(true, unit),
        Does::Package(name, id) => {
            let mut all = brought::all().into_iter();
            match all.find(|brought| brought.name == *name) {
                Some(brought) => brought.mend(id),
                None => Err(t("solanum-%s brings no check any more", &[name])),
            }
        }
        _ => return Ok(()),
    };
    done?;
    teller.say(Kind::Ok, &t("Done: %s", &[&offer.words]));
    Ok(())
}

fn batch(batch: &Batch, chosen: &[&Finding], teller: &Teller) -> Done {
    match batch {
        Batch::Root(verb, args) => {
            let started = root(verb, args).run();
            let started =
                started.map_err(|error| Some(t("doctor-helper can't start: %s", &[&error])))?;
            followed(started, teller)
        }
        Batch::Mine(ids) => {
            let mut done = Ok(());
            for finding in chosen.iter().filter(|one| ids.contains(&one.id)) {
                if let Err(why) = mine(finding, teller) {
                    teller.say(Kind::Fail, &why);
                    done = Err(None);
                }
            }
            done
        }
    }
}

pub fn mend(chosen: &[&Finding], teller: &Teller) -> bool {
    let mut whole = true;
    for part in batches(chosen) {
        if teller.stopped() {
            return false;
        }
        if let Err(why) = batch(&part, chosen, teller) {
            whole = false;
            if let Some(why) = why {
                teller.say(Kind::Fail, &why);
            }
        }
    }
    whole
}

fn look(ids: &[&str]) -> Vec<Finding> {
    checks::again(&Arc::new(Visit::new(Read::default())), ids)
}

fn chosen<'a>(found: &'a [Finding], id: &str) -> Result<&'a Finding, String> {
    let finding = found
        .iter()
        .find(|finding| finding.id == id)
        .ok_or_else(|| t("There's nothing called %s to fix now", &[&id]))?;
    match finding.offer {
        Some(_) => Ok(finding),
        None => Err(t(
            "%s: the doctor has no fix of its own for that",
            &[&finding.text],
        )),
    }
}

pub fn fix(ids: &[&str], teller: &Teller) -> ExitCode {
    let found = look(ids);
    let chosen: Result<Vec<&Finding>, String> = ids.iter().map(|id| chosen(&found, id)).collect();
    let chosen = match chosen {
        Ok(chosen) => chosen,
        Err(why) => {
            teller.say(Kind::Fail, &why);
            return ExitCode::FAILURE;
        }
    };
    if !mend(&chosen, teller) {
        return ExitCode::FAILURE;
    }
    let left = look(ids);
    let still: Vec<&Finding> = left
        .iter()
        .filter(|finding| finding.wrong() && ids.contains(&finding.id.as_str()))
        .collect();
    for finding in &still {
        teller.say(Kind::Fail, &t("It didn't help: %s", &[&finding.text]));
    }
    match still.is_empty() {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

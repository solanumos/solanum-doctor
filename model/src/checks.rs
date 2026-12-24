use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::words::t;

use crate::brought::{self, Brought};
use crate::finding::{Finding, Group};
use crate::visit::Visit;
use crate::{
    battery, crashes, disks, drives, files, heat, kernel, key, login, memory, points, services,
    session, waiting,
};

const DEADLINE: Duration = Duration::from_secs(45);

pub struct Check {
    pub word: &'static str,
    pub group: Group,
    pub about: &'static str,
    look: fn(&Visit) -> Vec<Finding>,
}

#[derive(Clone)]
enum Job {
    Own(&'static Check),
    Brought(Brought),
}

pub static ALL: [Check; 16] = [
    Check {
        word: session::WORD,
        group: Group::Desktop,
        about: "The parts of the desktop are running",
        look: session::look,
    },
    Check {
        word: login::WORD,
        group: Group::Desktop,
        about: "How the last login ended",
        look: login::look,
    },
    Check {
        word: services::WORD,
        group: Group::Desktop,
        about: "Services of the system that failed",
        look: services::look,
    },
    Check {
        word: services::OWN,
        group: Group::Desktop,
        about: "Services of yours that failed",
        look: services::look_own,
    },
    Check {
        word: crashes::WORD,
        group: Group::Desktop,
        about: "Programs that crashed since the start",
        look: crashes::look,
    },
    Check {
        word: points::WORD,
        group: Group::Storage,
        about: "Restore points are being taken",
        look: points::look,
    },
    Check {
        word: disks::WORD,
        group: Group::Storage,
        about: "How full the disk is",
        look: disks::look,
    },
    Check {
        word: drives::WORD,
        group: Group::Storage,
        about: "What the drives say of their health",
        look: drives::look,
    },
    Check {
        word: key::WORD,
        group: Group::Storage,
        about: "The encrypted disk has a recovery key",
        look: key::look,
    },
    Check {
        word: battery::WORD,
        group: Group::Hardware,
        about: "How much the battery still holds",
        look: battery::look,
    },
    Check {
        word: memory::WORD,
        group: Group::Hardware,
        about: "Errors the memory reports",
        look: memory::look,
    },
    Check {
        word: kernel::MACHINE,
        group: Group::Hardware,
        about: "Hardware errors in the kernel's log",
        look: kernel::look_machine,
    },
    Check {
        word: heat::WORD,
        group: Group::Hardware,
        about: "How hot the hottest part is",
        look: heat::look,
    },
    Check {
        word: kernel::FIRMWARE,
        group: Group::Hardware,
        about: "Firmware errors in the kernel's log",
        look: kernel::look_firmware,
    },
    Check {
        word: waiting::WORD,
        group: Group::Packages,
        about: "Updates that wait",
        look: waiting::look,
    },
    Check {
        word: files::WORD,
        group: Group::Packages,
        about: "The files of Solanum's packages",
        look: files::look,
    },
];

impl Job {
    fn word(&self) -> &str {
        match self {
            Job::Own(check) => check.word,
            Job::Brought(brought) => &brought.name,
        }
    }

    fn look(&self, visit: &Visit) -> Vec<Finding> {
        match self {
            Job::Own(check) => (check.look)(visit),
            Job::Brought(brought) => brought.look(),
        }
    }

    fn fits(&self, group: Group) -> bool {
        match self {
            Job::Own(check) => check.group == group,
            Job::Brought(_) => true,
        }
    }

    fn late(&self) -> Finding {
        let (group, about) = match self {
            Job::Own(check) => (check.group, t(check.about, &[])),
            Job::Brought(brought) => {
                let words = t("What solanum-%s checks itself", &[&brought.name]);
                (Group::Packages, words)
            }
        };
        let words = t("Not checked, since it took too long: %s", &[&about]);
        group.skip(self.word(), &words)
    }
}

fn jobs(visit: &Visit) -> Vec<Job> {
    let mut jobs: Vec<Job> = ALL.iter().map(Job::Own).collect();
    if !visit.root {
        jobs.extend(brought::all().into_iter().map(Job::Brought));
    }
    jobs
}

fn run(visit: &Arc<Visit>, jobs: Vec<Job>, told: &mut dyn FnMut(usize, usize)) -> Vec<Finding> {
    let total = jobs.len();
    let (sender, receiver) = mpsc::channel();
    for (at, job) in jobs.iter().cloned().enumerate() {
        let (sender, visit) = (sender.clone(), Arc::clone(visit));
        thread::spawn(move || {
            let _ = sender.send((at, job.look(&visit)));
        });
    }
    drop(sender);
    let end = Instant::now() + DEADLINE;
    let mut answers: Vec<Option<Vec<Finding>>> = vec![None; total];
    for done in 0..total {
        told(done, total);
        let left = end.saturating_duration_since(Instant::now());
        let Ok((at, found)) = receiver.recv_timeout(left) else {
            break;
        };
        answers[at] = Some(found);
    }
    let answers = answers.into_iter().zip(&jobs);
    answers
        .flat_map(|(found, job)| found.unwrap_or_else(|| vec![job.late()]))
        .collect()
}

pub fn look(
    visit: &Arc<Visit>,
    only: Option<Group>,
    told: &mut dyn FnMut(usize, usize),
) -> Vec<Finding> {
    let mut jobs = jobs(visit);
    jobs.retain(|job| only.is_none_or(|group| job.fits(group)));
    let words: Vec<String> = jobs.iter().map(|job| job.word().to_string()).collect();
    let mut found = run(visit, jobs, told);
    let whole = |finding: &Finding| words.contains(&finding.id);
    found.retain(|finding| only.is_none_or(|group| finding.group == group || whole(finding)));
    found.sort_by_key(|finding| finding.group);
    found
}

fn word(id: &str) -> &str {
    id.split('.').next().unwrap_or_default()
}

pub fn again(visit: &Arc<Visit>, ids: &[&str]) -> Vec<Finding> {
    let mut jobs = jobs(visit);
    jobs.retain(|job| ids.iter().any(|id| word(id) == job.word()));
    run(visit, jobs, &mut |_, _| {})
}

pub fn refreshed(visit: &Arc<Visit>, mut found: Vec<Finding>, ids: &[&str]) -> Vec<Finding> {
    let old = |finding: &Finding| ids.iter().any(|id| word(id) == word(&finding.id));
    let at = found.iter().position(old).unwrap_or(found.len());
    found.retain(|finding| !old(finding));
    found.splice(at..at, again(visit, ids));
    found.sort_by_key(|finding| finding.group);
    found
}

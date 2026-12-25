use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use doctor_model::{disks, drives, time};
use solanum_common::bus::Bus;
use solanum_common::bus::dunst::{Answer, Dunst, Notice, Urgency};
use solanum_common::words::t;
use solanum_common::{fs as files, log, paths, run};

const APP: &str = "System check";
const FULL: u64 = 90;
const WAIT: Duration = Duration::from_secs(24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const TICK: Duration = Duration::from_secs(2);

struct Matter {
    name: &'static str,
    words: fn() -> Option<(String, String)>,
}

const MATTERS: [Matter; 3] = [
    Matter {
        name: "shut",
        words: shut,
    },
    Matter {
        name: "disk",
        words: disk,
    },
    Matter {
        name: "drive",
        words: drive,
    },
];

fn marked(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn shut() -> Option<(String, String)> {
    disks::read().iter().find(|disk| disk.shut)?;
    let body = "A disk turned read-only. Copy your files to another drive before you restart, then click to see it.";
    Some((
        t("Nothing can be saved on this computer", &[]),
        t(body, &[]),
    ))
}

fn disk() -> Option<(String, String)> {
    let disks = disks::read();
    let written = disks.iter().filter(|disk| !disk.shut);
    let fullest = written.max_by_key(|disk| disk.percent)?;
    if fullest.percent < FULL {
        return None;
    }
    let summary = match fullest.place {
        "/" => t("The disk is %d%% full", &[&fullest.percent]),
        place => t("%s is %d%% full", &[&place, &fullest.percent]),
    };
    let body = t(
        "%s is free. Click to see what can be cleared.",
        &[&fullest.room()],
    );
    Some((summary, body))
}

fn drive() -> Option<(String, String)> {
    let drives = drives::watched().unwrap_or_default();
    let failing = drives.iter().filter(|drive| !drive.healthy);
    let names: Vec<String> = failing.map(|drive| marked(&drive.label())).collect();
    if names.is_empty() {
        return None;
    }
    let body = t(
        "%s. Back up your files now, then click to see it.",
        &[&names.join(", ")],
    );
    Some((t("A drive says it's failing", &[]), body))
}

impl Matter {
    fn stamp(&self) -> PathBuf {
        let name = format!("told-{}", self.name);
        paths::runtime().join("doctor").join(name)
    }

    fn due(&self) -> Option<(String, String)> {
        let told = fs::read_to_string(self.stamp()).unwrap_or_default();
        match told == time::date(time::now()) {
            true => None,
            false => (self.words)(),
        }
    }

    fn tell(&self, bus: &Bus, summary: &str, body: &str) -> io::Result<()> {
        let stamp = self.stamp();
        if let Some(folder) = stamp.parent() {
            fs::create_dir_all(folder)?;
        }
        files::install(&stamp, time::date(time::now()).as_bytes(), 0o600)?;
        let notice = Notice::new(APP, summary, body)
            .urgency(Urgency::Critical)
            .action("default", &t("See it", &[]))
            .seconds(0);
        match Dunst::new(bus).ask(&notice, WAIT) {
            Ok(Answer::Clicked(_)) => run::detach("solanum-settings", &["open", "check"]),
            Ok(_) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&stamp);
                Err(error)
            }
        }
    }

    fn watch(&self, bus: &Bus, busy: &AtomicUsize) {
        loop {
            let told = self
                .due()
                .map(|(summary, body)| self.tell(bus, &summary, &body));
            if let Some(Err(error)) = told {
                let name = self.name;
                log::warn(format_args!("the notice about the {name} failed: {error}"));
            }
            busy.fetch_sub(1, Ordering::SeqCst);
            let next = Instant::now() + HOUR;
            while Instant::now() < next {
                if busy.load(Ordering::SeqCst) == 0 {
                    return;
                }
                thread::sleep(TICK);
            }
            busy.fetch_add(1, Ordering::SeqCst);
        }
    }
}

pub fn notice() -> ExitCode {
    let bus = match Bus::session() {
        Ok(bus) => bus,
        Err(error) => {
            log::error(format_args!("the session bus can't be reached: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let busy = AtomicUsize::new(MATTERS.len());
    thread::scope(|scope| {
        for matter in &MATTERS {
            scope.spawn(|| matter.watch(&bus, &busy));
        }
    });
    ExitCode::SUCCESS
}

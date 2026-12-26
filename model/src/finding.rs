use solanum_common::events::clean;
use solanum_common::status::Status;
use solanum_common::words::t;

const LONGEST: usize = 300;
const STATUSES: [(&str, Status); 4] = [
    ("pass", Status::Pass),
    ("warn", Status::Warn),
    ("fail", Status::Fail),
    ("skip", Status::NotRun),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Desktop,
    Storage,
    Network,
    Hardware,
    Packages,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Restart(String),
    RestartOwn(String),
    Space,
    Timers,
    Reinstall(String),
    Package(String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub words: String,
    pub does: Does,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub id: String,
    pub group: Group,
    pub status: Status,
    pub text: String,
    pub notes: Vec<String>,
    pub fix: String,
    pub offer: Option<Offer>,
    pub unread: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub pass: usize,
    pub warn: usize,
    pub fail: usize,
    pub skip: usize,
}

pub fn word(status: Status) -> &'static str {
    let found = STATUSES.iter().find(|(_, each)| *each == status);
    found.map_or("skip", |(word, _)| word)
}

pub fn status(word: &str) -> Option<Status> {
    let found = STATUSES.iter().find(|(each, _)| *each == word);
    found.map(|(_, status)| *status)
}

pub fn tidy(text: &str) -> String {
    let text = clean(text);
    let text = text.trim();
    if text.chars().count() <= LONGEST {
        return text.to_string();
    }
    let kept: String = text.chars().take(LONGEST - 1).collect();
    format!("{kept}…")
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Desktop,
        Group::Storage,
        Group::Network,
        Group::Hardware,
        Group::Packages,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Group::Desktop => "desktop",
            Group::Storage => "storage",
            Group::Network => "network",
            Group::Hardware => "hardware",
            Group::Packages => "packages",
        }
    }

    pub fn named(word: &str) -> Option<Group> {
        Group::ALL.into_iter().find(|group| group.word() == word)
    }

    pub fn label(self) -> String {
        match self {
            Group::Desktop => t("Desktop", &[]),
            Group::Storage => t("Storage", &[]),
            Group::Network => t("Network", &[]),
            Group::Hardware => t("Hardware", &[]),
            Group::Packages => t("Packages", &[]),
        }
    }

    fn found(self, id: &str, status: Status, text: &str) -> Finding {
        Finding {
            id: id.to_string(),
            group: self,
            status,
            text: tidy(text),
            notes: Vec::new(),
            fix: String::new(),
            offer: None,
            unread: false,
        }
    }

    pub fn pass(self, id: &str, text: &str) -> Finding {
        self.found(id, Status::Pass, text)
    }

    pub fn warn(self, id: &str, text: &str) -> Finding {
        self.found(id, Status::Warn, text)
    }

    pub fn fail(self, id: &str, text: &str) -> Finding {
        self.found(id, Status::Fail, text)
    }

    pub fn skip(self, id: &str, text: &str) -> Finding {
        self.found(id, Status::NotRun, text)
    }

    pub fn unsure(self, id: &str, what: &str, why: &str) -> Finding {
        self.warn(id, &t("Couldn't check %s: %s", &[&what, &why]))
    }
}

impl Finding {
    pub fn note(mut self, text: &str) -> Finding {
        let text = tidy(text);
        if !text.is_empty() {
            self.notes.push(text);
        }
        self
    }

    pub fn notes<T: AsRef<str>>(self, texts: &[T]) -> Finding {
        texts
            .iter()
            .fold(self, |finding, text| finding.note(text.as_ref()))
    }

    pub fn fix(mut self, text: &str) -> Finding {
        self.fix = tidy(text);
        self
    }

    pub fn offers(mut self, words: &str, does: Does) -> Finding {
        let words = tidy(words);
        self.offer = Some(Offer { words, does });
        self
    }

    pub fn unread(mut self) -> Finding {
        self.unread = true;
        self
    }

    pub fn wrong(&self) -> bool {
        matches!(self.status, Status::Warn | Status::Fail)
    }
}

impl Counts {
    pub fn of<'a>(findings: impl IntoIterator<Item = &'a Finding>) -> Counts {
        let mut counts = Counts::default();
        for finding in findings {
            match finding.status {
                Status::Pass => counts.pass += 1,
                Status::Warn => counts.warn += 1,
                Status::Fail => counts.fail += 1,
                _ => counts.skip += 1,
            }
        }
        counts
    }

    pub fn words(&self) -> String {
        let all = [
            (self.fail, t("%d failed", &[&self.fail])),
            (self.warn, t("%d to look at", &[&self.warn])),
            (self.pass, t("%d passed", &[&self.pass])),
            (self.skip, t("%d not checked", &[&self.skip])),
        ];
        let some = all.into_iter().filter(|(count, _)| *count > 0);
        some.map(|(_, words)| words).collect::<Vec<_>>().join(", ")
    }
}

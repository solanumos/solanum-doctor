use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use solanum_common::{fs as files, paths};

use crate::drives::{self, Drive};
use crate::finding::Group;
use crate::kernel::Kernel;
use crate::key::{self, Key};

pub const DRIVES: &str = "drives";
pub const KEY: &str = "key";
pub const KERNEL: &str = "kernel";
const MOST: u64 = 1 << 20;

type Told<T> = Option<Result<T, String>>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub drives: Told<Vec<Drive>>,
    pub key: Told<Key>,
    pub kernel: Told<Kernel>,
}

fn place(part: &str) -> PathBuf {
    paths::runtime().join("doctor").join(part)
}

fn keep<T: Serialize>(part: &str, told: &Told<T>) -> io::Result<()> {
    let Some(told) = told else {
        return Ok(());
    };
    fs::create_dir_all(place(""))?;
    files::install(&place(part), &serde_json::to_vec(told)?, 0o600)
}

fn written(part: &str, within: Duration) -> Option<SystemTime> {
    let written = fs::symlink_metadata(place(part)).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(written).ok()?;
    (age <= within).then_some(written)
}

fn kept<T: DeserializeOwned>(part: &str, within: Duration) -> Told<T> {
    written(part, within)?;
    serde_json::from_slice(&files::read(&place(part), MOST).ok()?).ok()
}

impl Read {
    pub fn parts(only: Option<Group>) -> Vec<&'static str> {
        let wanted = |group| only.is_none_or(|only| only == group);
        let mut parts = Vec::new();
        if wanted(Group::Storage) && drives::here() {
            parts.push(DRIVES);
        }
        if wanted(Group::Storage) && matches!(key::root(), Ok(key::Root::Locked(_))) {
            parts.push(KEY);
        }
        if wanted(Group::Hardware) {
            parts.push(KERNEL);
        }
        parts
    }

    pub fn has(&self, part: &str) -> bool {
        match part {
            DRIVES => self.drives.is_some(),
            KEY => self
                .key
                .as_ref()
                .is_some_and(|key| *key != Ok(Key::Missing)),
            _ => self.kernel.is_some(),
        }
    }

    pub fn keep(&self) -> io::Result<()> {
        keep(DRIVES, &self.drives)?;
        keep(KEY, &self.key)?;
        keep(KERNEL, &self.kernel)
    }

    pub fn kept(within: Duration) -> Read {
        Read {
            drives: kept(DRIVES, within),
            key: kept(KEY, within),
            kernel: kept(KERNEL, within),
        }
    }

    pub fn when(within: Duration) -> Option<SystemTime> {
        let parts = [DRIVES, KEY, KERNEL];
        parts.iter().filter_map(|part| written(part, within)).min()
    }
}

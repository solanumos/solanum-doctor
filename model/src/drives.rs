use std::collections::HashMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use solanum_common::bus::zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use solanum_common::bus::{Bus, Props};
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Finding, Group, tidy};
use crate::outside::{ran, why};
use crate::visit::Visit;

pub const WORD: &str = "drive";
const GROUP: Group = Group::Storage;
const TOOL: &str = "/usr/sbin/smartctl";
const LIMIT: u64 = 30;
const SERVICE: &str = "org.freedesktop.UDisks2";
const PATH: &str = "/org/freedesktop/UDisks2";
const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const ATA: &str = "org.freedesktop.UDisks2.Drive.Ata";
const NVME: &str = "org.freedesktop.UDisks2.NVMe.Controller";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const PARTITION: &str = "org.freedesktop.UDisks2.Partition";
const FATAL: [&str; 3] = ["spare", "degraded", "readonly"];

type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drive {
    pub name: String,
    pub model: String,
    pub healthy: bool,
}

pub fn here() -> bool {
    Path::new(TOOL).exists()
}

fn asked(args: &[&str]) -> Result<Value, String> {
    let output = ran(Limit::secs(LIMIT), TOOL, args)?;
    let found = serde_json::from_slice(&output.stdout).ok();
    found.ok_or_else(|| why("smartctl", &output))
}

fn verdict(name: &str) -> Option<Drive> {
    let found = asked(&["--json", "--info", "--health", name]).ok()?;
    Some(Drive {
        name: name.to_string(),
        model: tidy(found["model_name"].as_str().unwrap_or_default()),
        healthy: found["smart_status"]["passed"].as_bool()?,
    })
}

pub fn read() -> Result<Vec<Drive>, String> {
    let scan = asked(&["--json", "--scan"])?;
    let devices = scan["devices"].as_array().into_iter().flatten();
    let mut names: Vec<&str> = devices
        .filter_map(|device| device["name"].as_str())
        .filter(|name| name.starts_with("/dev/"))
        .collect();
    names.dedup();
    Ok(names.into_iter().filter_map(verdict).collect())
}

fn taken<T: TryFrom<OwnedValue>>(props: &Props, key: &str) -> Option<T> {
    let value = props.get(key)?.try_clone().ok()?;
    T::try_from(value).ok()
}

fn healthy(faces: &HashMap<String, Props>) -> Option<bool> {
    let fresh = |props: &Props| taken::<u64>(props, "SmartUpdated").is_some_and(|at| at > 0);
    if let Some(ata) = faces.get(ATA).filter(|props| fresh(props)) {
        return taken::<bool>(ata, "SmartFailing").map(|failing| !failing);
    }
    let nvme = faces.get(NVME).filter(|props| fresh(props))?;
    let warnings: Vec<String> = taken(nvme, "SmartCriticalWarning")?;
    Some(!warnings.iter().any(|word| FATAL.contains(&word.as_str())))
}

fn node(objects: &Objects, drive: &OwnedObjectPath) -> Option<String> {
    let whole = objects.values().find_map(|faces| {
        let block = faces
            .get(BLOCK)
            .filter(|_| !faces.contains_key(PARTITION))?;
        let of: ObjectPath = taken(block, "Drive")?;
        (of.as_str() == drive.as_str()).then_some(block)
    })?;
    let bytes: Vec<u8> = taken(whole, "PreferredDevice")?;
    let text = String::from_utf8(bytes).ok()?;
    Some(text.trim_end_matches('\0').to_string())
}

pub fn watched() -> io::Result<Vec<Drive>> {
    let objects: Objects = Bus::system()?.call(SERVICE, PATH, MANAGER, "GetManagedObjects", &())?;
    let mut drives = Vec::new();
    for (path, faces) in &objects {
        let Some(healthy) = healthy(faces) else {
            continue;
        };
        let model = faces.get(DRIVE).and_then(|props| taken(props, "Model"));
        let model = tidy(&model.unwrap_or_else(String::new));
        drives.push(Drive {
            name: node(&objects, path).unwrap_or_else(|| model.clone()),
            model,
            healthy,
        });
    }
    drives.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(drives)
}

impl Drive {
    pub fn label(&self) -> String {
        match self.model.is_empty() || self.model == self.name {
            true => self.name.clone(),
            false => format!("{} ({})", self.name, self.model),
        }
    }

    pub fn failing(&self) -> String {
        t("%s says it's failing", &[&self.label()])
    }

    fn finding(&self) -> Finding {
        let name = self.name.trim_start_matches("/dev/");
        let id: String = name
            .chars()
            .map(|letter| match letter.is_ascii_alphanumeric() {
                true => letter,
                false => '-',
            })
            .collect();
        let fix = "Back up your files now; sudo smartctl --all %s says why";
        GROUP
            .fail(&format!("{WORD}.{id}"), &self.failing())
            .fix(&t(fix, &[&self.name]))
    }
}

fn judged(drives: &[Drive]) -> Vec<Finding> {
    let failing: Vec<Finding> = drives
        .iter()
        .filter(|drive| !drive.healthy)
        .map(Drive::finding)
        .collect();
    if !failing.is_empty() {
        return failing;
    }
    let names: Vec<String> = drives.iter().map(Drive::label).collect();
    let words = match names.as_slice() {
        [] => {
            let words = t("No drive here says how healthy it is", &[]);
            return vec![GROUP.skip(WORD, &words)];
        }
        [name] => t("%s says it's healthy", &[name]),
        _ => t("The drives say they're healthy: %s", &[&names.join(", ")]),
    };
    vec![GROUP.pass(WORD, &words)]
}

fn failing(drives: &[Drive]) -> bool {
    drives.iter().any(|drive| !drive.healthy)
}

pub fn look(visit: &Visit) -> Vec<Finding> {
    let drives = watched().unwrap_or_default();
    match &visit.read.drives {
        Some(Ok(asked)) if failing(asked) || !failing(&drives) => return judged(asked),
        Some(Err(why)) if !failing(&drives) => {
            return vec![GROUP.unsure(WORD, &t("the drives", &[]), why)];
        }
        _ => {}
    }
    if failing(&drives) || (!here() && !drives.is_empty()) {
        return judged(&drives);
    }
    if here() {
        let words = "Asking the drives how healthy they are needs an administrator";
        return vec![GROUP.skip(WORD, &t(words, &[])).unread()];
    }
    let words = "The drives weren't asked how healthy they are: smartmontools isn't installed";
    vec![GROUP.skip(WORD, &t(words, &[]))]
}

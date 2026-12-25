use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::mounts;
use crate::outside::{ran, said};
use crate::visit::Visit;

pub const WORD: &str = "key";
const GROUP: Group = Group::Storage;
const TOOL: &str = "cryptsetup";
const TOKEN: &str = "systemd-recovery";
const POOLS: &str = "/sys/fs/btrfs";
const LIMIT: u64 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Root {
    Plain,
    Many,
    Locked(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    Made,
    Missing,
    TooOld,
}

fn locked(node: &Value, found: &mut Vec<String>) {
    for below in node["children"].as_array().into_iter().flatten() {
        if let (Some("crypt"), Some(path)) = (node["type"].as_str(), below["path"].as_str()) {
            found.push(path.to_string());
        }
        locked(below, found);
    }
}

fn pooled() -> bool {
    let asked = said(
        Limit::secs(LIMIT),
        "findmnt",
        &["--noheadings", "--output=UUID", "/"],
    );
    let uuid = asked.unwrap_or_default();
    let devices = fs::read_dir(Path::new(POOLS).join(uuid.trim()).join("devices"));
    !uuid.trim().is_empty() && devices.is_ok_and(|devices| devices.count() > 1)
}

pub fn root() -> Result<Root, String> {
    let source = mounts::at("/").map_or_else(String::new, |mount| mount.source);
    if !source.starts_with("/dev/") {
        return Ok(Root::Plain);
    }
    let args = ["--json", "--inverse", "--output=NAME,TYPE,PATH", &source];
    let text = said(Limit::secs(LIMIT), "lsblk", &args)?;
    let tree: Value = serde_json::from_str(&text).unwrap_or_default();
    let mut found = Vec::new();
    for device in tree["blockdevices"].as_array().into_iter().flatten() {
        locked(device, &mut found);
    }
    found.sort();
    found.dedup();
    Ok(match (found.pop(), found.is_empty()) {
        (None, _) => Root::Plain,
        (Some(device), true) if !pooled() => Root::Locked(device),
        _ => Root::Many,
    })
}

pub fn read() -> Result<Key, String> {
    let Root::Locked(device) = root()? else {
        return Err(t("/ isn't on one encrypted disk", &[]));
    };
    let old = ["isLuks", "--type", "luks1", &device];
    if ran(Limit::secs(LIMIT), TOOL, &old)?.ok() {
        return Ok(Key::TooOld);
    }
    let args = ["luksDump", "--dump-json-metadata", &device];
    let text = said(Limit::secs(LIMIT), TOOL, &args)?;
    let header: Value = serde_json::from_str(&text)
        .map_err(|error| t("%s's header can't be read: %s", &[&device, &error]))?;
    let opens = |token: &Value| {
        let slots = token["keyslots"].as_array();
        token["type"] == TOKEN && slots.is_some_and(|slots| !slots.is_empty())
    };
    let tokens = header["tokens"].as_object().into_iter().flatten();
    Ok(match tokens.into_iter().any(|(_, token)| opens(token)) {
        true => Key::Made,
        false => Key::Missing,
    })
}

pub fn look(visit: &Visit) -> Vec<Finding> {
    let device = match root() {
        Ok(Root::Plain) => return Vec::new(),
        Ok(Root::Many) => {
            let words = "/ is on more than one disk, so its recovery keys weren't looked for";
            return vec![GROUP.skip(WORD, &t(words, &[]))];
        }
        Ok(Root::Locked(device)) => device,
        Err(why) => return vec![GROUP.unsure(WORD, &t("the recovery key", &[]), &why)],
    };
    vec![match &visit.read.key {
        None => GROUP
            .skip(
                WORD,
                &t(
                    "Seeing whether the disk has a recovery key needs an administrator",
                    &[],
                ),
            )
            .unread(),
        Some(Err(why)) => GROUP.unsure(WORD, &t("the recovery key", &[]), why),
        Some(Ok(Key::Made)) => GROUP.pass(WORD, &t("The disk has a recovery key", &[])),
        Some(Ok(Key::TooOld)) => GROUP.skip(
            WORD,
            &t("%s is LUKS1, which can't hold a recovery key", &[&device]),
        ),
        Some(Ok(Key::Missing)) => GROUP
            .warn(WORD, &t("This disk has no recovery key", &[]))
            .fix(&t(
                "sudo systemd-cryptenroll --recovery-key %s makes one and shows it once, so write it down",
                &[&device],
            )),
    }]
}

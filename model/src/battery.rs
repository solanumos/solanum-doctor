use std::io;

use solanum_common::bus::Bus;
use solanum_common::bus::upower::{Battery, Upower};
use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::visit::Visit;

pub const WORD: &str = "battery";
const GROUP: Group = Group::Hardware;
const WORN: f64 = 70.0;

fn read() -> io::Result<Vec<Battery>> {
    Upower::new(&Bus::system()?).batteries()
}

fn finding(battery: &Battery) -> Option<Finding> {
    let health = battery.health?;
    let name = battery.path.rsplit('/').next().unwrap_or_default();
    let name = name.strip_prefix("battery_").unwrap_or(name);
    let id = format!("{WORD}.{name}");
    let words = t(
        "Battery %s holds %d%% of what it did when new",
        &[&name, &health.round()],
    );
    Some(match health < WORN {
        true => {
            let fix = "Nothing needs doing yet; a new battery brings the hours back";
            GROUP.warn(&id, &words).fix(&t(fix, &[]))
        }
        false => GROUP.pass(&id, &words),
    })
}

pub fn look(_: &Visit) -> Vec<Finding> {
    let batteries = match read() {
        Ok(batteries) => batteries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let words = "UPower isn't here to say how the battery is";
            return vec![GROUP.skip(WORD, &t(words, &[]))];
        }
        Err(error) => {
            let what = t("the battery", &[]);
            return vec![GROUP.unsure(WORD, &what, &error.to_string())];
        }
    };
    let found: Vec<Finding> = batteries.iter().filter_map(finding).collect();
    match (found.is_empty(), batteries.is_empty()) {
        (false, _) => found,
        (true, true) => vec![GROUP.skip(WORD, &t("This computer has no battery", &[]))],
        (true, false) => {
            let words = "The battery doesn't say how much it held when new";
            vec![GROUP.skip(WORD, &t(words, &[]))]
        }
    }
}

use std::path::{Path, PathBuf};

use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::sysfs;
use crate::visit::Visit;

pub const WORD: &str = "heat";
const GROUP: Group = Group::Hardware;
const ZONES: &str = "/sys/class/thermal";
const NEAR: i64 = 5;
const USUAL: i64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Zone {
    now: i64,
    most: i64,
}

fn degrees(path: &Path) -> Option<i64> {
    let milli: i64 = sysfs::text(path).parse().ok()?;
    (milli > 0).then_some(milli / 1000)
}

fn critical(zone: &Path) -> Option<i64> {
    let points = sysfs::named(zone, "trip_point_", "_type");
    points
        .iter()
        .filter(|point| sysfs::text(point) == "critical")
        .find_map(|point| {
            let limit = point.to_string_lossy().replace("_type", "_temp");
            degrees(Path::new(&limit))
        })
}

fn hottest() -> Option<Zone> {
    let zones = sysfs::named(Path::new(ZONES), "thermal_zone", "");
    let read = |zone: &PathBuf| {
        Some(Zone {
            now: degrees(&zone.join("temp"))?,
            most: critical(zone).unwrap_or(USUAL),
        })
    };
    zones
        .iter()
        .filter_map(read)
        .min_by_key(|zone| zone.most - zone.now)
}

fn found() -> Finding {
    let Some(zone) = hottest() else {
        return GROUP.skip(WORD, &t("This computer reports no temperatures", &[]));
    };
    if zone.most - zone.now > NEAR {
        let words = t("The hottest part is at %d °C, which is fine", &[&zone.now]);
        return GROUP.pass(WORD, &words);
    }
    let words = t(
        "The hottest part is at %d °C, close to the %d °C where the computer turns itself off",
        &[&zone.now, &zone.most],
    );
    let fix = "Give the vents air, and clean the fans";
    GROUP.warn(WORD, &words).fix(&t(fix, &[]))
}

pub fn look(_: &Visit) -> Vec<Finding> {
    vec![found()]
}

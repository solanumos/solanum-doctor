use std::ffi::CString;

use solanum_common::words::t;

use crate::finding::{Does, Finding, Group};
use crate::mounts;
use crate::visit::Visit;

pub const WORD: &str = "disk";
pub const FULL: u64 = 85;
const GROUP: Group = Group::Storage;
const FAILED: u64 = 95;
const PLACES: [&str; 2] = ["/", "/home"];
const POINT: &str = "/@snapshots/";
const MEGABYTE: u64 = 1_000_000;
const GIGABYTE: u64 = 1000 * MEGABYTE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disk {
    pub place: &'static str,
    pub percent: u64,
    pub free: u64,
    pub shut: bool,
}

fn point(place: &str) -> bool {
    mounts::at(place).is_some_and(|mount| mount.root.starts_with(POINT))
}

fn measured(place: &'static str) -> Option<Disk> {
    let path = CString::new(place).ok()?;
    let mut disk: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut disk) } != 0 {
        return None;
    }
    let used = disk.f_blocks.saturating_sub(disk.f_bfree);
    let room = used + disk.f_bavail;
    (room > 0).then(|| Disk {
        place,
        percent: (used * 100).div_ceil(room),
        free: disk.f_bavail * disk.f_frsize,
        shut: disk.f_flag & libc::ST_RDONLY != 0 && !point(place),
    })
}

pub fn read() -> Vec<Disk> {
    let mut seen = Vec::new();
    let apart = |place: &&str| {
        let source = mounts::at(place).map(|mount| mount.source);
        let fresh = source.is_some_and(|source| {
            let fresh = !seen.contains(&source);
            seen.push(source);
            fresh
        });
        fresh || *place == PLACES[0]
    };
    let places = PLACES.into_iter().filter(apart);
    places.filter_map(measured).collect()
}

impl Disk {
    pub fn room(&self) -> String {
        match self.free {
            0..GIGABYTE => format!("{} MB", self.free / MEGABYTE),
            _ => format!("{} GB", self.free / GIGABYTE),
        }
    }

    pub fn words(&self) -> String {
        t(
            "%s is %d%% full, with %s free",
            &[&self.place, &self.percent, &self.room()],
        )
    }

    fn id(&self) -> String {
        match self.place.trim_matches('/') {
            "" => WORD.to_string(),
            name => format!("{WORD}.{name}"),
        }
    }
}

pub fn look(_: &Visit) -> Vec<Finding> {
    let disks = read();
    if disks.is_empty() {
        let why = t("the system doesn't say how full they are", &[]);
        return vec![GROUP.unsure(WORD, &t("the disks", &[]), &why)];
    }
    let mut offered = false;
    let mut found = Vec::new();
    for disk in disks {
        let (id, words) = (disk.id(), disk.words());
        if disk.shut {
            let words = t(
                "Nothing can be saved: %s has turned read-only",
                &[&disk.place],
            );
            let fix = "Copy your files to another drive now, before you restart";
            found.push(GROUP.fail(&id, &words).fix(&t(fix, &[])));
            continue;
        }
        let finding = match disk.percent {
            0..FULL => {
                found.push(GROUP.pass(&id, &words));
                continue;
            }
            FULL..FAILED => GROUP.warn(&id, &words),
            _ => GROUP.fail(&id, &words),
        };
        let clear = "Clear the package cache, and trim old restore points and old logs";
        let finding = finding.fix(&t(clear, &[]));
        found.push(match offered {
            true => finding,
            false => finding.offers(
                &t("Delete old restore points, logs and caches", &[]),
                Does::Space,
            ),
        });
        offered = true;
    }
    found
}

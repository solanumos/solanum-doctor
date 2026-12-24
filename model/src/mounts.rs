use std::fs;

const MOUNTS: &str = "/proc/self/mountinfo";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub root: String,
    pub kind: String,
    pub source: String,
}

fn read(line: &str, target: &str) -> Option<Mount> {
    let (place, origin) = line.split_once(" - ")?;
    let mut place = place.split(' ').skip(3);
    let root = place.next()?;
    if place.next()? != target {
        return None;
    }
    let mut origin = origin.split(' ');
    Some(Mount {
        root: root.to_string(),
        kind: origin.next()?.to_string(),
        source: origin.next()?.to_string(),
    })
}

pub fn at(target: &str) -> Option<Mount> {
    let text = fs::read_to_string(MOUNTS).ok()?;
    text.lines().rev().find_map(|line| read(line, target))
}

use std::time::{SystemTime, UNIX_EPOCH};

use solanum_common::words::t;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const DAY: i64 = 24 * 60 * 60;

pub fn seconds(at: SystemTime) -> i64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

pub fn now() -> i64 {
    seconds(SystemTime::now())
}

fn local(at: i64) -> libc::tm {
    let time: libc::time_t = at;
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&time, &mut parts) };
    parts
}

fn number(text: &str, least: i32, most: i32) -> Option<i32> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let number = digits.then(|| text.parse().ok())??;
    (least..=most).contains(&number).then_some(number)
}

pub fn parse(text: &str) -> Option<i64> {
    let (day, clock) = text.trim().split_once(['T', ' '])?;
    let (mut day, mut clock) = (day.split('-'), clock.split(':'));
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    parts.tm_year = number(day.next()?, 1970, 9999)? - 1900;
    parts.tm_mon = number(day.next()?, 1, 12)? - 1;
    parts.tm_mday = number(day.next()?, 1, 31)?;
    parts.tm_hour = number(clock.next()?, 0, 23)?;
    parts.tm_min = number(clock.next()?, 0, 59)?;
    parts.tm_sec = number(clock.next()?, 0, 60)?;
    parts.tm_isdst = -1;
    let seconds = unsafe { libc::mktime(&mut parts) };
    (seconds != -1).then_some(seconds)
}

pub fn date(at: i64) -> String {
    let parts = local(at);
    let month = usize::try_from(parts.tm_mon).unwrap_or(0).min(11);
    let month = t(MONTHS[month], &[]);
    format!("{} {month} {}", parts.tm_mday, parts.tm_year + 1900)
}

pub fn clock(at: i64) -> String {
    let parts = local(at);
    format!("{:02}:{:02}", parts.tm_hour, parts.tm_min)
}

pub fn when(at: i64) -> String {
    t("%s at %s", &[&date(at), &clock(at)])
}

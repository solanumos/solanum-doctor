use serde::{Deserialize, Serialize};
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::finding::{Finding, Group, tidy};
use crate::outside::{ran, said, why};
use crate::visit::Visit;

pub const FIRMWARE: &str = "firmware";
pub const MACHINE: &str = "machine";
const GROUP: Group = Group::Hardware;
const TOOL: &str = "journalctl";
const LOG: [&str; 5] = ["--dmesg", "--boot", "--no-pager", "--quiet", "--output=cat"];
const HARDWARE: &str = "--grep=hardware error";
const LIMIT: u64 = 60;
const MOST: usize = 32 << 20;
const SHOWN: usize = 3;
const NOTHING: i32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub count: usize,
    pub first: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kernel {
    pub machine: Lines,
    pub firmware: Lines,
    pub others: usize,
}

impl Lines {
    fn of(lines: &[&str]) -> Lines {
        Lines {
            count: lines.len(),
            first: lines.iter().take(SHOWN).map(|line| tidy(line)).collect(),
        }
    }
}

fn filled(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

fn machine() -> Result<Lines, String> {
    let mut args = LOG.to_vec();
    args.extend(["--case-sensitive=no", HARDWARE]);
    let output = ran(Limit::secs(LIMIT).most(MOST), TOOL, &args)?;
    let text = output.text();
    let lines = filled(&text);
    let none = output.code == Some(NOTHING) && lines.is_empty() && output.stderr.is_empty();
    match output.ok() || none {
        true => Ok(Lines::of(&lines)),
        false => Err(why(TOOL, &output)),
    }
}

fn log(with: &str) -> Result<String, String> {
    let mut args = LOG.to_vec();
    args.push(with);
    said(Limit::secs(LIMIT).most(MOST), TOOL, &args)
}

pub fn read() -> Result<Kernel, String> {
    if log("--lines=1")?.trim().is_empty() {
        return Err(t("the journal holds nothing of the kernel's", &[]));
    }
    let text = log("--priority=err")?;
    let mut lines = filled(&text);
    lines.sort_unstable();
    lines.dedup();
    let firmware = |line: &&str| line.to_lowercase().contains("firmware");
    let (firmware, others): (Vec<&str>, Vec<&str>) = lines.into_iter().partition(firmware);
    Ok(Kernel {
        machine: machine()?,
        firmware: Lines::of(&firmware),
        others: others.len(),
    })
}

fn judged(visit: &Visit, word: &str, judge: impl Fn(&Kernel) -> Finding) -> Vec<Finding> {
    let what = match word {
        FIRMWARE => t("for firmware errors", &[]),
        _ => t("for hardware errors", &[]),
    };
    vec![match &visit.read.kernel {
        None => GROUP
            .skip(
                word,
                &t(
                    "Looking %s in the kernel's log needs an administrator",
                    &[&what],
                ),
            )
            .unread(),
        Some(Err(why)) => GROUP.unsure(word, &what, why),
        Some(Ok(kernel)) => judge(kernel),
    }]
}

pub fn look_machine(visit: &Visit) -> Vec<Finding> {
    judged(visit, MACHINE, |kernel| {
        let found = &kernel.machine;
        if found.count == 0 {
            let words = "The processor and the memory raised no hardware errors since the start";
            return GROUP.pass(MACHINE, &t(words, &[]));
        }
        let words = t("Hardware errors since the start: %d", &[&found.count]);
        let fix = "Errors that come back point at the processor, the memory or their cooling; solanum-telemetry report packs the log to send";
        GROUP
            .warn(MACHINE, &words)
            .notes(&found.first)
            .fix(&t(fix, &[]))
    })
}

pub fn look_firmware(visit: &Visit) -> Vec<Finding> {
    judged(visit, FIRMWARE, |kernel| {
        let found = &kernel.firmware;
        if found.count == 0 {
            let words = t(
                "No firmware errors since the start, and %d other kernel errors",
                &[&kernel.others],
            );
            return GROUP.pass(FIRMWARE, &words);
        }
        let words = t(
            "Firmware or driver errors since the start: %d",
            &[&found.count],
        );
        let fix = "solanum-telemetry report packs the log to send";
        GROUP
            .warn(FIRMWARE, &words)
            .notes(&found.first)
            .fix(&t(fix, &[]))
    })
}

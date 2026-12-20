use std::path::Path;

use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::sysfs;
use crate::visit::Visit;

pub const WORD: &str = "memory";
const GROUP: Group = Group::Hardware;
const CONTROLLERS: &str = "/sys/devices/system/edac/mc";

fn counted(file: &str) -> Option<u64> {
    let controllers = sysfs::named(Path::new(CONTROLLERS), "mc", "");
    let counts = controllers
        .iter()
        .filter_map(|controller| sysfs::text(&controller.join(file)).parse::<u64>().ok());
    counts.reduce(|total, count| total.saturating_add(count))
}

fn times(count: u64) -> String {
    match count {
        1 => t("once", &[]),
        _ => t("%d times", &[&count]),
    }
}

fn found() -> Finding {
    let Some(corrected) = counted("ce_count") else {
        let words = "This memory doesn't report its errors, so only the kernel's log can tell";
        return GROUP.skip(WORD, &t(words, &[]));
    };
    let lost = counted("ue_count").unwrap_or(0);
    if lost > 0 {
        let words = t("The memory lost data %s since the start", &[&times(lost)]);
        let fix = "Test it with memtest86+ from a USB stick, and replace the module it names";
        return GROUP.fail(WORD, &words).fix(&t(fix, &[]));
    }
    if corrected > 0 {
        let words = t(
            "The memory corrected itself %s since the start",
            &[&times(corrected)],
        );
        let fix = "Nothing needs doing yet; a module that keeps doing this is wearing out";
        return GROUP.warn(WORD, &words).fix(&t(fix, &[]));
    }
    GROUP.pass(
        WORD,
        &t("The memory reports no errors since the start", &[]),
    )
}

pub fn look(_: &Visit) -> Vec<Finding> {
    vec![found()]
}

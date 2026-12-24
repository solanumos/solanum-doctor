mod read;
mod reinstall;
mod restart;
mod space;
mod timers;
mod work;

use std::process::ExitCode;
use std::time::Duration;

use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

const READING: Duration = Duration::from_secs(10 * 60);
const UNIT: &str = r"[A-Za-z0-9:_.\\@-]{1,200}\.(service|socket|timer|path|mount|automount|swap)";
const PACKAGE: &str = "solanum(-[a-z0-9]+)*";
const MOST: usize = 20;

fn main() -> ExitCode {
    words::start("solanum-doctor");
    Helper::new("doctor")
        .verb("read", "drives|key|kernel", read::read)
        .takes(1..=3)
        .within(READING)
        .kept()
        .describe(
            &t(
                "Read the drives' health, the disk's key slots and the kernel's log",
                &[],
            ),
            &t(
                "Reading the drives' health, the disk's key slots and the kernel's log needs an administrator",
                &[],
            ),
        )
        .verb("restart", UNIT, restart::restart)
        .takes(1..=MOST)
        .action("fix")
        .describe(
            &t("Mend what the check found", &[]),
            &t("Mending what the check found needs an administrator", &[]),
        )
        .verb("space", "", space::free)
        .action("fix")
        .verb("timers", "", timers::start)
        .action("fix")
        .verb("reinstall", PACKAGE, reinstall::reinstall)
        .takes(1..=MOST)
        .action("fix")
        .serve()
}

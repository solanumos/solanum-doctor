mod read;
mod work;

use std::process::ExitCode;
use std::time::Duration;

use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

const READING: Duration = Duration::from_secs(10 * 60);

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
        .serve()
}

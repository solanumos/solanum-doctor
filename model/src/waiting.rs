use solanum_common::apt::Run;
use solanum_common::words::t;

use crate::finding::{Finding, Group};
use crate::outside::there;
use crate::visit::Visit;

pub const WORD: &str = "waiting";
const GROUP: Group = Group::Packages;
const TOOL: &str = "solanum-updates";

fn found() -> Finding {
    let plan = match Run::new().upgrade().simulate() {
        Ok(plan) => plan,
        Err(error) => {
            let what = t("for updates", &[]);
            return GROUP.unsure(WORD, &what, &error.to_string());
        }
    };
    let words = match plan.upgrade.len() + plan.install.len() {
        0 => return GROUP.pass(WORD, &t("The packages are up to date", &[])),
        1 => t("1 package update is waiting", &[]),
        many => t("%d package updates are waiting", &[&many]),
    };
    let fix = match there(TOOL) {
        true => "Updates in Settings installs them, and so does solanum-updates run",
        false => "sudo apt full-upgrade installs them",
    };
    GROUP.warn(WORD, &words).fix(&t(fix, &[]))
}

pub fn look(_: &Visit) -> Vec<Finding> {
    vec![found()]
}

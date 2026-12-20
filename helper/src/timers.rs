use doctor_model::points;
use solanum_common::events::Kind;
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::work::{self, Done, say, systemctl};

const LIMIT: u64 = 60;

pub fn start(_: &Call) -> Done {
    if !points::set_up() {
        let words = "Restore points aren't set up: solanum-restore setup sets them up";
        return Err(t(words, &[]).into());
    }
    if points::off() {
        let words = "Restore points are turned off: solanum-restore on turns them back on";
        return Err(t(words, &[]).into());
    }
    if points::resting()?.is_empty() {
        return Err(t("The restore point timers are running already", &[]).into());
    }
    let _held = work::hold()?;
    let mut args = vec!["enable", "--now"];
    args.extend(points::TIMERS);
    systemctl(LIMIT, &args)?;
    let resting = points::resting()?;
    if !resting.is_empty() {
        let names = resting.join(", ");
        return Err(t("Still not running: %s", &[&names]).into());
    }
    say(
        Kind::Ok,
        &t("The restore point timers are running again", &[]),
    );
    Ok(())
}

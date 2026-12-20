use std::thread;
use std::time::Duration;

use doctor_model::systemd::Unit;
use doctor_model::{services, systemd};
use solanum_common::events::{self, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::work::{self, Done, say, systemctl, told};

const LIMIT: u64 = 120;
const FORGETTING: u64 = 20;
const SETTLING: Duration = Duration::from_secs(1);

fn refused(name: &str, failed: &[String], units: &[Unit]) -> Option<String> {
    let unit = units.iter().find(|unit| unit.name() == name);
    match unit.filter(|_| failed.iter().any(|each| each == name)) {
        Some(unit) => services::left_alone(unit),
        None => Some(t("%s hasn't failed, so it's left alone", &[&name])),
    }
}

fn restarted(name: &str) -> Result<(), String> {
    say(Kind::Busy, &t("Restarting %s", &[&name]));
    let _ = systemctl(FORGETTING, &["reset-failed", "--", name]);
    systemctl(LIMIT, &["restart", "--", name])
        .map_err(|why| t("%s didn't start again: %s", &[&name, &why]))?;
    thread::sleep(SETTLING);
    match systemd::failed(false)?.iter().any(|each| each == name) {
        true => Err(t(
            "%s failed again at once: sudo journalctl -b -u %s says why",
            &[&name, &name],
        )),
        false => Ok(()),
    }
}

pub fn restart(call: &Call) -> Done {
    let _held = work::hold()?;
    let failed = systemd::failed(false)?;
    let units = services::read(false, &call.args)?;
    let mut whole = true;
    for name in &call.args {
        if events::stopped() {
            say(Kind::Skip, &t("Stopped, so the rest is left as it is", &[]));
            return Err(told());
        }
        let done = match refused(name, &failed, &units) {
            Some(why) => Err(why),
            None => restarted(name),
        };
        match done {
            Ok(()) => say(Kind::Ok, &t("%s started again", &[name])),
            Err(why) => {
                whole = false;
                say(Kind::Fail, &why);
            }
        }
    }
    if whole { Ok(()) } else { Err(told()) }
}

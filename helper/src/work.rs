use std::error::Error;

use doctor_model::outside::said;
use doctor_model::points;
use solanum_common::events::{self, Ending, Event, Kind};
use solanum_common::lock::{self, Held};
use solanum_common::privilege::FAILED;
use solanum_common::run::Limit;
use solanum_common::words::t;

pub type Done = Result<(), Box<dyn Error>>;

pub fn say(kind: Kind, text: &str) {
    events::send(&Event::new(kind, text));
}

pub fn told() -> Box<dyn Error> {
    Box::new(Ending {
        code: Some(FAILED),
        ..Ending::default()
    })
}

pub fn hold() -> Result<Held, String> {
    let held = lock::changing("solanum-doctor").map_err(|busy| busy.to_string())?;
    match points::went_back() {
        true => Err(t(
            "You went back to an earlier restore point, so nothing is mended until you restart",
            &[],
        )),
        false => Ok(held),
    }
}

pub fn systemctl(seconds: u64, args: &[&str]) -> Result<(), String> {
    said(Limit::secs(seconds), "systemctl", args).map(drop)
}

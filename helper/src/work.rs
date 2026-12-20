use std::error::Error;

use solanum_common::events::{self, Event, Kind};

pub type Done = Result<(), Box<dyn Error>>;

pub fn say(kind: Kind, text: &str) {
    events::send(&Event::new(kind, text));
}

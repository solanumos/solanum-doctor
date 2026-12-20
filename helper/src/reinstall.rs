use std::time::Duration;

use doctor_model::files::{self, Package};
use solanum_common::apt::Run;
use solanum_common::events::{self, Event, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::work::{self, Done, say, told};

const LIMIT: Duration = Duration::from_secs(60 * 60);

fn damaged(name: &str, installed: &[Package]) -> Result<bool, String> {
    let package = installed.iter().find(|package| package.name == name);
    let package =
        package.ok_or_else(|| t("%s isn't installed, so it can't be reinstalled", &[&name]))?;
    Ok(!package.whole || !files::compared(&[name])?.none())
}

fn early(event: &Event) -> bool {
    event.kind == Kind::Ok || (event.kind == Kind::Progress && event.done == event.total)
}

pub fn reinstall(call: &Call) -> Done {
    let _held = work::hold()?;
    let before = files::installed()?;
    for name in &call.args {
        if !damaged(name, &before)? {
            return Err(t("%s is as it was installed, so it's left alone", &[name]).into());
        }
    }
    let names: Vec<&str> = call.args.iter().map(String::as_str).collect();
    let heard = |event: Event| {
        if !early(&event) {
            events::send(&event);
        }
    };
    let done = Run::new().reinstall(&names).within(LIMIT);
    done.run(heard, events::stopped).map_err(Box::new)?;
    let after = files::installed()?;
    let mut whole = true;
    for name in &call.args {
        if damaged(name, &after)? {
            whole = false;
            let words = "apt has no copy of %s as it's installed, so its files are as they were. solanum-updates run brings the newest one";
            say(Kind::Fail, &t(words, &[name]));
        } else {
            say(Kind::Ok, &t("%s is as it was installed again", &[name]));
        }
    }
    if whole { Ok(()) } else { Err(told()) }
}

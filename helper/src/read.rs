use doctor_model::read::{DRIVES, KEY, Read};
use doctor_model::{drives, kernel, key};
use solanum_common::events::Kind;
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::work::{Done, say};

pub fn read(call: &Call) -> Done {
    let mut read = Read::default();
    for part in &call.args {
        match part.as_str() {
            DRIVES => {
                say(
                    Kind::Busy,
                    &t("Asking the drives how healthy they are", &[]),
                );
                read.drives = Some(drives::read());
            }
            KEY => {
                say(Kind::Busy, &t("Looking for the disk's recovery key", &[]));
                read.key = Some(key::read());
            }
            _ => {
                say(Kind::Busy, &t("Reading the kernel's log", &[]));
                read.kernel = Some(kernel::read());
            }
        }
    }
    say(Kind::Text, &serde_json::to_string(&read)?);
    say(Kind::Done, "");
    Ok(())
}

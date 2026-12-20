use std::sync::OnceLock;

use crate::read::Read;
use crate::session::Session;

#[derive(Debug, Default)]
pub struct Visit {
    pub root: bool,
    pub read: Read,
    session: OnceLock<Result<Session, String>>,
}

impl Visit {
    pub fn new(read: Read) -> Visit {
        Visit {
            root: unsafe { libc::geteuid() } == 0,
            read,
            ..Visit::default()
        }
    }

    pub fn session(&self) -> Result<Session, String> {
        self.session.get_or_init(Session::read).clone()
    }
}

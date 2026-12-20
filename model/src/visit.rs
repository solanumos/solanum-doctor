use std::sync::OnceLock;

use crate::session::Session;

#[derive(Debug, Default)]
pub struct Visit {
    pub root: bool,
    session: OnceLock<Result<Session, String>>,
}

impl Visit {
    pub fn new() -> Visit {
        Visit {
            root: unsafe { libc::geteuid() } == 0,
            ..Visit::default()
        }
    }

    pub fn session(&self) -> Result<Session, String> {
        self.session.get_or_init(Session::read).clone()
    }
}

use std::env;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

const POINTER: &str = "See \"systemctl ";

pub fn runs(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

pub fn there(program: &str) -> bool {
    let folders = env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    env::split_paths(&folders).any(|folder| runs(&folder.join(program)))
}

pub fn why(program: &str, output: &Output) -> String {
    let errors = output.errors();
    let telling = |line: &&str| !line.is_empty() && !line.starts_with(POINTER);
    let last = errors.lines().map(str::trim).rfind(telling);
    match (last, output.code) {
        _ if output.timed_out => t("%s took too long", &[&program]),
        _ if output.cut_short => t("%s printed more than can be read", &[&program]),
        (Some(last), _) => last.to_string(),
        (None, Some(code)) => t("%s ended with code %d", &[&program, &code]),
        (None, None) => t("%s was stopped", &[&program]),
    }
}

pub fn ran(limit: Limit, program: &str, args: &[&str]) -> Result<Output, String> {
    limit
        .english()
        .capture(program, args)
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => t("%s isn't installed", &[&program]),
            _ => t("%s can't start: %s", &[&program, &error]),
        })
}

pub fn said(limit: Limit, program: &str, args: &[&str]) -> Result<String, String> {
    let output = ran(limit, program, args)?;
    match output.ok() {
        true => Ok(output.text()),
        false => Err(why(program, &output)),
    }
}

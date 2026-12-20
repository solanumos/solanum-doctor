use std::collections::HashMap;

use solanum_common::run::Limit;

use crate::outside::said;

const LIMIT: u64 = 20;
const MOST: usize = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit(HashMap<String, String>);

impl Unit {
    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }

    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key) == value
    }

    pub fn name(&self) -> &str {
        self.get("Id")
    }

    fn read(block: &str) -> Unit {
        let pairs = block.lines().filter_map(|line| line.split_once('='));
        Unit(
            pairs
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }
}

pub fn ask(mine: bool, args: &[&str]) -> Result<String, String> {
    let mut all = vec!["--no-pager"];
    if mine {
        all.push("--user");
    }
    all.extend_from_slice(args);
    said(Limit::secs(LIMIT).most(MOST), "systemctl", &all)
}

pub fn show(mine: bool, keys: &[&str], units: &[String]) -> Result<Vec<Unit>, String> {
    if units.is_empty() {
        return Ok(Vec::new());
    }
    let keys = format!("--property=Id,{}", keys.join(","));
    let mut args = vec!["show", keys.as_str(), "--"];
    args.extend(units.iter().map(String::as_str));
    let text = ask(mine, &args)?;
    let blocks = text.split("\n\n").map(Unit::read);
    Ok(blocks.filter(|unit| !unit.name().is_empty()).collect())
}

pub fn failed(mine: bool) -> Result<Vec<String>, String> {
    let text = ask(mine, &["--failed", "--plain", "--no-legend"])?;
    let names = text
        .lines()
        .filter_map(|line| line.split_whitespace().next());
    Ok(names.map(String::from).collect())
}

pub fn plain(name: &str) -> &str {
    name.strip_suffix(".service").unwrap_or(name)
}

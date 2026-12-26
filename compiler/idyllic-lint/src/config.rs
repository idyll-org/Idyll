//! Which rules are on, and how loud: a package's `[lint]` table.
//!
//! ```toml
//! [lint]
//! allow = ["ctor-prefix"]
//! deny = ["guards"]
//! ```
//!
//! A rule is a warning unless the table says otherwise. `allow` turns it
//! off; `deny` makes its warnings errors (a hint stays a hint: a single
//! `if` is advice). A workspace's table is its members', and a member's own
//! table names what it changes.

use crate::rules;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Off.
    Allow,
    /// On, as the rule says: a warning, or a hint.
    Warn,
    /// On, its warnings errors.
    Deny,
}

/// Each rule's level, where it is not [`Level::Warn`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    levels: BTreeMap<String, Level>,
}

impl Config {
    /// The level of the rule called `name`.
    pub fn level(&self, name: &str) -> Level {
        self.levels.get(name).copied().unwrap_or(Level::Warn)
    }

    /// Set the level of the rules `names` names. Names no rule has are
    /// returned, and set nothing.
    pub fn set<'n>(&mut self, names: impl IntoIterator<Item = &'n str>, level: Level) -> Vec<String> {
        let mut unknown = Vec::new();
        for name in names {
            if rules::rule(name).is_some() {
                self.levels.insert(name.to_string(), level);
            } else {
                unknown.push(name.to_string());
            }
        }
        unknown
    }

    /// The table's `allow` and `deny`, on top of this: what a member's table
    /// does to its workspace's. A rule in both is denied. Names no rule has
    /// are returned.
    pub fn with(mut self, allow: &[String], deny: &[String]) -> (Config, Vec<String>) {
        let mut unknown = self.set(allow.iter().map(String::as_str), Level::Allow);
        unknown.extend(self.set(deny.iter().map(String::as_str), Level::Deny));
        (self, unknown)
    }
}

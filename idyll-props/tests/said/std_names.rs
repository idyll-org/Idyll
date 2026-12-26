//! What a program is given without writing it: the prelude's names, and each
//! public name and instance of each module of Std, with its type. A change to
//! one is a change to what every program is written against, so it shows here.

use crate::{snapshot, unplaced, OPTIONS};
use idyllic::pipeline::{self, Declaration};
use idyllic::stdlib;
use idyllic_typecheck::DeclKind;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const SNAPSHOT: &str = "std";

/// `name` as it is declared, with its type.
fn line(name: &str, d: &Declaration) -> String {
    let kind = match d.kind {
        DeclKind::Value => "",
        DeclKind::Constructor => "constructor ",
        DeclKind::Type => "type ",
        DeclKind::Effect => "effect ",
        DeclKind::Operation => "operation ",
    };
    unplaced(&format!("{kind}{name} : {}", d.shown.replace('\n', "\n    ")))
}

#[test]
fn what_std_gives() {
    let mut modules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let out = pipeline::check("", &OPTIONS);
    for d in out.declarations.iter().filter(|d| d.prelude) {
        modules.entry("(the prelude)".into()).or_default().insert(line(&d.name, d));
    }
    let std = stdlib::compiled();
    let paths: BTreeSet<String> = std.names.exports.iter().map(|(path, ..)| path.join(".")).collect();
    let mut given = 0;
    // (what the prelude gives on is above)
    for d in pipeline::exported(stdlib::NAME, &std).iter().filter(|d| !d.prelude) {
        let name = d.name.strip_prefix(stdlib::NAME).and_then(|n| n.strip_prefix('.')).unwrap_or(&d.name);
        // its module: the longest there is that it starts with
        let module = paths.iter().filter(|p| name.strip_prefix(p.as_str()).is_some_and(|n| n.starts_with('.'))).max_by_key(|p| p.len());
        let own = module.map_or(name, |m| &name[m.len() + 1..]);
        // (a trait's method is there twice, once by a name no program can
        // write; and the instances are below)
        if own.contains('#') {
            continue;
        }
        let module = module.map_or(stdlib::NAME.to_string(), |m| format!("{}.{m}", stdlib::NAME));
        modules.entry(module).or_default().insert(line(own, d));
        given += 1;
    }
    // An instance is every program's, `@pub` or not.
    let types: HashMap<usize, String> = std.constants.iter().map(|c| (c.unique, c.ty.to_string())).collect();
    let mut instances = 0;
    for (path, _, u, _) in std.names.exports.iter().filter(|(_, name, ..)| name.starts_with("#instance@")) {
        let module = std::iter::once(stdlib::NAME).chain(path.iter().map(String::as_str)).collect::<Vec<_>>().join(".");
        modules.entry(module).or_default().insert(unplaced(&format!("instance {}", types[u])));
        instances += 1;
    }
    assert!(instances > 200, "only {instances} instances of Std's");
    assert!(given > 1_000, "only {given} names of Std's");
    let module = |(name, lines): (&String, &BTreeSet<String>)| format!("# {name}\n{}\n", lines.iter().cloned().collect::<Vec<_>>().join("\n"));
    snapshot(SNAPSHOT, &modules.iter().map(module).collect::<Vec<_>>().join("\n"));
}

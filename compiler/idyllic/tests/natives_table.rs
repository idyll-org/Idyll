//! IdyllBoot/'s table of natives (`IdyllBoot/src/Natives.idl`) is written out from
//! `Native::all()`: this test writes it out again and holds the file to it,
//! so that a native added or changed here is added or changed there in the
//! same change, rather than found later by IdyllBoot/'s differential tests.
//!
//! Only the table is written out (the lines after `table =`, to `Nil`), set
//! out as `idyll fmt` sets it out; the rest of the file is IdyllBoot/'s own. To write it out again:
//!
//!     IDYLL_BLESS=1 cargo test --release -p idyllic --test natives_table
//!
//! It needs neither `silo` nor a build of IdyllBoot/.

use std::path::PathBuf;

use idyllic_builtins::Native;

/// The widest a line of the table is, `" ++` and all.
const WIDTH: usize = 100;

/// What a native is, as IdyllBoot/'s `NativeKind` has it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Kind {
    is_type: bool,
    arity: usize,
    proofs: usize,
    effect: Option<&'static str>,
}

fn kind(n: Native) -> Kind {
    if n.is_type() {
        // A type has no run-time arguments, proofs or effect.
        Kind { is_type: true, arity: 0, proofs: 0, effect: None }
    } else {
        Kind { is_type: false, arity: n.arity(), proofs: n.proofs(), effect: n.effect() }
    }
}

/// The table: the natives grouped by kind, each group in the order its
/// first native has in `Native::all()`, its names in theirs.
fn render() -> String {
    let mut groups: Vec<(Kind, Vec<&'static str>)> = Vec::new();
    for n in Native::all() {
        let k = kind(n);
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, names)) => names.push(n.name()),
            None => groups.push((k, vec![n.name()])),
        }
    }
    let mut out = String::new();
    for (k, names) in &groups {
        // Each line is ` name name .. `, between quotes, filled greedily.
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::from(" ");
        for name in names {
            let indent = if lines.is_empty() { 4 } else { 5 }; // `  ("` or `    "`
            if line.len() > 1 && indent + line.len() + name.len() + 1 + "\" ++".len() > WIDTH {
                lines.push(std::mem::replace(&mut line, String::from(" ")));
            }
            line.push_str(name);
            line.push(' ');
        }
        lines.push(line);
        for (i, l) in lines.iter().enumerate() {
            let lead = if i == 0 { "  (\"" } else { "    \"" };
            let end = if i + 1 == lines.len() { "\"," } else { "\" ++" };
            out.push_str(&format!("{lead}{l}{end}\n"));
        }
        let effect = match k.effect {
            Some(e) => format!("Just \"{e}\""),
            None => "Nothing".to_string(),
        };
        let b = |x: bool| if x { "True" } else { "False" };
        out.push_str(&format!(
            "    NativeKind {{ nkType = {}, nkArity = {}, nkProofs = {}, nkEffect = {effect} }}) ::\n",
            b(k.is_type),
            k.arity,
            k.proofs
        ));
    }
    out.push_str("  Nil\n");
    set_out(&out)
}

/// The table as `idyll fmt` sets it out, as it is in IdyllBoot/, which CI holds
/// to `idyll fmt --check`.
fn set_out(table: &str) -> String {
    let item = format!("table =\n{table}");
    let out = idyllic_format::format(&item).unwrap_or_else(|e| panic!("the table does not parse: {e:?}"));
    out.strip_prefix("table =\n").unwrap_or_else(|| panic!("`idyll fmt` moved `table =`:\n{out}")).to_string()
}

#[test]
fn boots_table_of_natives_is_native_all() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../IdyllBoot/src/Natives.idl");
    let file = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("no {} ({e})", path.display()));
    let start = file.find("\ntable =\n").map(|i| i + "\ntable =\n".len());
    let start = start.unwrap_or_else(|| panic!("{}: no line `table =`", path.display()));
    let end = file[start..]
        .split_inclusive('\n')
        .scan(start, |at, line| {
            *at += line.len();
            Some((*at, line))
        })
        .find(|(_, line)| line.trim() == "Nil")
        .map(|(at, _)| at);
    let end = end.unwrap_or_else(|| panic!("{}: no line `Nil` ending the table", path.display()));
    let (old, new) = (&file[start..end], render());
    if old == new {
        return;
    }
    if std::env::var_os("IDYLL_BLESS").is_some_and(|v| v == "1") {
        let written = format!("{}{new}{}", &file[..start], &file[end..]);
        std::fs::write(&path, written).unwrap_or_else(|e| panic!("could not write {} ({e})", path.display()));
        eprintln!("wrote the table of {} again from `Native::all()`", path.display());
        return;
    }
    let first = old.lines().zip(new.lines()).position(|(a, b)| a != b).unwrap_or(old.lines().count().min(new.lines().count()));
    panic!(
        "IdyllBoot/src/Natives.idl's table of natives is not `Native::all()` (idyllic-builtins): a native \
         was added or changed in Rust and not in IdyllBoot/.\nFirst difference, at line {} of the table:\n  \
         file:     {}\n  expected: {}\nTo write the table out again (the rest of the file is kept), from compiler/:\n  \
         IDYLL_BLESS=1 cargo test --release -p idyllic --test natives_table",
        first + 1,
        old.lines().nth(first).unwrap_or("(the end)"),
        new.lines().nth(first).unwrap_or("(the end)"),
    );
}

//! What the checker says of a program: the kinds of error in it, or the
//! types it has and what it comes to.

use idyllic::pipeline::{self, CompiledPackage, Deps, ModuleFile, Options, Output, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::collections::{BTreeMap, BTreeSet};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Steps a program is given. One that takes more has no answer to compare.
const FUEL: u64 = 2_000_000;

/// A program, and what it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Housed {
    /// one file
    One(String),
    /// the root module, and another that it uses
    Modules { root: String, other: String },
    /// a package, and one it depends on
    Packages { root: String, other: String },
}

/// What the other module, or the other package, is called.
pub const OTHER: &str = "Other";

impl Housed {
    pub fn shown(&self) -> String {
        match self {
            Housed::One(text) => text.clone(),
            Housed::Modules { root, other } => format!("-- {OTHER}.idl\n{other}\n-- Main.idl\n{root}"),
            Housed::Packages { root, other } => format!("-- the package {OTHER}\n{other}\n-- the program\n{root}"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Verdict {
    /// the kinds of error, each once
    pub kinds: BTreeSet<String>,
    /// each definition's type, and the expression's, as `` (no name)
    pub types: BTreeMap<String, String>,
    pub answer: Option<String>,
    /// what is said of it, as a person sees it
    pub said: String,
}

fn package(name: &str, modules: Vec<ModuleFile>) -> PackageSource {
    PackageSource { name: name.into(), version: None, linear: false, modules, cfg: Default::default(), root: None }
}

fn module(path: &str, text: &str) -> ModuleFile {
    let path: Vec<String> = Some(path).filter(|p| !p.is_empty()).map(String::from).into_iter().collect();
    ModuleFile { file: format!("{}.idl", path.first().map_or("Main", |p| p)), path, text: text.into() }
}

/// Where a package's uniques start: each above the last's, and Std's first.
fn first_unique(slot: usize) -> usize {
    const CHUNK: usize = 1 << 16;
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

/// The kinds of error in what a check came to.
fn kinds(out: &Output) -> BTreeSet<String> {
    if !out.has_errors() {
        return BTreeSet::new();
    }
    let checker = out.checked.iter().flat_map(|c| &c.errors);
    let mut kinds: BTreeSet<String> = checker.map(|e| format!("{:?}", e.kind)).map(|k| k.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()).collect();
    // (these are warnings)
    kinds.retain(|k| k != "UnreachableClause" && k != "ImpossibleClause");
    // what is wrong before it is checked has no kind: what is said is it
    if kinds.is_empty() {
        kinds.extend(out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.clone()));
    }
    kinds
}

fn verdict(out: &Output, answered: bool) -> Verdict {
    let kinds = kinds(out);
    let said = idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, OutputStyle::PLAIN);
    if !kinds.is_empty() {
        return Verdict { kinds, said, ..Verdict::default() };
    }
    let mut types: BTreeMap<String, String> = out.decls.iter().filter(|(name, _)| !name.contains('#')).cloned().collect();
    types.extend(out.body_type.iter().map(|ty| (String::new(), ty.clone())));
    let run = |c| match idyll_eval::evaluate(c, FUEL) {
        Some(Ok(o)) => o.answer.map(|a| a + "\n" + &o.output),
        _ => None,
    };
    Verdict { kinds, types, said, answer: out.checked.as_ref().filter(|_| answered).and_then(run) }
}

/// What the checker says of a program, and with `answered` what it comes to.
pub fn of(program: &Housed, answered: bool) -> Verdict {
    match program {
        Housed::One(text) => {
            let one = package("Main", vec![module("", text)]);
            // (to have an answer it is linked with Std)
            verdict(&if answered { pipeline::compile_package_with(&one, Deps::default(), &OPTIONS) } else { pipeline::check_package_with(&one, Deps::default(), &OPTIONS, true) }, answered)
        }
        Housed::Modules { root, other } => {
            let both = package("Main", vec![module("", root), module(OTHER, other)]);
            verdict(&pipeline::compile_package_with(&both, Deps::default(), &OPTIONS), answered)
        }
        Housed::Packages { root, other } => {
            let deps = Deps { first_unique: first_unique(0), ..Deps::default() };
            let out = pipeline::compile_package_with(&package(OTHER, vec![module("", other)]), deps, &OPTIONS);
            if out.has_errors() {
                return verdict(&out, false);
            }
            let other: CompiledPackage = out.checked.and_then(|c| c.compiled).expect("a package that checks is compiled");
            let deps = Deps { all: &[&other], direct: &[(OTHER, &other)], first_unique: first_unique(1), ..Deps::default() };
            verdict(&pipeline::compile_package_with(&package("Main", vec![module("", root)]), deps, &OPTIONS), answered)
        }
    }
}

/// Errors that one mistake may be said as, by where it is found: what an
/// effect is that gets out may be told by the function it gets out of, and a
/// value used twice by what it is given to.
pub fn family(kind: &str) -> &str {
    match kind {
        // (one in a type is not allowed in what the type is worked out by)
        "EffectNotAllowed" | "EffectEscapes" | "UnhandledEffects" | "ImpureArgument" | "ImpureType" | "EffectfulLetEscapes" => "effects that are not allowed",
        "LinearUsage" | "UsageMismatch" | "LinearBox" | "FieldUsage" | "LinearInstance" => "uses that are not allowed",
        "MayNotTerminate" | "InstanceMayNotTerminate" => "what may not terminate",
        _ => kind,
    }
}

/// Whether two types shown are one but for what a change to a program may
/// change: how often an argument that no grade is written for is found to be
/// used, what is bound is called, and which effect of a row comes first. (Not
/// compared where a function is shown, whose names are not in the order of the
/// type's.)
pub fn alike(one: &str, other: &str) -> bool {
    one.contains('\\') || other.contains('\\') || shape(&in_order(one)) == shape(&in_order(other))
}

/// The effects of each row in the order of their names: they are shown as
/// they are declared.
fn in_order(ty: &str) -> String {
    let Some((before, row)) = ty.split_once("! {") else { return ty.to_string() };
    let (mut deep, mut from, mut effects) = (0, 0, Vec::new());
    for (i, c) in row.char_indices() {
        match c {
            '}' if deep == 0 => {
                effects.push(row[from..i].trim());
                effects.sort_unstable();
                return format!("{before}! {{{}}}{}", effects.join(", "), in_order(&row[i + 1..]));
            }
            ',' if deep == 0 => {
                effects.push(row[from..i].trim());
                from = i + 1;
            }
            '(' | '{' | '[' => deep += 1,
            ')' | '}' | ']' => deep -= 1,
            _ => {}
        }
    }
    ty.to_string()
}

fn shape(ty: &str) -> String {
    let mut out = String::new();
    let mut names: Vec<&str> = Vec::new();
    let mut rest = ty;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_alphabetic() || c == '_' {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || "_'.".contains(c))).unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            rest = after;
            if word == "_" && rest.starts_with(" : ") {
                rest = &rest[3..];
            } else if word.starts_with(|c: char| c.is_ascii_lowercase()) {
                let n = names.iter().position(|w| *w == word).unwrap_or_else(|| {
                    names.push(word);
                    names.len() - 1
                });
                out += &format!("x{n} ");
            } else {
                out += &format!("{word} ");
            }
        } else if c == '[' && ty[..ty.len() - rest.len()].ends_with(" : ") {
            rest = &rest[rest.find(']').map_or(rest.len(), |i| i + 1)..];
        } else {
            if !"() ".contains(c) {
                out.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

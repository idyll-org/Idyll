//! **Conditional compilation**: `@cfg(condition)`.
//!
//! A top-level declaration (a signature and its equations, a data type, a
//! record, a trait or an instance, an effect, a `use`, a `@test`) or a
//! `module M where` block with `@cfg(condition)` on it is compiled only
//! where the condition holds. So is a record's field, a data type's
//! constructor, an effect's operation, and a local definition in a `where`
//! or a `let` (see `configured`). Where it does not hold, the
//! parser drops it, and nothing after the parser ever sees it: it is not
//! renamed, not checked, and nothing can name it. So two definitions of one
//! name under opposite conditions are fine. Several `@cfg`s on one
//! declaration must all hold.
//!
//! ```text
//! cfgAttr ::= '@' 'cfg' '(' cond (',' cond)* ')'      -- exactly one cond
//! cond    ::= name                                     -- a word
//!           | name '=' string                          -- a key and a value
//!           | name '(' (cond (',' cond)*)? ')'         -- all, any, not
//! name    ::= lowerIdent | upperIdent
//! ```
//!
//! What a condition asks about is [`Cfg`]:
//!
//! | condition | holds when |
//! |---|---|
//! | `os = "linux"` / `"macos"` / `"windows"` / `"android"` / `"ios"` | the program is built for that system |
//! | `arch = "x86_64"` / `"aarch64"` | ... that processor |
//! | `family = "unix"` / `"windows"`, or bare `unix` / `windows` | ... that family of systems |
//! | `profile = "debug"` / `"release"`, or bare `debug` / `release` | the build profile |
//! | `backend = "glade"` / `"silo"` | which of Idyll's runtimes runs it |
//! | bare `test` | `idyll test` is building it |
//! | `feature = "x"` | the package is built with its feature `x` |
//! | any other word, or `name = "value"` | the build turned that flag on |
//!
//! `all(..)` holds when every condition in it does (and with none), `any(..)`
//! when one does (and not with none), `not(c)` when `c` does not. A
//! built-in key given a value it can never have, `os = "linx"`, is an error
//! rather than a condition that is quietly never true, and so is a
//! built-in key with no value (`os`); a flag nobody turned on is simply
//! off. A condition that cannot be read is reported and taken to hold, so
//! that the one error is the only one.
//!
//! Macros (docs/MACROS.md) are expanded on the tokens, before the parser
//! reads any condition: a call inside a declaration that is left out still
//! runs, what a macro writes may carry `@cfg`s of its own, and a `@cfg` on a
//! `macro name where` is an error. A constructor's `@cfg`s may stand among
//! the attributes a derive reads, in any order; one that is left out takes
//! those with it, before any derive runs.

use idyllic_diagnostics::Diagnostic;
use idyllic_span::{Span, Spanned};
use std::collections::BTreeSet;

/// What `@cfg(..)` conditions are tested against: the platform the program
/// is built for, the build's profile and backend, whether it is a test
/// build, and the flags turned on (`--cfg fast`, `--cfg feature=gpu`, and a
/// package's features, as `feature=<name>`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cfg {
    /// `linux`, `macos`, `windows`, `android`, `ios`
    pub os: String,
    /// `x86_64`, `aarch64`
    pub arch: String,
    /// `debug` or `release`
    pub profile: String,
    /// `glade` or `silo`
    pub backend: String,
    /// whether `idyll test` is building the package
    pub test: bool,
    /// `fast`, `feature=gpu`: each flag turned on, as `--cfg` writes it
    pub flags: BTreeSet<String>,
}

/// The systems `os` can be.
pub const OSES: &[&str] = &["linux", "macos", "windows", "android", "ios"];
/// The processors `arch` can be.
pub const ARCHES: &[&str] = &["x86_64", "aarch64"];
/// The families `family` can be.
pub const FAMILIES: &[&str] = &["unix", "windows"];
/// The profiles `profile` can be.
pub const PROFILES: &[&str] = &["debug", "release"];
/// The runtimes `backend` can be.
pub const BACKENDS: &[&str] = &["glade", "silo"];

impl Default for Cfg {
    /// This system, a debug build on Glade, with no flags: what a lone file
    /// and the REPL are built with.
    fn default() -> Cfg {
        Cfg::host()
    }
}

impl Cfg {
    /// This system, a debug build on Glade, with no flags.
    pub fn host() -> Cfg {
        Cfg {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            profile: "debug".to_string(),
            backend: "glade".to_string(),
            test: false,
            flags: BTreeSet::new(),
        }
    }

    /// What the standard library is built with: only the platform, since it
    /// is compiled once for every profile, backend and flag (a debug build
    /// on Glade, which is what it always is).
    pub fn platform(&self) -> Cfg {
        Cfg {
            os: self.os.clone(),
            arch: self.arch.clone(),
            ..Cfg::host()
        }
    }

    /// The platform a target triple names (`aarch64-linux-android`,
    /// `x86_64-apple-darwin`): its `os` and `arch`, as far as they are
    /// known.
    pub fn for_triple(mut self, triple: &str) -> Cfg {
        let arch = triple.split('-').next().unwrap_or("");
        if !arch.is_empty() {
            self.arch = if arch == "arm64" {
                "aarch64".to_string()
            } else {
                arch.to_string()
            };
        }
        let has = |w: &str| triple.split('-').any(|p| p.starts_with(w));
        self.os = if has("android") {
            "android"
        } else if has("ios") {
            "ios"
        } else if has("darwin") || has("macos") {
            "macos"
        } else if has("windows") {
            "windows"
        } else if has("linux") {
            "linux"
        } else {
            return self;
        }
        .to_string();
        self
    }

    /// These flags as well: a comma-separated list, as `--cfg` and a
    /// manifest's `cfg = ".."` write them (`fast, feature=gpu`). A flag with
    /// a value is kept as `key=value`, the spaces around its `=` and any
    /// quotes around its value gone.
    pub fn with_flags(mut self, list: &str) -> Cfg {
        self.flags.extend(flags(list));
        self
    }

    /// `unix` or `windows`.
    pub fn family(&self) -> &str {
        if self.os == "windows" {
            "windows"
        } else {
            "unix"
        }
    }

    /// Whether the flag `name` (`fast`, `feature=gpu`) is on.
    pub fn has_flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    /// Everything this says, as one line: what a build that is kept is
    /// known by, so that a build with other flags is a different one.
    pub fn key(&self) -> String {
        let flags: Vec<&str> = self.flags.iter().map(String::as_str).collect();
        format!(
            "os={};arch={};profile={};backend={};test={};flags={}",
            self.os,
            self.arch,
            self.profile,
            self.backend,
            self.test,
            flags.join(",")
        )
    }
}

/// The flags of a comma-separated list, `fast, feature = "gpu"`, each as
/// `fast` or `feature=gpu`.
pub fn flags(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| match f.split_once('=') {
            Some((k, v)) => format!("{}={}", k.trim(), v.trim().trim_matches('"')),
            None => f.to_string(),
        })
        .collect()
}

/// A condition, as written in `@cfg(..)`.
#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    /// `unix`, `test`, `fast`
    Word(Spanned<String>),
    /// `os = "linux"`, `feature = "gpu"`
    Value(Spanned<String>, Spanned<String>),
    /// `all(..)`, `any(..)`, `not(..)`
    Call(Spanned<String>, Vec<Cond>),
}

/// One `@cfg(..)`: what is between its parentheses (one condition, but
/// several are read, to say so), and where the attribute is.
#[derive(Clone, Debug, PartialEq)]
pub struct CfgAttr {
    pub conds: Vec<Cond>,
    pub span: Span,
}

/// Whether every `@cfg` of `attrs` holds under `cfg`, with what is wrong
/// with any that cannot be read. One that cannot be read is taken to hold.
pub fn enabled(attrs: &[CfgAttr], cfg: &Cfg) -> (bool, Vec<Diagnostic>) {
    let mut errors = Vec::new();
    let mut on = true;
    for a in attrs {
        let holds = match a.conds.as_slice() {
            [one] => holds(one, cfg).unwrap_or_else(|(why, at)| {
                errors.push(cfg_error(why, at));
                true
            }),
            _ => {
                errors.push(cfg_error(
                    "@cfg takes one condition, as @cfg(unix) or @cfg(all(unix, not(test)))".into(),
                    a.span,
                ));
                true
            }
        };
        on &= holds;
    }
    (on, errors)
}

/// What is wrong with a condition, said where it is.
fn cfg_error(why: String, at: Span) -> Diagnostic {
    Diagnostic::error(why).label(at, "in this @cfg")
}

/// The keys a build knows, with the values each can have.
fn known(key: &str) -> Option<&'static [&'static str]> {
    Some(match key {
        "os" => OSES,
        "arch" => ARCHES,
        "family" => FAMILIES,
        "profile" => PROFILES,
        "backend" => BACKENDS,
        _ => return None,
    })
}

/// Whether `cond` holds under `cfg`, or what is wrong with it and where.
pub fn holds(cond: &Cond, cfg: &Cfg) -> Result<bool, (String, Span)> {
    match cond {
        Cond::Word(name) => match name.node.as_str() {
            "unix" | "windows" => Ok(cfg.family() == name.node),
            "debug" | "release" => Ok(cfg.profile == name.node),
            "test" => Ok(cfg.test),
            key @ ("os" | "arch" | "family" | "profile" | "backend" | "feature") => Err((
                format!("`{key}` is asked about with a value, as @cfg({key} = \"..\")"),
                name.span,
            )),
            flag => Ok(cfg.has_flag(flag)),
        },
        Cond::Value(key, value) => {
            let Some(allowed) = known(&key.node) else {
                return Ok(cfg.has_flag(&format!("{}={}", key.node, value.node)));
            };
            if !allowed.contains(&value.node.as_str()) {
                let listed: Vec<String> = allowed.iter().map(|v| format!("\"{v}\"")).collect();
                return Err((
                    format!(
                        "`{}` is never \"{}\": it is one of {}",
                        key.node,
                        value.node,
                        listed.join(", ")
                    ),
                    value.span,
                ));
            }
            let actual = match key.node.as_str() {
                "os" => cfg.os.as_str(),
                "arch" => cfg.arch.as_str(),
                "family" => cfg.family(),
                "profile" => cfg.profile.as_str(),
                _ => cfg.backend.as_str(),
            };
            Ok(actual == value.node)
        }
        Cond::Call(name, args) => match (name.node.as_str(), args.as_slice()) {
            ("all", _) => args
                .iter()
                .try_fold(true, |acc, a| Ok(holds(a, cfg)? && acc)),
            ("any", _) => args
                .iter()
                .try_fold(false, |acc, a| Ok(holds(a, cfg)? || acc)),
            ("not", [one]) => Ok(!holds(one, cfg)?),
            ("not", _) => Err(("`not` takes exactly one condition".into(), name.span)),
            (other, _) => Err((
                format!(
                    "there is no `{other}(..)`: conditions combine with `all`, `any` and `not`"
                ),
                name.span,
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Cond {
        Cond::Word(Spanned::new(s.into(), Span::at(0)))
    }
    fn v(k: &str, x: &str) -> Cond {
        Cond::Value(
            Spanned::new(k.into(), Span::at(0)),
            Spanned::new(x.into(), Span::at(0)),
        )
    }
    fn c(f: &str, args: Vec<Cond>) -> Cond {
        Cond::Call(Spanned::new(f.into(), Span::at(0)), args)
    }

    #[test]
    fn conditions_hold_as_rusts_do() {
        let linux = Cfg {
            os: "linux".into(),
            arch: "x86_64".into(),
            ..Cfg::host()
        }
        .with_flags("fast, feature = \"gpu\"");
        assert_eq!(holds(&w("unix"), &linux), Ok(true));
        assert_eq!(holds(&w("windows"), &linux), Ok(false));
        assert_eq!(holds(&w("debug"), &linux), Ok(true));
        assert_eq!(holds(&w("fast"), &linux), Ok(true));
        assert_eq!(holds(&w("slow"), &linux), Ok(false));
        assert_eq!(holds(&v("feature", "gpu"), &linux), Ok(true));
        assert_eq!(holds(&v("os", "linux"), &linux), Ok(true));
        assert_eq!(
            holds(
                &c("all", vec![w("unix"), c("not", vec![w("test")])]),
                &linux
            ),
            Ok(true)
        );
        assert_eq!(holds(&c("any", vec![]), &linux), Ok(false));
        assert_eq!(holds(&c("all", vec![]), &linux), Ok(true));
        assert!(holds(&v("os", "linx"), &linux)
            .unwrap_err()
            .0
            .contains("never \"linx\""));
        assert!(holds(&w("os"), &linux).is_err());
        assert!(holds(&c("not", vec![]), &linux).is_err());
        assert!(holds(&c("either", vec![]), &linux).is_err());
    }

    #[test]
    fn a_triple_names_a_platform() {
        let t = Cfg::host().for_triple("aarch64-linux-android");
        assert_eq!(
            (t.os.as_str(), t.arch.as_str(), t.family()),
            ("android", "aarch64", "unix")
        );
        let t = Cfg::host().for_triple("x86_64-pc-windows-msvc");
        assert_eq!((t.os.as_str(), t.family()), ("windows", "windows"));
        assert_eq!(Cfg::host().for_triple("aarch64-apple-darwin").os, "macos");
        assert_eq!(Cfg::host().for_triple("aarch64-apple-ios-sim").os, "ios");
    }
}

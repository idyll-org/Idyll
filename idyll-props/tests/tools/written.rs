//! Versions and what a requirement takes; the lock, the manifest and the
//! strings in both, read as they were written.

use idyll::lock::{Lock, Locked};
use idyll::package::{DepSource, Dependency, GitRef, Manifest};
use idyll::profile::Backend;
use idyll::semver::{is_package_version, Req, Version};
use idyll::toml_text;
use idyll_props::check::holds;
use proptest::prelude::*;
use std::cell::Cell;
use std::cmp::Ordering;
use std::path::PathBuf;

/// Holds `property`, and that at least `floor` in a hundred cases got as far
/// as calling what it is given.
fn holds_often<S: Strategy>(
    test: &str,
    cases: u32,
    floor: usize,
    values: S,
    show: impl Fn(&S::Value) -> String,
    property: impl Fn(&S::Value, &dyn Fn()) -> Result<(), String>,
) {
    let (all, reached) = (Cell::new(0usize), Cell::new(0usize));
    holds(test, cases, values, show, |v| {
        all.set(all.get() + 1);
        property(v, &|| reached.set(reached.get() + 1))
    });
    assert!(reached.get() * 100 >= all.get() * floor, "{test}: only {} of {} cases got to what it checks", reached.get(), all.get());
}

/// Something wrong unless `ok`.
fn want(ok: bool, what: impl FnOnce() -> String) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what()) }
}

// --- versions ---------------------------------------------------------------

/// A version of small numbers, so that two are often near each other, and
/// now and then the largest. The fields of its pre-release are as semver has
/// them: no number starts with a 0, or is too large to be read.
fn version() -> impl Strategy<Value = Version> {
    let number = prop_oneof![9 => 0u64..3, 1 => prop_oneof![Just(10), Just(u64::MAX)]];
    let field = prop::sample::select(vec!["0", "1", "2", "10", "a", "rc", "rc1", "rc10", "beta", "-", "1a", "x-y", "18446744073709551615"]);
    let pre = prop_oneof![2 => Just(String::new()), 1 => prop::collection::vec(field, 1..4).prop_map(|f| f.join("."))];
    (number.clone(), number.clone(), number, pre).prop_map(|(major, minor, patch, pre)| Version { major, minor, patch, pre })
}

/// A version near the others this makes, so that often one stands in for
/// another.
fn near() -> impl Strategy<Value = Version> {
    let pre = prop_oneof![4 => Just(""), 1 => prop::sample::select(vec!["rc.1", "rc.2"])];
    (prop_oneof![1 => Just(0u64), 3 => Just(1)], 0u64..3, 0u64..4, pre).prop_map(|(major, minor, patch, pre)| Version { major, minor, patch, pre: pre.into() })
}

fn shown<T: std::fmt::Display>(versions: &[T]) -> String {
    versions.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ")
}

/// Any three versions are in one order, whichever way they are asked about,
/// and two are equal in it only if they are the same.
#[test]
fn versions_are_in_one_order() {
    // (mostly three of one release, which differ in what is before it)
    let of = ([version(), version(), version()], prop::bool::weighted(0.75)).prop_map(|([a, b, c], one)| {
        let near = |v: Version| if one { Version { pre: v.pre, ..a.clone() } } else { v };
        [a.clone(), near(b), near(c)]
    });
    holds("versions_are_in_one_order", 20_000, of, |v| shown(v), |[a, b, c]| {
        want(a.cmp(b) == b.cmp(a).reverse(), || format!("{a} is {:?} than {b}, and {b} {:?} than {a}", a.cmp(b), b.cmp(a)))?;
        want((a.cmp(b) == Ordering::Equal) == (a == b), || format!("{a} and {b} are {:?} in order, and `==` says {}", a.cmp(b), a == b))?;
        want(!(a <= b && b <= c) || a <= c, || format!("{a} <= {b} <= {c}, but not {a} <= {c}"))
    });
}

/// `==` and the order agree of two that are written differently and could be
/// read alike. (Neither of the first of each two is a version semver has.)
#[test]
fn versions_equal_in_order_are_equal() {
    let mut wrong = Vec::new();
    for (a, b) in [("1.0.0-rc.01", "1.0.0-rc.1"), ("1.0.0-18446744073709551616", "1.0.0-99999999999999999999")] {
        // (refusing one of them would do as well)
        if let (Some(x), Some(y)) = (Version::parse(a), Version::parse(b)) {
            if (x == y) != (x.cmp(&y) == Ordering::Equal) {
                wrong.push(format!("{a} and {b} are {:?} in order, and `==` says {}", x.cmp(&y), x == y));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A version reads back as it is shown, with a `v` in front or a build after,
/// and is one a manifest may give its package.
#[test]
fn a_version_is_read_as_it_is_shown() {
    holds("a_version_is_read_as_it_is_shown", 10_000, version(), |v| v.to_string(), |v| {
        for text in [v.to_string(), format!("v{v}"), format!("{v}+build.7")] {
            want(Version::parse(&text).as_ref() == Some(v), || format!("`{text}` is read as {:?}", Version::parse(&text)))?;
        }
        want(is_package_version(&v.to_string()), || format!("`{v}` is no package's version"))?;
        want(Req::parse(&format!(" ^{v} ")) == Some(Req { least: v.clone() }), || format!("`^{v}` is not read"))
    });
}

/// What a requirement takes: itself, nothing before it, nothing that breaks
/// it, and every release between two it takes.
#[test]
fn a_requirement_takes_an_interval() {
    let of = (near(), prop::collection::vec(near(), 3..12));
    holds_often("a_requirement_takes_an_interval", 20_000, 20, of, |(r, v)| format!("^{r} of {}", shown(v)), |(least, all), reached| {
        let req = Req { least: least.clone() };
        want(req.allows(least), || format!("^{least} does not take {least}"))?;
        let taken: Vec<&Version> = all.iter().filter(|v| req.allows(v)).collect();
        for v in &taken {
            want(*v >= least, || format!("^{least} takes {v}, which is before it"))?;
            want(v.breaking() == least.breaking(), || format!("^{least} takes {v}, which breaks it"))?;
        }
        let (Some(low), Some(high)) = (taken.iter().min(), taken.iter().max()) else { return Ok(()) };
        for v in all.iter().filter(|v| !v.is_prerelease() && *low <= v && v <= high) {
            want(req.allows(v), || format!("^{least} takes {low} and {high}, and not {v}"))?;
            if v != *low && v != *high {
                reached();
            }
        }
        // the newest of those it takes, and one if it takes any
        let best = req.best(all);
        want(best == taken.iter().max().copied(), || format!("the best for ^{least} is {best:?}"))
    });
}

/// Two requirements one release could meet are met by whatever meets the
/// stricter, and it is the same one whichever is asked first.
#[test]
fn the_stricter_of_two_requirements_meets_both() {
    let release = || near().prop_map(|v| Version::new(v.major, v.minor, v.patch));
    let of = ([release(), release()], near());
    holds_often("the_stricter_of_two_requirements_meets_both", 20_000, 10, of, |(r, v)| format!("^{} and ^{} of {v}", r[0], r[1]), |([a, b], v), reached| {
        let (a, b) = (Req { least: a.clone() }, Req { least: b.clone() });
        want(a.compatible_with(&b) == b.compatible_with(&a), || "one can stand in for the other, and not the other for it".into())?;
        want(a.compatible_with(&b) || !(a.allows(v) && b.allows(v)), || format!("^{a} and ^{b} cannot meet, and {v} meets both"))?;
        if !a.compatible_with(&b) {
            return Ok(());
        }
        let both = a.strictest(&b);
        want(both == b.strictest(&a), || format!("^{both} one way round and ^{} the other", b.strictest(&a)))?;
        want(both.allows(v) == (a.allows(v) && b.allows(v)), || format!("^{both} takes {v}: {}, ^{a}: {}, ^{b}: {}", both.allows(v), a.allows(v), b.allows(v)))?;
        if both.allows(v) {
            reached();
        }
        Ok(())
    });
}

// --- strings ----------------------------------------------------------------

/// Text of the characters that end a string, a value or a line, or look as
/// if they did.
fn text() -> impl Strategy<Value = String> {
    let odd = vec!['"', '\'', '\\', '#', '=', '[', ']', '{', '}', ',', ' ', '\n', '\r', '\t', '\0', '\u{85}', '\u{2028}', '\u{7f}', 'u', 'U', '0', 'é', '𝟙', '/', '.'];
    let c = prop_oneof![3 => prop::sample::select(odd), 1 => proptest::char::range('a', 'e')];
    prop::collection::vec(c, 0..10).prop_map(String::from_iter)
}

/// A string quoted is one string, on one line, and reads back as itself,
/// whatever is after it on the line but a value.
#[test]
fn a_quoted_string_is_read_as_it_was() {
    holds("a_quoted_string_is_read_as_it_was", 20_000, text(), |t| format!("{t:?}"), |t| {
        let quoted = toml_text::quote(t);
        want(quoted.lines().count() == 1 && !quoted.contains(char::is_control), || format!("{quoted:?} is more than one line"))?;
        want(toml_text::string(&format!(" {quoted} ")).as_ref() == Some(t), || format!("{quoted} is read as {:?}", toml_text::string(&quoted)))?;
        want(toml_text::string_end(&quoted, 0) == quoted.len(), || format!("{quoted} is said to end at {}", toml_text::string_end(&quoted, 0)))?;
        want(toml_text::string(&format!("{quoted} x")).is_none(), || format!("{quoted} x is read as one string"))
    });
}

// --- the lock ---------------------------------------------------------------

fn locked() -> impl Strategy<Value = Locked> {
    let name = prop_oneof![3 => "[A-C]".prop_map(String::from), 1 => text().prop_filter("a name", |t| !t.is_empty())];
    let rev = "[0-9a-f]{1,8}".prop_map(String::from);
    (name, text(), rev, text(), prop::option::of(text())).prop_map(|(name, source, rev, tree, version)| Locked { name, source, rev, tree, version })
}

/// A lock says the same whatever order its packages were resolved in, reads
/// back as it is, and is written the same again: so `--locked` passes right
/// after a build.
#[test]
fn a_lock_is_read_as_it_is_written() {
    let of = prop::collection::vec(locked(), 0..6).prop_map(|entries| {
        let mut lock = Lock::default();
        entries.into_iter().for_each(|e| lock.insert(e));
        lock
    });
    holds("a_lock_is_read_as_it_is_written", 5_000, of, |l| format!("{:#?}", l.packages), |lock| {
        let text = lock.render();
        let read = Lock::parse(&text);
        want(read.render() == text, || format!("written again, it is\n{}\nand was\n{text}", read.render()))?;
        let by = |l: &Lock| {
            let mut p = l.packages.clone();
            p.sort_by(|a, b| (&a.name, &a.source).cmp(&(&b.name, &b.source)));
            p
        };
        want(by(&read) == by(lock), || format!("it is read as {:#?}\nfrom\n{text}", read.packages))?;
        let backwards = Lock { packages: lock.packages.iter().rev().cloned().collect() };
        want(backwards.render() == text, || "in another order it is another file".into())?;
        for p in &lock.packages {
            want(read.find(&p.name, &p.source) == Some(p), || format!("{:?} from {:?} is not found again", p.name, p.source))?;
        }
        Ok(())
    });
}

// --- the manifest -----------------------------------------------------------

/// What a manifest says, before it is written.
#[derive(Debug, Clone)]
struct Says {
    name: String,
    version: Version,
    deps: Vec<Dependency>,
    features: Vec<(String, Vec<String>)>,
    release: Option<(Backend, bool, Vec<String>)>,
    jobs: Option<usize>,
    deny: Vec<String>,
}

/// How it is written: TOML has more than one way to say most things, and
/// each means the same.
#[derive(Debug, Clone, Copy)]
struct Way {
    literal: bool,
    spaces: bool,
    comments: bool,
    broken: bool,
    crlf: bool,
}

fn says() -> impl Strategy<Value = Says> {
    let word = || "[a-z][a-z0-9-]{0,4}".prop_map(String::from);
    // (a path or a tag with a character in it that ends something; three
    // quotes in a row are `known_bug_three_quotes_in_a_string_open_nothing`)
    let odd = || text().prop_filter("some text", |t| !t.trim().is_empty() && !t.contains("'''") && !t.contains("\"\"\""));
    let place = || prop_oneof![1 => "[a-z./]{1,8}".prop_map(String::from), 1 => odd()];
    let reference = prop_oneof![
        Just(GitRef::Default),
        place().prop_map(GitRef::Branch),
        place().prop_map(GitRef::Tag),
        place().prop_map(GitRef::Rev),
        version().prop_map(|least| GitRef::Version(Req { least })),
    ];
    let source = prop_oneof![
        place().prop_map(|p| DepSource::Path(PathBuf::from(p))),
        (place(), reference).prop_map(|(url, reference)| DepSource::Git { url, reference }),
    ];
    let dep = (source, prop::collection::vec(word(), 0..3), any::<bool>());
    let deps = prop::collection::vec(dep, 0..4).prop_map(|deps| {
        let named = |(i, (source, features, default_features))| Dependency { name: format!("Dep{i}"), source, features, default_features };
        deps.into_iter().enumerate().map(named).collect()
    });
    let features = prop::collection::btree_map(word(), prop::collection::vec(word(), 0..3), 0..3).prop_map(|f| f.into_iter().collect());
    let release = prop::option::of((prop::sample::select(vec![Backend::Glade, Backend::Silo]), any::<bool>(), prop::collection::vec(word(), 0..3)));
    let rules = prop::sample::subsequence(vec!["guards".to_string(), "pipe".into(), "ctor-prefix".into()], 0..3);
    ("[A-Z][A-Za-z0-9]{0,5}", version(), deps, features, release, prop::option::of(1usize..9), rules)
        .prop_map(|(name, version, deps, features, release, jobs, deny)| Says { name, version, deps, features, release, jobs, deny })
}

fn way() -> impl Strategy<Value = Way> {
    any::<[bool; 5]>().prop_map(|[literal, spaces, comments, broken, crlf]| Way { literal, spaces, comments, broken, crlf })
}

impl Says {
    fn written(&self, way: Way) -> String {
        let string = |t: &str| {
            let plain = !t.contains(|c: char| c == '\'' || c.is_control());
            if way.literal && plain { format!("'{t}'") } else { toml_text::quote(t) }
        };
        let list = |items: &[String]| {
            let items: Vec<String> = items.iter().map(|i| string(i)).collect();
            if way.broken { format!("[\n  {}\n]", items.join(", # one, \"two\" ]\n  ")) } else { format!("[{}]", items.join(", ")) }
        };
        let mut out = format!("[package]\nname = {}\nversion = {}\n\n[dependencies]\n", string(&self.name), string(&self.version.to_string()));
        for d in &self.deps {
            let mut fields = match &d.source {
                DepSource::Path(p) => vec![format!("path = {}", string(&p.to_string_lossy()))],
                DepSource::Git { url, reference } => {
                    let named = match reference {
                        GitRef::Default => None,
                        GitRef::Branch(b) => Some(("branch", b.clone())),
                        GitRef::Tag(t) => Some(("tag", t.clone())),
                        GitRef::Rev(r) => Some(("rev", r.clone())),
                        GitRef::Version(v) => Some(("version", v.to_string())),
                    };
                    let named = named.map(|(k, v)| format!("{k} = {}", string(&v)));
                    std::iter::once(format!("git = {}", string(url))).chain(named).collect()
                }
            };
            if !d.features.is_empty() {
                fields.push(format!("features = [{}]", d.features.iter().map(|f| string(f)).collect::<Vec<_>>().join(",")));
            }
            if !d.default_features {
                fields.push("default-features = false".into());
            }
            out += &format!("{} = {{ {} }}\n", d.name, fields.join(", "));
        }
        out += "\n[features]\n";
        for (name, on) in &self.features {
            out += &format!("{name} = {}\n", list(on));
        }
        if let Some((backend, sample, cfg)) = &self.release {
            out += &format!("\n[profile.release]\nbackend = \"{}\"\nprofile = {sample}\ncfg = {}\n", backend.name(), list(cfg));
        }
        if let Some(jobs) = self.jobs {
            out += &format!("\n[build]\njobs = {jobs}\n");
        }
        out += &format!("\n[lint]\ndeny = {}\n", list(&self.deny));
        if way.spaces {
            out = out.lines().map(|l| format!("  {l}  \n")).collect();
        }
        if way.comments {
            out = out.lines().map(|l| format!("{l} # [not] = \"this\"\n")).collect::<String>() + "# '\n";
        }
        if way.crlf { out.replace('\n', "\r\n") } else { out }
    }
}

/// A manifest is read as what was written in it, however it is written, and
/// nothing is said to be wrong with it.
#[test]
fn a_manifest_is_read_as_it_was_written() {
    let dir = crate::scratch("manifest");
    let show = |(says, way): &(Says, Way)| format!("{}\n{says:#?}", says.written(*way));
    holds("a_manifest_is_read_as_it_was_written", 3_000, (says(), way()), show, |(says, way)| {
        crate::write(&dir.join("Idyll.toml"), &says.written(*way));
        let read = Manifest::load(&dir).map_err(|e| format!("it is not read: {e}"))?.ok_or("there is no manifest")?;
        want(read.problems.is_empty() && read.warnings.is_empty(), || format!("it is said: {:?} {:?}", read.problems, read.warnings))?;
        let same = |what: &str, read: String, wrote: String| want(read == wrote, || format!("its {what}: read\n  {read}\nwritten\n  {wrote}"));
        same("name", read.name, says.name.clone())?;
        same("version", read.version, says.version.to_string())?;
        same("dependencies", format!("{:?}", read.deps), format!("{:?}", says.deps))?;
        same("features", format!("{:?}", read.features.into_iter().collect::<Vec<_>>()), format!("{:?}", says.features))?;
        let release = read.profiles.get("release").map(|p| (p.backend, p.sample, p.cfg.clone()));
        same("release profile", format!("{release:?}"), format!("{:?}", says.release.clone().map(|(b, s, c)| (Some(b), Some(s), c))))?;
        same("jobs", format!("{:?}", read.build.jobs), format!("{:?}", says.jobs))?;
        same("lints", format!("{:?}", read.lint.deny), format!("{:?}", says.deny))
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Three quotes in a row are characters like any other in a string of the
/// other quote. A manifest's reader counts them wherever they are on a line,
/// and takes all that follows for a string of many lines.
#[test]
#[ignore = "known bug: three quotes in a row in a string of an Idyll.toml are taken to open a string of many lines"]
fn known_bug_three_quotes_in_a_string_open_nothing() {
    let dir = crate::scratch("three-quotes");
    let mut wrong = Vec::new();
    for (written, path) in [("\"'''\"", "'''"), ("'\"\"\"'", "\"\"\"")] {
        crate::write(&dir.join("Idyll.toml"), &format!("[dependencies]\nA = {{ path = {written} }}\n\n[build]\njobs = 3\n"));
        let read = Manifest::load(&dir).unwrap().unwrap();
        let source = read.deps.first().map(|d| d.source.clone());
        if !read.problems.is_empty() || source != Some(DepSource::Path(path.into())) || read.build.jobs != Some(3) {
            wrong.push(format!("{written}: {:?}, from {source:?}, with {:?} jobs", read.problems, read.build.jobs));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

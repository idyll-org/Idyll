//! The driver's package model (`idyll-driver`: `package.rs`, `semver.rs`,
//! `lock.rs`, `workspace.rs`, and `pipeline.rs`'s `discover_with` and
//! `configure`), written out as IdyllBoot/'s `Driver.idl` writes it, for
//! `tests/boot.rs` to compare: each case a file that says what to do, as
//! `IdyllBoot manifest|semver|lock|workspace|resolve` reads it; and the
//! packages the cases are about, written afresh under a directory of the
//! test's own (`tree`), those of the driver's own tests among them.

use idyll::lock::Lock;
use idyll::package::{DepSource, Dependency, Manifest, ProfileConfig};
use idyll::semver::{Req, Version};
use idyll::workspace::{Selection, Workspace};
use idyll::{Profile, Resolved};
use std::path::{Path, PathBuf};

/// The lines of `text` that say something, trimmed.
fn saying(text: &str) -> Vec<&str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

fn listed(xs: &[String]) -> String {
    format!("[{}]", xs.join(", "))
}

fn dep_dump(d: &Dependency) -> String {
    let source = match &d.source {
        DepSource::Path(p) => format!("path {}", p.display()),
        DepSource::Git { url, reference } => format!(
            "git {url}{} source {}",
            reference.written().map(|w| format!(" {w}")).unwrap_or_default(),
            idyll::lock::source_id(&d.source).expect("a git source has an id")
        ),
    };
    format!("{} {source} features {} default-features {}", d.name, listed(&d.features), d.default_features)
}

/// A manifest, a line a thing (`Manifests.manifestDump`).
pub fn manifest_dump(m: &Manifest) -> String {
    let mut out = vec![format!("name {}", m.name), format!("version {}", m.version), format!("package {}", m.is_package)];
    out.extend(m.deps.iter().map(|d| format!("dep {}", dep_dump(d))));
    out.extend(m.features.iter().map(|(k, v)| format!("feature {k} {}", listed(v))));
    let mut profiles: Vec<_> = m.profiles.iter().collect();
    profiles.sort_by(|a, b| a.0.cmp(b.0));
    for (k, p) in profiles {
        out.push(format!(
            "profile {k} backend {} sample {} cfg {}",
            p.backend.map_or("-", |b| b.name()),
            p.sample.map_or("-".to_string(), |s| s.to_string()),
            listed(&p.cfg)
        ));
    }
    if let Some(w) = &m.workspace {
        out.push(format!(
            "workspace members {} exclude {} default-members {} version {}",
            listed(&w.members),
            listed(&w.exclude),
            listed(&w.default_members),
            w.version.as_deref().unwrap_or("-")
        ));
        out.extend(w.deps.iter().map(|d| format!("workspace-dep {}", dep_dump(d))));
    }
    if m.build != Default::default() {
        out.push(format!(
            "build jobs {} parallel-parts {}",
            m.build.jobs.map_or("-".to_string(), |n| n.to_string()),
            m.build.parallel_parts.map_or("-", |p| if p { "true" } else { "false" })
        ));
    }
    out.extend(m.warnings.iter().map(|w| format!("warning {w}")));
    out.extend(m.problems.iter().map(|p| format!("problem {p}")));
    out.join("\n")
}

/// `manifest`: the manifest of the directory the case names.
pub fn manifest_case(text: &str) -> String {
    match Manifest::load(Path::new(text.trim())) {
        Ok(Some(m)) => manifest_dump(&m),
        Ok(None) => "(none)".to_string(),
        Err(e) => format!("error {e}"),
    }
}

fn or_none<T: std::fmt::Display>(x: Option<T>) -> String {
    x.map_or("none".to_string(), |x| x.to_string())
}

/// `semver`: each line read as a version and as a requirement, then how
/// the versions compare, what each requirement takes of them, and how the
/// requirements meet.
pub fn semver_case(text: &str) -> String {
    let texts = saying(text);
    let vs: Vec<Version> = texts.iter().filter_map(|t| Version::parse(t)).collect();
    let rs: Vec<Req> = texts.iter().filter_map(|t| Req::parse(t)).collect();
    let mut out = Vec::new();
    for t in &texts {
        out.push(format!("version {t}: {}", or_none(Version::parse(t))));
        out.push(format!("req {t}: {}", or_none(Req::parse(t))));
    }
    for a in &vs {
        for b in &vs {
            out.push(format!("compare {a} {b}: {}", a.cmp(b) as i32));
        }
    }
    for r in &rs {
        out.push(format!("allows {r}:{}", vs.iter().filter(|v| r.allows(v)).map(|v| format!(" {v}")).collect::<String>()));
        out.push(format!("best {r}: {}", or_none(r.best(&vs))));
        let (a, b) = r.least.breaking();
        out.push(format!("breaking {r}: {a} {b}"));
    }
    for a in &rs {
        for b in &rs {
            out.push(format!(
                "meet {a} {b}: {} {}",
                if a.compatible_with(b) { "compatible" } else { "apart" },
                a.strictest(b)
            ));
        }
    }
    out.join("\n")
}

fn locked_dump(p: &idyll::lock::Locked) -> String {
    format!("entry {} | {} | {} | {} | {}", p.name, p.source, p.rev, p.tree, p.version.as_deref().unwrap_or("-"))
}

/// `lock`: a lockfile's entries, what inserting each in turn leaves, how
/// each source reads in a message, and the file written again.
pub fn lock_case(text: &str) -> String {
    let lock = Lock::parse(text);
    let mut inserted = Lock::default();
    for p in &lock.packages {
        inserted.insert(p.clone());
    }
    let mut out: Vec<String> = lock.packages.iter().map(locked_dump).collect();
    out.push(format!("inserted {}", inserted.packages.len()));
    out.extend(inserted.packages.iter().map(locked_dump));
    out.extend(lock.packages.iter().map(|p| format!("describes {}: {}", p.source, idyll::lock::describes(&p.source))));
    out.extend(lock.packages.iter().map(|p| {
        format!("find {} {}: {}", p.name, p.source, inserted.find(&p.name, &p.source).map_or("none", |q| q.rev.as_str()))
    }));
    out.push("rendered".to_string());
    format!("{}\n{}", out.join("\n"), inserted.render())
}

fn workspace_dump(ws: &Workspace) -> String {
    let mut out = vec![format!("workspace {} package {}", ws.root.display(), ws.manifest.is_package)];
    out.extend(ws.members.iter().map(|m| format!("  member {} {}", m.name, m.dir.display())));
    out.push(format!("  default {}", ws.default_members.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ")));
    out.join("\n")
}

fn selection(words: &[&str]) -> Selection {
    let mut sel = Selection::default();
    let mut i = 0;
    while i < words.len() {
        match (words[i], words.get(i + 1)) {
            ("-p", Some(name)) => {
                sel.packages.push(name.to_string());
                i += 1;
            }
            ("--workspace", _) => sel.workspace = true,
            ("--exclude", Some(name)) => {
                sel.exclude.push(name.to_string());
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    sel
}

/// `workspace`: each line a workspace found, loaded, a selection, or a
/// member added to a manifest's text.
pub fn workspace_case(text: &str) -> String {
    let line = |line: &str| -> String {
        let words: Vec<&str> = line.split(' ').collect();
        match words.as_slice() {
            ["find", path] => format!(
                "find {path}\n{}",
                match Workspace::find(Path::new(path)) {
                    Err(e) => format!("error {e}"),
                    Ok(None) => "none".to_string(),
                    Ok(Some(ws)) => workspace_dump(&ws),
                }
            ),
            ["load", path] => format!(
                "load {path}\n{}",
                match Workspace::load(Path::new(path)) {
                    Err(e) => format!("error {e}"),
                    Ok(ws) => workspace_dump(&ws),
                }
            ),
            ["select", path, rest @ ..] => format!(
                "select {path} {}\n{}",
                rest.join(" "),
                match selection(rest).select(Path::new(path)) {
                    Err(e) => format!("error {e}"),
                    Ok(sd) => {
                        let paths: Vec<String> = sd.paths.iter().map(|p| p.display().to_string()).collect();
                        let one = match sd.one("run") {
                            Ok(p) => p.display().to_string(),
                            Err(e) => format!("error {e}"),
                        };
                        let ignored = match &sd.workspace {
                            Some(ws) => format!(
                                "\nignored-profiles {}",
                                ws.ignored_profiles(&sd.paths).iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" ")
                            ),
                            None => String::new(),
                        };
                        format!("selected {}\none {one}{ignored}", paths.join(" "))
                    }
                }
            ),
            ["add-member", file, member] => format!(
                "add-member {file} {member}\n{}",
                match std::fs::read_to_string(file) {
                    Ok(text) => idyll::workspace::add_member(&text, member),
                    Err(e) => format!("error {e}"),
                }
            ),
            _ => format!("(not a line: {line})"),
        }
    };
    saying(text).into_iter().map(line).collect::<Vec<_>>().join("\n")
}

fn diag_dump(d: &idyll::package::Diagnostic) -> String {
    format!("error {}\n  file {}\n  label {}", d.msg, d.filename, d.label)
}

/// `resolve`: where a build of the entries keeps its lockfile, how its
/// profile runs, then what stopped it, or its warnings, its packages in
/// order, the ones asked for and the flags each is built with.
pub fn resolve_case(text: &str) -> String {
    let mut entries: Vec<PathBuf> = Vec::new();
    let mut config = idyll::pipeline::BuildConfig::default();
    let mut profile = Profile::Debug;
    for line in saying(text) {
        match line.split(' ').collect::<Vec<_>>().as_slice() {
            ["entry", p] => entries.push(PathBuf::from(p)),
            ["feature", f] => config.features.push(f.to_string()),
            ["no-default-features"] => config.no_default_features = true,
            ["all-features"] => config.all_features = true,
            ["release"] => profile = Profile::Release,
            ["cfg", f] => config.cfg.push(f.to_string()),
            _ => {}
        }
    }
    let first = entries.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    let resolved = Resolved::resolve(profile, &first, ProfileConfig::default());
    config.profile = resolved;
    let lock_dir = idyll::lock::dir_for(&first);
    let head = format!(
        "lock-dir {}\nbackend {} named {} sample {}",
        lock_dir.display(),
        resolved.backend.name(),
        resolved.backend_named,
        resolved.sample
    );
    let refs: Vec<&Path> = entries.iter().map(PathBuf::as_path).collect();
    let mut resolver = idyll::package::Resolver::for_entry(&lock_dir);
    let mut graph = match idyll::pipeline::discover_with(&refs, &mut resolver) {
        Err(d) => return format!("{head}\n{}", diag_dump(&d)),
        Ok(g) => g,
    };
    let mut out = vec![head];
    out.extend(graph.warnings().iter().map(|w| format!("warning {w}")));
    for p in &graph.packages {
        out.push(format!(
            "package {} {} version {} origin {}\n  root {}",
            p.id,
            p.name,
            p.version.as_deref().unwrap_or("-"),
            p.origin,
            p.root.display()
        ));
        for m in &p.modules {
            let path = if m.path.is_empty() { "-".to_string() } else { m.path.join(".") };
            out.push(format!("  module {path} {} {} {}", m.name, m.file, m.text.len()));
        }
        for ((id, name), ask) in p.deps.iter().zip(&p.dep_names).zip(&p.dep_features) {
            out.push(format!(
                "  dep {id} as {name} features {} default-features {}",
                listed(&ask.features),
                ask.default_features
            ));
        }
        out.extend(p.features.iter().map(|(k, v)| format!("  feature {k} {}", listed(v))));
    }
    out.push(format!("order {}", graph.order().iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ")));
    out.push(format!("roots {}", graph.roots().iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ")));
    match idyll::pipeline::configure(&mut graph, &config, &first, false) {
        Ok(()) => {
            for p in &graph.packages {
                let flags: Vec<String> = p.cfg.flags.iter().cloned().collect();
                out.push(format!("flags {} {} test {}", p.id, listed(&flags), p.cfg.test));
            }
        }
        Err(d) => out.push(format!("configure {}", diag_dump(&d))),
    }
    out.join("\n")
}

// --- the packages ---------------------------------------------------------------

/// Write `text` to `path`, making the directories it needs.
pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a file in a directory")).expect("a directory");
    std::fs::write(path, text).expect("a file");
}

/// A package of one module.
fn package(dir: &Path, manifest: &str, module: &str, text: &str) {
    write(&dir.join("Idyll.toml"), manifest);
    write(&dir.join("src").join(module), text);
}

/// The packages of the driver's tests (`idyll-driver/tests/common`'s
/// `fixtures`, `packages.rs`, `dependencies.rs`, `workspace.rs`, `cfg.rs`),
/// and corners of manifests, modules, workspaces and features, written
/// under `dir`.
pub fn tree(dir: &Path) {
    macros(&dir.join("macros"));
    derives(&dir.join("derives"));
    let w = |rel: &str, text: &str| write(&dir.join(rel), text);
    // common::fixtures
    w("common/App/Idyll.toml", "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n");
    w("common/App/src/Main.idl", "use Util (double, scale, sum)\n\nnums : List Int\nnums = #[1, 2, 3, 4, 5]\n\nsum (scale 3 (Util.map double nums))\n");
    w("common/Util/Idyll.toml", "[package]\nname = \"Util\"\nversion = \"0.2.0\"\n");
    w("common/Util/src/Lib.idl", "@pub double : Int -> Int\ndouble x = x * 2\n");
    w("common/Layers/Idyll.toml", "[package]\nname = \"Layers\"\nversion = \"0.1.0\"\n");
    w("common/Layers/src/Alpha.idl", "use Layers.Zeta (halve, wrap)\n\ntwentyOne : Int\ntwentyOne = halve 42\n");
    w("common/Layers/src/Main.idl", "use Layers.Alpha (describe, twentyOne)\n\ndescribe 20 + twentyOne\n");
    w("common/Layers/src/Zeta.idl", "halve : Int -> Int\nhalve n = n / 2\n");
    // packages.rs
    package(&dir.join("two/Util"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n", "Lib.idl", "@pub one : Int\none = 1\n");
    package(&dir.join("two/App"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n", "Main.idl", "Util.one\n");
    w("plain/Plain/Idyll.toml", "[package]\nname = \"Plain\"\n");
    w("plain/Plain/src/Helpers.idl", "a : Int -> Int\na x = x\n");
    w("plain/Plain/src/Lib.idl", "use Helpers (a)\n\nd : Int\nd = a 1\n");
    package(&dir.join("plain/User"), "[package]\nname = \"User\"\n\n[dependencies]\nPlain = { path = \"../Plain\" }\n", "Main.idl", "use Plain (d)\n\nd\n");
    package(
        &dir.join("chosen"),
        "[package]\nname = \"Chosen\"\n\n[profile.debug]\nbackend = \"glade\"   # what it would be anyway\n\n[profile.release]\nnative = true\n",
        "Main.idl",
        "1\n",
    );
    w("reexport/shapes/Idyll.toml", "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n");
    w("reexport/shapes/src/Lib.idl", "@pub use Shapes.Kinds (Shape, area)\n");
    w("reexport/shapes/src/Kinds.idl", "@pub data Shape = Square Int | Rect Int Int\n");
    package(&dir.join("reexport/app"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = { path = \"../shapes\" }\n", "Main.idl", "use Shapes (area)\n");
    package(
        &dir.join("twoshapes/app"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = { path = \"../shapes\" }\nFigures = { path = \"../figures\" }\n",
        "Main.idl",
        "1\n",
    );
    package(&dir.join("twoshapes/shapes"), "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n", "Lib.idl", "@pub data Shape = Square Int\n");
    package(&dir.join("twoshapes/figures"), "[package]\nname = \"Figures\"\nversion = \"0.1.0\"\n", "Lib.idl", "@pub data Shape = Circle Int\n");
    let std_manifest = |name: &str, deps: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{deps}");
    package(&dir.join("stdname/rogue"), &std_manifest("Std", ""), "Lib.idl", "data Void\n");
    package(&dir.join("stdname/mid"), &std_manifest("Mid", "Rogue = { path = \"../rogue\" }\n"), "Lib.idl", "@pub\none : Int\none = 1\n");
    package(&dir.join("stdname/app"), &std_manifest("App", "Mid = { path = \"../mid\" }\n"), "Main.idl", "1\n");
    package(&dir.join("stdname/other"), &std_manifest("Other", ""), "Lib.idl", "data Void\n");
    package(&dir.join("stdname/alias"), &std_manifest("Alias", "Std = { path = \"../other\" }\n"), "Main.idl", "1\n");
    // dependencies.rs
    package(&dir.join("paths/util"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n", "Lib.idl", "@pub answer : Int\nanswer = 42\n");
    package(&dir.join("paths/app"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../util\" }\n", "Main.idl", "use Util (answer)\n\nanswer\n");
    w(
        "git/every/Idyll.toml",
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { git = \"https://e.com/a\" }\nb = { git = \"https://e.com/b\", branch = \"dev\" }\nc = { git = \"https://e.com/c\", tag = \"v1\" }\nd = { git = \"https://e.com/d\", rev = \"abc123\" }\n",
    );
    w("git/conflict/Idyll.toml", "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { git = \"https://e.com/a\", branch = \"main\", tag = \"v1\" }\n");
    w("git/version/Idyll.toml", "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { git = \"https://e.com/a\", version = \"1.2.0\" }\n");
    package(
        &dir.join("git/app"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nGreet = { git = \"/nowhere/repo\", tag = \"v1.0.0\" }\n",
        "Main.idl",
        "use Greet (greeting)\n\ngreeting\n",
    );
    package(
        &dir.join("git/after"),
        "[package]\nname = \"After\"\n\n[dependencies]\nMissing = { path = \"../nope\" }\nGreet = { git = \"/nowhere/repo\" }\n",
        "Main.idl",
        "1\n",
    );
    w("git/ws/Idyll.toml", "[workspace]\nmembers = [\"one\", \"two\"]\n");
    for (member, name) in [("one", "One"), ("two", "Two")] {
        package(
            &dir.join("git/ws").join(member),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\nGreet = {{ git = \"/nowhere/{member}\", tag = \"v1.0.0\" }}\n"),
            "Lib.idl",
            "@pub said : Int\nsaid = 1\n",
        );
    }
    // workspace.rs
    for variant in ["shop", "members", "stray", "excluded", "defaults", "profiles", "inherit"] {
        shop(&dir.join("ws").join(variant));
    }
    let ws = dir.join("ws");
    write(&ws.join("members/vendor/extra/Idyll.toml"), "[package]\nname = \"Extra\"\n");
    write(&ws.join("members/vendor/extra/src/Lib.idl"), "@pub one : Int\none = 1\n");
    write(
        &ws.join("members/app/Idyll.toml"),
        "[package]\nname = \"App\"\n\n[dependencies]\nUtil = { workspace = true }\nText = { workspace = true }\nExtra = \"../vendor/extra\"\n",
    );
    std::fs::create_dir_all(ws.join("members/libs/notes")).expect("a directory");
    for v in ["stray", "excluded"] {
        package(&ws.join(v).join("stray"), "[package]\nname = \"Stray\"\n", "Main.idl", "1\n");
    }
    let root = std::fs::read_to_string(ws.join("excluded/Idyll.toml")).expect("the root");
    write(&ws.join("excluded/Idyll.toml"), &root.replace("[workspace.package]", "exclude = [\"stray\"]\n\n[workspace.package]"));
    write(&ws.join("defaults/Idyll.toml"), &root.replace("[workspace.package]", "default-members = [\"app\"]\n\n[workspace.package]"));
    write(
        &ws.join("profiles/app/Idyll.toml"),
        "[package]\nname = \"App\"\n\n[dependencies]\nUtil = { workspace = true }\nText = { workspace = true }\n\n[profile.release]\nbackend = \"silo\"\n",
    );
    write(&ws.join("inherit/app/Idyll.toml"), "[package]\nname = \"App\"\n\n[dependencies]\nhttp = { workspace = true }\n");
    write(&ws.join("lone/Idyll.toml"), "[package]\nname = \"Lone\"\nversion.workspace = true\n");
    write(&ws.join("lone/src/Main.idl"), "1\n");
    write(&ws.join("init/shop/Idyll.toml"), "[workspace]\nmembers = [\"app\", \"libs/*\"]\n");
    for (rel, name) in [("app", "App"), ("libs/util", "Util"), ("libs/text", "Text")] {
        package(&ws.join("init/shop").join(rel), &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"), "Main.idl", "1\n");
    }
    for (name, body) in [("a", "@pub fa : Int -> Int\nfa x = x + 1\n"), ("b", "@pub fb : Int -> Int\nfb x = x * 100\n")] {
        package(&ws.join("siblings").join(name), &format!("[package]\nname = \"{}\"\n", name.to_uppercase()), "Lib.idl", body);
    }
    package(&ws.join("siblings/app"), "[package]\nname = \"App\"\n\n[dependencies]\nA = { path = \"../a\" }\nB = { path = \"../b\" }\n", "Main.idl", "1\n");
    // cfg.rs
    let features = dir.join("features");
    let shapes = |at: &Path, manifest: &str| package(at, manifest, "Lib.idl", "@pub\nshape : String\nshape = \"round\"\n");
    shapes(
        &features.join("Shapes"),
        "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n\n[features]\ndefault = [\"round\"]\nround = []\nfancy = [\"round\"]   # fancy turns round on too\nloud = []\n",
    );
    shapes(&features.join("Rnd"), "[package]\nname = \"Shapes\"\n\n[features]\ndefault = [\"rnd\"]\nround = []\n");
    for (name, target, dep) in [
        ("Plain", "Shapes", "{ path = \"../Shapes\" }"),
        ("Fancy", "Shapes", "{ path = \"../Shapes\", features = [\"fancy\", \"loud\"], default-features = false }"),
        ("Fancier", "Shapes", "{ path = \"../Shapes\", features = [\"fancy\"], default-features = false }"),
        ("Square", "Shapes", "{ path = \"../Shapes\", default-features = false }"),
        ("Typo", "Shapes", "{ path = \"../Shapes\", features = [\"fncy\"] }"),
        ("Default", "Shapes", "{ path = \"../Shapes\", features = [\"default\"] }"),
        ("Rounded", "Rnd", "{ path = \"../Rnd\" }"),
        ("Unrounded", "Rnd", "{ path = \"../Rnd\", default-features = false }"),
    ] {
        package(
            &features.join(name),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{target} = {dep}\n"),
            "Main.idl",
            "use Shapes (shape)\n\nshape\n",
        );
    }
    package(
        &features.join("Loud"),
        "[package]\nname = \"Loud\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = { path = \"../Shapes\", features = [\"loud\"] }\n",
        "Lib.idl",
        "@pub x : Int\nx = 1\n",
    );
    package(
        &features.join("Both"),
        "[package]\nname = \"Both\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = { path = \"../Shapes\", default-features = false }\nLoud = { path = \"../Loud\" }\n",
        "Main.idl",
        "1\n",
    );
    package(&features.join("Solo"), "[package]\nname = \"Solo\"\n\n[features]\ndefault = [\"round\"]\nround = []\nfancy = [\"round\"]\nloud = []\n", "Main.idl", "1\n");
    package(
        &features.join("Flags"),
        "[package]\nname = \"Flags\"\nversion = \"0.1.0\"\n\n[profile.release]\ncfg = \"fast, feature=gpu\"\nbackend = \"glade\"\n",
        "Main.idl",
        "1\n",
    );
    package(
        &features.join("Listed"),
        "[package]\nname = \"Listed\"\n\n[profile.debug]\ncfg = [\"fast\", \"feature = \\\"gpu\\\"\", \"a, b\"]\nprofile = true\n\n[profile.release]\ncfg = \"x\"\ncfg = \"y = \\\"z\\\" ,, w\"\nprofile = maybe\n",
        "Main.idl",
        "1\n",
    );
    package(&features.join("Helper"), "[package]\nname = \"Helper\"\nversion = \"0.1.0\"\n", "Lib.idl", "@pub place : String\nplace = \"helper\"\n");
    package(
        &features.join("Tested"),
        "[package]\nname = \"Tested\"\nversion = \"0.1.0\"\n\n[dependencies]\nHelper = { path = \"../Helper\" }\n",
        "Main.idl",
        "1\n",
    );
    package(
        &features.join("Cycle"),
        "[package]\nname = \"Cycle\"\n\n[features]\na = [\"b\"]\nb = [\"a\", \"c\"]\nc = []\ndefault = [\"a\"]\n",
        "Main.idl",
        "1\n",
    );
    package(&features.join("Undeclared"), "[package]\nname = \"Undeclared\"\n\n[features]\na = [\"zz\"]\n", "Main.idl", "1\n");
    corners(&dir.join("corners"));
    parted(&dir.join("parted"));
}

/// `parted/`: `Util`, a package of three parts, each with match patterns
/// (`Nats`, its first, `Extra`, which uses it, and its root's, `Lib`, always
/// last), and `App`, which matches on all of them: what a package of parts
/// gives its dependents is every part's (`packages::merge`, IdyllBoot/'s
/// `mergeOnto`).
fn parted(dir: &Path) {
    let w = |rel: &str, text: &str| write(&dir.join(rel), text);
    w("Util/Idyll.toml", "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n");
    w("Util/src/Nats.idl", "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n@pub\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n");
    w(
        "Util/src/Extra.idl",
        "use Util.Nats (Nat)\nuse Util.Nats.Nat.*\n\n@pub\n@match_pattern\nfour : Nat\nfour = S (S (S (S Z)))\n\n@pub\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n",
    );
    w("Util/src/Lib.idl", "use Util.Nats (Nat)\nuse Util.Nats.Nat.*\nuse Util.Extra (four)\n\n@pub\n@match_pattern\nthree : Nat\nthree = S (S (S Z))\n");
    w("App/Idyll.toml", "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n");
    w(
        "App/src/Main.idl",
        "use Util (three)\nuse Util.Nats (Nat, two)\nuse Util.Nats.Nat.*\nuse Util.Extra (four, succ2)\n\n\
         name : Nat -> String\nname Z = \"zero\"\nname two = \"two\"\nname three = \"three\"\nname four = \"four\"\n\
         name (succ2 n) = \"many\"\nname (S n) = \"one\"\n\n\
         main : () -> () ! Console\n\
         main u = writeLine (name Z ++ \", \" ++ name (S Z) ++ \", \" ++ name two ++ \", \" ++ name three ++ \", \" ++ name four ++ \", \" ++ name (S four))\n",
    );
}

/// `macros/`: `Macros`, a package of macros (`tests/macros.rs`'s, and
/// more), and a package of each program that calls them, or calls none or
/// a macro of its own: what `expand_cases` builds.
fn macros(dir: &Path) {
    package(&dir.join("Macros"), "[package]\nname = \"Macros\"\nversion = \"0.1.0\"\n", "Lib.idl", MACROS_LIB);
    for (name, text) in MACRO_PROGRAMS {
        package(&dir.join(name), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nMacros = { path = \"../Macros\" }\n", "Main.idl", text);
    }
}

/// `expand` cases: a build of each package of `macros/`.
pub fn expand_cases(dir: &Path) -> Vec<(String, String)> {
    let at = dir.join("macros");
    let mut out = vec![(case_name("expand", dir, &at.join("Macros")), format!("entry {}\n", at.join("Macros").display()))];
    for (name, _) in MACRO_PROGRAMS {
        out.push((case_name("expand", dir, &at.join(name)), format!("entry {}\n", at.join(name).display())));
    }
    out
}

/// The macros of `macros/Macros`.
const MACROS_LIB: &str = r#"
use Std.Macro (TokenTree, Expand, Loc, quote)
use Std.Macro.TokenTree.*
use Std.Macro.Datum (Sym, Rec, Tag)
use Std.Macro.Loc.*
use Std.Macro as M
use Std.Collections.List as L
use Std.String as S

-- `vec![a, b, c]`: the list of them
@pub
vec : List TokenTree -> List TokenTree ! Expand
vec ts = consed (M.splitOn "," ts)

consed : List (List TokenTree) -> List TokenTree
consed Nil = M.name "Nil" :: Nil
consed (Nil :: Nil) = M.name "Nil" :: Nil
consed (x :: rest) = M.parens x :: M.punct "::" :: consed rest

-- `twice!(e)`: `vec![e, e]`, which is expanded in turn
@pub
twice : List TokenTree -> List TokenTree ! Expand
twice ts = M.name "vec" :: M.punct "!" :: Group M.Delim.Bracket (L.append ts (M.punct "," :: ts)) Nowhere :: Nil

-- `consts! { a = 1; b = 2 }`: `a : Int` and `a = 1`, and so on, each
-- declared where the call is
@pub
consts : List TokenTree -> List TokenTree ! Expand
consts ts = declaredAll (M.splitOn ";" ts)

declaredAll : List (List TokenTree) -> List TokenTree ! Expand
declaredAll Nil = Nil
declaredAll (d :: rest) = L.append (declared d) (declaredAll rest)

declared : List TokenTree -> List TokenTree ! Expand
declared (Word n at :: Punct "=" eq :: value) = M.punct "@pub" :: M.punct ";" :: Word n at :: M.punct ":" :: M.name "Int" :: M.punct ";" :: Word n at :: Punct "=" eq :: L.append value (M.punct ";" :: Nil)
declared Nil = Nil
declared (t :: rest) = M.failAt (M.spanOf t) "expected name = value"

-- `remember! { x = 5 }` leaves `x` defined; `recall!(x)` is what it was
-- defined as, wherever in the package the two are
@pub
remember : List TokenTree -> List TokenTree ! Expand
remember (Word n at :: Punct "=" eq :: Num v nat :: Nil) = let u = M.defineAs n v in Nil
remember ts = M.fail "expected name = number"

@pub
recall : List TokenTree -> List TokenTree ! Expand
recall (Word n at :: Nil) = case M.lookupAs n of
  Ok v -> Num v at :: Nil
  Err why -> M.failAt at why
recall ts = M.fail "expected a name"

-- `named!(go)`: a name no other expansion has, as a string
@pub
named : List TokenTree -> List TokenTree ! Expand
named (Word n at :: Nil) = Str (M.fresh n) Nowhere :: Nil
named ts = M.fail "expected a name"

-- `noisy!(e)`: `e`, with a warning
@pub
noisy : List TokenTree -> List TokenTree ! Expand
noisy ts = let u = M.warn "noisy" in ts

-- what a block laid out by indentation comes to: how many items it has
@pub
items : List TokenTree -> List TokenTree ! Expand
items (Laid xs at :: Nil) = Num (L.length xs) at :: Nil
items (t :: rest) = items rest
items Nil = M.fail "expected a laid-out block"

-- `square!(e)`: `e * e`, written with `quote!`
@pub
square : List TokenTree -> List TokenTree ! Expand
square ts = quote! { ($ts) * ($ts) }

-- `getter! { name = 3 }`: `get_name : Int` returning it, from a quote with a
-- name made up and one passed through
@pub
getter : List TokenTree -> List TokenTree ! Expand
getter (Word n at :: Punct "=" eq :: value) = let g = Word ("get_" ++ n) at in quote! { @pub; $g : Int; $g = $(value) }
getter ts = M.fail "expected name = value"

-- `pair!(a, b)`: the pattern or expression `(a, b)`
@pub
pair : List TokenTree -> List TokenTree ! Expand
pair ts = case M.splitOn "," ts of
  (a :: b :: Nil) -> quote! { ($a, $b) }
  _ -> M.fail "expected two"

-- `labels!(a, b)`: a string of fresh names, one for each, through `L.map`,
-- whose effects are a variable
@pub
labels : List TokenTree -> List TokenTree ! Expand
labels ts = Str (S.join " " (L.map (\(t : TokenTree) -> M.fresh (M.text t)) (L.filter (\(t : TokenTree) -> M.isPunct "," t == False) ts))) Nowhere :: Nil

-- `doubler! {}`: declares the pattern macro `twice`
@pub
doubler : List TokenTree -> List TokenTree ! Expand
doubler ts = Code "-- written by doubler!\n\nmacro twice where\n  ($x:tt) => $x + $x\n" :: Nil

-- `typed! { k = 7 }`: `k : Int` and `k = 7`, made up and passed through
@pub
typed : List TokenTree -> List TokenTree ! Expand
typed (Word n at :: Punct "=" eq :: value) = Code "@pub" :: M.punct ";" :: Word n at :: Code ": Int" :: M.punct ";" :: Word n at :: Code "=" :: value
typed ts = M.fail "expected name = value"

-- `dollar!()`: a string with a `$` in it, which is not a hole
@pub
dollar : List TokenTree -> List TokenTree ! Expand
dollar ts = Str "a \${b}" Nowhere :: Nil

@pub
notAMacro : Int
notAMacro = 3

-- `same!(..)`: what it is given, as it was
@pub
same : List TokenTree -> List TokenTree ! Expand
same ts = ts

-- `flood!()`: more words than a package's macros may write (2^18)
@pub
flood : List TokenTree -> List TokenTree ! Expand
flood ts = Code (doubled "x " 18) :: Nil

@terminating
doubled : String -> Int -> String
doubled s n = if n <= 0 then s else doubled (s ++ s) (n - 1)

-- `spin!()`: never done in the steps a macro may take
@pub
spin : List TokenTree -> List TokenTree ! Expand
spin ts = let n = countDown 1000000000 in ts

@terminating
countDown : Int -> Int
countDown n = if n <= 0 then 0 else countDown (n - 1)

-- `bad!()`: writes what is not Idyll
@pub
bad : List TokenTree -> List TokenTree ! Expand
bad ts = Code "\"never closed" :: Nil

-- `refuse!(..)`: gives up, at its first token, or at the call
@pub
refuse : List TokenTree -> List TokenTree ! Expand
refuse (t :: rest) = M.failAt (M.spanOf t) "not this"
refuse Nil = M.fail "nothing given"

-- `failed!()`: a `Fail` in what it answers
@pub
failed : List TokenTree -> List TokenTree ! Expand
failed ts = Fail "a failed token" Nowhere :: Nil

-- `literals!()`: a token of every kind, made up
@pub
literals : List TokenTree -> List TokenTree ! Expand
literals ts = Group M.Delim.Paren (Real 1.5 Nowhere :: Punct "+" Nowhere :: Real 2.0 Nowhere :: Punct "<" Nowhere :: Real 4.0 Nowhere :: Punct "," Nowhere :: Word "Std.Char.code" Nowhere :: Chr 'a' Nowhere :: Punct "," Nowhere :: Str "q\"u\\o\$te\n" Nowhere :: Punct "," Nowhere :: Num 42 Nowhere :: Nil) Nowhere :: Nil

-- `block!(..)`: a block laid out by indentation, written back as braces
@pub
block : List TokenTree -> List TokenTree ! Expand
block ts = Laid ((Word "x" Nowhere :: Punct "=" Nowhere :: Num 1 Nowhere :: Nil) :: (Word "y" Nowhere :: Punct "=" Nowhere :: Num 2 Nowhere :: Nil) :: Nil) Nowhere :: ts

-- `again!(..)`: a call of `same!` around what it is given
@pub
again : List TokenTree -> List TokenTree ! Expand
again ts = M.name "same" :: M.punct "!" :: Group M.Delim.Paren ts Nowhere :: Nil

-- `wrote! {}`: declarations with names made up from where something is
-- written in them (`_ = e`, a lambda's binder, a section, an instance
-- with no name of its own, a derived one), each where the file it wrote
-- puts it
@pub
wrote : List TokenTree -> List TokenTree ! Expand
wrote ts = Code "-- written by wrote!\n\n@derive(PartialEq)\ndata P = Mk Int\n\ntrait Size (a : Type) where\n  size : a -> Int\n\ninstance Size P where\n  size p = let _ = p in (\\(a, b) -> a + b) (1, 2) + (+ 0) 1\n" :: Nil
"#;

/// The programs of `macros/`, each a package that depends on `Macros`.
const MACRO_PROGRAMS: &[(&str, &str)] = &[
    ("vec", "use Macros (vec)\n\nvec![1, 2 + 3, 4]\n"),
    ("vec-empty", "use Macros (vec)\n\n(vec![] : List Int)\n"),
    ("twice", "use Macros (twice, vec)\n\ntwice!(7)\n"),
    ("consts", "use Macros (consts)\n\nconsts! { a = 1; b = a + 1 }\n\na + b\n"),
    ("recall", "use Macros (remember, recall)\n\nrecall!(x) + 1\n\nremember! { x = 41 }\n"),
    ("recall-never", "use Macros (recall)\n\nrecall!(y)\n"),
    ("named", "use Macros (named)\n\n(named!(go), named!(go))\n"),
    ("items", "use Macros (items)\n\nitems!(\n  case 1 of\n    1 -> 2\n    _ -> 3\n  )\n"),
    ("noisy", "use Macros (noisy)\n\nnoisy!(1)\n"),
    ("consts-wrong", "use Macros (consts)\n\nconsts! { a = 1; 2 }\n\na\n"),
    ("no-macro", "main = vec![1]\n"),
    ("not-a-macro", "use Macros (notAMacro)\n\nnotAMacro!(1)\n"),
    ("vec-unclosed", "use Macros (vec)\n\nvec![)]\n"),
    ("not-a-call", "f : Int -> Int\nf x = x + 1\n\nf 1\n"),
    ("square", "use Macros (square)\n\nsquare!(2 + 1)\n"),
    ("getter", "use Macros (getter)\n\ngetter! { answer = 6 * 7 }\n\nget_answer\n"),
    ("pair", "use Macros (pair)\n\nf : (Int, Int) -> Int\nf p = case p of\n  pair!(a, b) -> a - b\n\nf (10, 3)\n"),
    ("pair-inside", "use Macros (pair)\n\ng : Maybe (Int, Int) -> Int\ng m = case m of\n  Just pair!(a, b) -> a + b\n  Nothing -> 0\n\ng (Just (1, 2))\n"),
    ("rules", "macro list where\n  () => Nil\n  ($x:term) => $x :: Nil\n  ($x:term, $($rest:term),*) => $x :: list!($($rest),*)\n\n(list![1, 2 + 3, 4] : List Int)\n"),
    ("rules-declare", "macro numbers where\n  ($($n:ident = $v:lit);*) => $(@pub; $n : Int; $n = $v);*\n\nnumbers! { one = 1; two = 2 }\n\none + two\n"),
    ("rules-cfg", "macro numbers where\n  ($($n:ident = $v:lit);*) => $(@cfg(not(fast)); $n : Int; $n = $v);*\n\nnumbers! { one = 1; two = 2 }\n\n@cfg(fast)\none : Int\none = 10\n\none + two\n"),
    ("rules-cfg-on", "@cfg(fast)\nmacro two where\n  ($a:tt $b:tt) => $a + $b\n\nx : Int\nx = 1\n\nx\n"),
    ("rules-none", "macro two where\n  ($a:tt $b:tt) => $a + $b\n\ntwo!(1)\n"),
    ("labels", "use Macros (labels)\n\nlabels!(a, b)\n"),
    ("doubler", "use Macros (doubler)\n\nsix : Int\nsix = twice!(3)\n\ndoubler! {}\n\nsix\n"),
    ("typed", "use Macros (typed)\n\ntyped! { k = 7 }\n\nk\n"),
    ("dollar", "use Macros (dollar)\n\nStd.String.byteLength dollar!()\n"),
    ("same-laid", "use Macros (same)\n\nsame!(\n  case 1 of\n    1 -> 2\n    _ -> 3\n  )\n"),
    ("same-strings", "use Macros (same)\n\nsame!(\"a ${showInt 1} b\" ++ \"c\\td\" ++ Std.String.fromCharArray #['x', '\\n'])\n"),
    ("same-numbers", "use Macros (same)\n\nsame!(0x1F + 0b11 + 0o7 + 1_000 + floor 2.5e1)\n"),
    ("same-nested", "use Macros (same, vec)\n\nsame!(vec![1, 2])\n"),
    ("again", "use Macros (again, vec)\n\nagain!(vec![3] ++ vec![4])\n"),
    ("same-decls", "use Macros (same)\n\nsame! {\n  @pub\n  f : Int -> Int\n  f x = x * 2\n}\n\nf 21\n"),
    ("literals", "use Macros (literals)\n\nliterals!()\n"),
    ("block", "use Macros (block)\n\nf : Int\nf = let block!() in x + y\n\nf\n"),
    ("spin", "use Macros (spin)\n\nspin!(1)\n"),
    ("flood", "use Macros (flood)\n\nflood!()\n"),
    ("bad", "use Macros (bad)\n\nbad!()\n"),
    ("refuse", "use Macros (refuse)\n\n(refuse!(nope here), refuse!())\n"),
    ("failed", "use Macros (failed)\n\nfailed!()\n"),
    ("deep", "macro deep where\n  ($x:tt) => deep!($x)\n\ndeep!(1)\n"),
    ("own", "use Std.Macro (TokenTree, Expand)\n\nmine : List TokenTree -> List TokenTree ! Expand\nmine ts = ts\n\nmine!(1)\n"),
    ("qualified", "use Macros as M\n\nM.vec![5, 6]\n"),
    ("aliased", "use Macros as Ms (vec)\nuse Std.Collections.List as L\n\nL.length (vec![1, 2, 3])\n"),
    ("rules-written-wrong", "macro two\n\nx : Int\nx = 1\n\nx\n"),
    ("rules-twice", "macro two where\n  ($a:tt) => $a\n\nmacro two where\n  ($a:tt) => $a + $a\n\ntwo!(1)\n"),
    ("rules-waiting", "use Macros (doubler, recall, remember)\n\nv : Int\nv = recall!(z) + twice!(1)\n\ndoubler! {}\n\nremember! { z = 3 }\n\nv\n"),
    // names made up from where something is written, in what a macro wrote
    // and in what it passed through, each where the module's file has it
    (
        "places",
        "use Macros (same, wrote)\n\nwrote! {}\n\ng : Int -> Int\ng x = same!(let _ = x in (\\(a, b) -> a + b) (x, 1) + (+ 1) x)\n\n(g 2 + size (P.Mk 3), P.Mk 1 == P.Mk 1)\n",
    ),
];

/// `derives/`: `Derives`, a package of derives written in Idyll
/// (`tests/derives.rs`'s, and corners), `Kit`, which gives some of them on,
/// and a package of each program that uses them: what `derive_cases`
/// builds.
fn derives(dir: &Path) {
    let manifest = |name: &str, deps: &str| {
        let mut m = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
        if !deps.is_empty() {
            m.push_str("\n[dependencies]\n");
        }
        if deps.contains('d') {
            m.push_str("Derives = { path = \"../Derives\" }\n");
        }
        if deps.contains('k') {
            m.push_str("Kit = { path = \"../Kit\" }\n");
        }
        m
    };
    package(&dir.join("Derives"), &manifest("Derives", ""), "Lib.idl", DERIVES_LIB);
    package(&dir.join("Kit"), &manifest("Kit", "d"), "Lib.idl", GIVEN_ON);
    for (name, deps, text) in DERIVE_PROGRAMS {
        package(&dir.join(name), &manifest("App", deps), "Main.idl", text);
    }
    // a derive in a module of a package of several, read in parts
    package(&dir.join("modules"), &manifest("App", "d"), "Main.idl", "use App.Shapes (Shape, countShape)\n\ncountShape\n");
    write(&dir.join("modules/src/Shapes.idl"), "use Derives (Names)\n\n@derive(Names)\n@pub\ndata Shape = Dot | Line\n");
}

/// `derive` cases: a build of each package of `derives/`, and of one whose
/// derive runs out of steps, written here (no other differential builds it:
/// it takes minutes).
pub fn derive_cases(dir: &Path) -> Vec<(String, String)> {
    let at = dir.join("derives");
    let mut out = Vec::new();
    for name in ["Derives", "Kit", "modules"].into_iter().chain(DERIVE_PROGRAMS.iter().map(|(name, ..)| *name)) {
        out.push((case_name("derive", dir, &at.join(name)), format!("entry {}\n", at.join(name).display())));
    }
    out
}

/// A build whose derive never ends, and is stopped once it has taken all the
/// steps one may ([`idyllic::derive::FUEL`]).
pub fn derive_that_never_ends(dir: &Path) -> Vec<(String, String)> {
    let spin = dir.join("derives-spin");
    package(&spin, "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nDerives = { path = \"../derives/Derives\" }\n", "Main.idl", "use Derives (Spin)\n\n@derive(Spin)\ndata T = A\n\n1\n");
    vec![(case_name("derive", dir, &spin), format!("entry {}\n", spin.display()))]
}

/// The derives of `derives/Derives`: `tests/derives.rs`'s, and corners.
const DERIVES_LIB: &str = r#"
use Std.Elab (Data, Decl, Elab, Ctor, Clause, Pat, Term, Lit)
use Std.Elab.Term.*
use Std.Elab.Name.*
use Std.Elab.Clause.*
use Std.Elab.Decl.*
use Std.Elab as E

-- `countT`, how many constructors `T` has, and `nameOfT`, each one's name,
-- or what its `@label(..)` says
@pub
@derive_macro(Names)
deriveNames : Data -> List Decl ! Elab
deriveNames d =
  let
    t = E.dataName d
    pub = E.visibilityAttrs (E.dataVisibility d)
  in Sig pub ("count" ++ t) (local "Int")
    :: Def ("count" ++ t) (Clause Nil (E.int (len (E.dataCtors d))) :: Nil)
    :: E.fun pub ("nameOf" ++ t) (E.arrow (E.dataType d) (local "String")) (clauses t (E.dataCtors d))

local : String -> Term
local x = Var (Local x)

len : List Ctor -> Int
len Nil = 0
len (c :: rest) = 1 + len rest

clauses : String -> List Ctor -> List Clause ! Elab
clauses t Nil = Nil
clauses t (c :: rest) = Clause (Pat.Con (Local (t ++ "." ++ E.ctorName c)) (wilds (E.ctorFields c)) :: Nil) (E.str (label c)) :: clauses t rest

wilds : List Term -> List Pat
wilds Nil = Nil
wilds (f :: rest) = Pat.Wild :: wilds rest

label : Ctor -> String ! Elab
label c = case E.attrsNamed "label" (E.ctorAttrs c) of
  Nil -> E.ctorName c
  (E.Lit.Str s :: Nil) :: more -> s
  _ -> E.failAt (E.ctorName c) "@label takes one string"

-- `fieldsT : String`, the first constructor's fields as reflected and
-- rendered again: what a derive is given of a type
@pub
@derive_macro(Fields)
deriveFields : Data -> List Decl ! Elab
deriveFields d = case E.dataCtors d of
  Nil -> E.fail "no constructors"
  c :: rest -> Source ("fields" ++ E.dataName d ++ " : String\nfields" ++ E.dataName d ++ " = " ++ E.renderLit (E.Lit.Str (joined (E.ctorFields c)))) :: Nil

joined : List Term -> String
joined Nil = ""
joined (t :: Nil) = E.renderTerm t
joined (t :: rest) = E.renderTerm t ++ " | " ++ joined rest

-- what a derive with a bug writes
@pub
@derive_macro(Broken)
deriveBroken : Data -> List Decl ! Elab
deriveBroken d = Source ("broken : Int\nbroken = \"not a number\"") :: Nil

-- helpers named apart, with `fresh`
@pub
@derive_macro(Twice)
deriveTwice : Data -> List Decl ! Elab
deriveTwice d =
  let
    go = E.fresh "go"
    t = E.dataName d
    w = E.warn ("twice is a toy")
  in Sig Nil go (E.arrow (local "Int") (local "Int"))
    :: Def go (Clause (Pat.Var "n" :: Nil) (App (App (E.global "Std.Num.Int.max") (local "n")) (E.int 2)) :: Nil)
    :: Sig Nil ("twice" ++ t) (local "Int")
    :: Def ("twice" ++ t) (Clause Nil (App (local go) (E.int 1)) :: Nil)
    :: Nil

-- a derive and a type of one name, in namespaces of their own
@pub
data Tag = Tag Int

@pub
@derive_macro(Tag)
tagged : Data -> List Decl ! Elab
tagged d = Source ("@pub\ntagOf" ++ E.dataName d ++ " : Derives.Tag\ntagOf" ++ E.dataName d ++ " = Derives.Tag.Tag " ++ showInt (len (E.dataCtors d))) :: Nil

-- two that each write an instance, at the same place in their text
@pub
trait Size a where
  size : a -> Int

@pub
@derive_macro(Size)
deriveSize : Data -> List Decl ! Elab
deriveSize d = Source ("instance Derives.Size " ++ E.dataName d ++ " where\n  size x = " ++ showInt (len (E.dataCtors d))) :: Nil

-- `placedT : Int -> Int`, with names made up from where something is
-- written in it (`_ = e`, a lambda's binder, a section), each where the
-- file the derive wrote puts it
@pub
@derive_macro(Placed)
derivePlaced : Data -> List Decl ! Elab
derivePlaced d = Source ("@pub\nplaced" ++ E.dataName d ++ " : Int -> Int\nplaced" ++ E.dataName d ++ " x = let _ = x in (\\(a, b) -> a + b) (x, 1) + (+ 1) x") :: Nil

@pub
trait Label a where
  labelled : a -> String

@pub
@derive_macro(Label)
deriveLabel : Data -> List Decl ! Elab
deriveLabel d = Source ("instance Derives.Label " ++ E.dataName d ++ " where\n  labelled x = " ++ E.renderLit (E.Lit.Str (E.dataName d))) :: Nil

-- one nobody else may have
@derive_macro(Hidden)
hidden : Data -> List Decl ! Elab
hidden d = Nil

-- a type anyone may have, whose derive nobody may
@pub
data Half = Half

@derive_macro(Half)
half : Data -> List Decl ! Elab
half d = Nil

-- not a derive at all
@pub
@derive_macro(Wrong)
deriveWrong : Int -> Int
deriveWrong n = n

-- what runs away
@pub
@derive_macro(Spin)
deriveSpin : Data -> List Decl ! Elab
deriveSpin d = let n = countDown 100000000000 in Nil

@terminating
countDown : Int -> Int
countDown n = if n <= 0 then 0 else countDown (n - 1)

-- what writes what is not Idyll
@pub
@derive_macro(Garbled)
deriveGarbled : Data -> List Decl ! Elab
deriveGarbled d = Source "\"never closed" :: Nil

-- what writes an expression
@pub
@derive_macro(Expr)
deriveExpr : Data -> List Decl ! Elab
deriveExpr d = Source "1 + 2" :: Nil

-- what gives up, at the type and anywhere
@pub
@derive_macro(Refuse)
deriveRefuse : Data -> List Decl ! Elab
deriveRefuse d = E.failAt (E.dataName d) "not this type"

@pub
@derive_macro(Never)
deriveNever : Data -> List Decl ! Elab
deriveNever d = E.fail "never"

-- what writes a module, with a derive of its own
@pub
@derive_macro(Nest)
deriveNest : Data -> List Decl ! Elab
deriveNest d = Source ("module Nest" ++ E.dataName d ++ " where\n  @derive(Names)\n  data Inner = In\n\n  @pub\n  nested : Int\n  nested = 1\n") :: Nil
"#;

/// A package that gives on the derives of another, and one of its own of a
/// name the other has (`tests/derives.rs`'s).
const GIVEN_ON: &str = "@pub\nuse Derives (Names, Tag)\n@pub\nuse Kit.Inner (Both)\nuse Std.Elab (Data, Decl, Elab)\n\n\
                        @pub\n@derive_macro(Fields)\nnone : Data -> List Decl ! Elab\nnone d = Nil\n\n\
                        module Inner where\n  use Std.Elab (Data, Decl, Elab)\n\n  @pub\n  data Both = Both\n\n  \
                        @pub(pkg)\n  @derive_macro(Both)\n  both : Data -> List Decl ! Elab\n  both d = Nil\n";

/// The programs of `derives/`, each a package that depends on `Derives`
/// (`d`), `Kit` (`k`) or neither: `tests/derives.rs`'s, and corners.
const DERIVE_PROGRAMS: &[(&str, &str, &str)] = &[
    ("placed", "d", "use Derives (Placed)\n\n@derive(Placed)\ndata T = A\n\nplacedT 2\n"),
    ("names", "d", "use Derives (Names)\n\n@derive(Names, PartialEq)\ndata Shape a = @label(\"dot\") Dot | Circle Int | Box a a\n\n(countShape, nameOfShape (Shape.Box 1 2), nameOfShape (Shape.Dot {Int}), Shape.Circle {Int} 1 == Shape.Circle 1)\n"),
    ("inner", "d", "module Inner where\n  use Derives as D\n  use D (Names)\n\n  @derive(Names)\n  @pub data Light = Red | Green\n\nInner.countLight\n"),
    ("fields", "d", "use Derives (Fields)\n\n@derive(Fields)\ndata Op = Op ((x : [1] Int) -> Int ! {Div}) (List (Maybe String))\n\nfieldsOp\n"),
    ("fields-raw", "d", "use Derives (Fields)\n\n@derive(Fields)\ndata R = R (let b = Int in b) (Pair Int  String) (List 2.5) (Array Int)\n\nfieldsR\n"),
    ("twice", "d", "use Derives (Twice)\n\ngo : Int -> Int\ngo n = 100\n\nmax : Int -> Int -> Int\nmax a b = 0 - 1\n\n@derive(Twice)\ndata T = A\n\n(twiceT, go 1)\n"),
    ("label-wrong", "d", "use Derives (Names)\n\n@derive(Names)\ndata T = @label(1) A | B\n\n1\n"),
    ("label-float", "d", "use Derives (Names)\n\n@derive(Names)\ndata T = A | @label(1.5) B\n\n1\n"),
    ("attr-float", "d", "use Derives (Names)\n\n@derive(Names)\n@size(2.5, \"a\")\ndata T = A\n\n1\n"),
    ("missing", "d", "@derive(Names)\ndata T = A\n\n1\n"),
    ("nowhere", "d", "@derive(Nmaes)\ndata T = A\n\n1\n"),
    ("no-dependency", "", "@derive(Names)\ndata T = A\n\n1\n"),
    ("wrong", "d", "use Derives (Wrong)\n\n@derive(Wrong)\ndata T = A\n\n1\n"),
    ("old", "d", "use Derives (deriveNames)\n\n@derive(Names)\ndata T = A\n\n1\n"),
    ("use-all", "d", "use Derives\n\n@derive(Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("use-glob", "d", "use Derives.*\n\n@derive(Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("use-alias-list", "d", "use Derives as D (Names)\n\n@derive(Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("use-one", "d", "use Derives.Names\n\n@derive(Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("use-alias", "d", "use Derives as D\n\n@derive(D.Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("use-path", "d", "@derive(Derives.Names, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n"),
    ("tag", "d", "use Derives (Tag)\n\n@derive(Tag)\ndata T = A | B\n\nn : Tag -> Int\nn (Tag.Tag k) = k\n\nn tagOfT\n"),
    ("own-type", "d", "use Derives (Names)\n\ndata Names = None\n\n@derive(Names)\ndata T = A | B\n\ncountT\n"),
    ("half", "d", "use Derives (Half)\n\n@derive(Half)\ndata T = A\n\n1\n"),
    ("hidden", "d", "@derive(Derives.Hidden)\ndata T = A\n\n1\n"),
    ("through", "k", "use Kit (Names)\n\n@derive(Names)\ndata T = A | B\n\ncountT\n"),
    ("kept", "k", "use Kit (Both)\n\n@derive(Both)\ndata T = A Both\n\n1\n"),
    ("two-ways", "dk", "use Kit (Names)\nuse Derives (Names)\n\n@derive(Names)\ndata T = A | B\n\ncountT\n"),
    ("two", "dk", "use Kit (Fields)\nuse Derives (Fields)\n\n@derive(Fields)\ndata T = A Int\n\n1\n"),
    ("told", "dk", "use Kit (Fields)\nuse Derives (Fields)\n\n@derive(Derives.Fields)\ndata T = A Int\n\nfieldsT\n"),
    ("own", "", "use Std.Elab (Data, Decl, Elab)\n\n@derive_macro(None)\nnone : Data -> List Decl ! Elab\nnone d = Nil\n\n@derive(None)\ndata T = A\n\n1\n"),
    ("own-public", "", "module Kit where\n  use Std.Elab (Data, Decl, Elab)\n\n  @pub\n  @derive_macro(Mine)\n  mine : Data -> List Decl ! Elab\n  mine d = Nil\n\nuse App.Kit (Mine)\n\n@derive(Kit.Mine)\n@pub\ndata T = A\n\n1\n"),
    ("own-and-theirs", "d", "use Derives (Names)\nuse Std.Elab (Data, Decl, Elab)\n\n@derive_macro(Names)\nmine : Data -> List Decl ! Elab\nmine d = Nil\n\n@derive(Names)\ndata T = A | B\n\ncountT\n"),
    ("macro-written", "d", "use Derives (Names)\n\nmacro both where\n  ($d:ident) => @derive($d) data Q = Yy; module In where { @derive($d) @pub data Z = Zz }\n\nboth!(Names)\n\ncountQ\n"),
    ("macro-fields", "d", "use Derives (Fields)\n\nmacro wrap where\n  ($t:ident) => @derive(Fields) data $t = A (let b = Int in b) (Maybe   Int)\n\nwrap!(Q)\n\nfieldsQ\n"),
    ("broken", "d", "use Derives (Broken)\n\n@derive(Broken)\ndata T = A\n\n1\n"),
    ("cfg-ctors", "d", "use Derives (Names)\n\n@derive(Names)\ndata T = @label(\"a\") A | @cfg(fast) @label(\"t\") Turbo | @label(\"b\") @cfg(not(fast)) B\n\n(countT, nameOfT T.A, nameOfT T.B)\n"),
    ("cfg-sigs", "d", "use Derives (Names)\n\n@derive(Names)\ndata T : Type where\n  @label(\"a\") A : T\n  @cfg(fast)\n  @label(\"t\") Turbo : T\n  @label(\"b\") @cfg(any(not(fast), test)) B : T\n\n(countT, nameOfT T.B)\n"),
    ("record", "d", "use Derives (Fields, Names)\n\n@derive(Fields, Names)\n@pub\nrecord P = { x : Int, y : List String }\n\n(fieldsP, countP)\n"),
    ("size", "d", "use Derives (Size, size)\n\n@derive(Size)\ndata Light = Red | Green\n\n@derive(Size)\ndata Coin = Heads | Tails | Edge\n\n(size Light.Red, size Coin.Edge)\n"),
    ("size-label", "d", "use Derives (Size, size, Label, labelled)\n\n@derive(Size, Label)\ndata Light = Red | Green\n\n(size Light.Red, labelled Light.Red)\n"),
    ("beside", "d", "instance Derives.Label Light where\n  labelled x = \"mine\"\n\n@derive(Derives.Size)\ndata Light = Red | Green\n\n(Derives.labelled Light.Red, Derives.size Light.Red)\n"),
    ("reflect", "", "use Std.Macro (Reflect)\nuse Std.Macro as M\n\n@derive(Reflect, PartialEq)\ndata Shape a = Dot | Circle Int | Box a (List a)\n\n(M.readDatum (M.datumOf (Shape.Box \"lid\" (\"a\" :: Nil))) == Ok (Shape.Box \"lid\" (\"a\" :: Nil)), case (M.readDatum (M.Datum.Tag \"Circle\" Nil) : Result String (Shape Int)) of { Ok s -> \"read\"; Err e -> e })\n"),
    ("garbled", "d", "use Derives (Garbled)\n\n@derive(Garbled)\ndata T = A\n\n1\n"),
    ("expression", "d", "use Derives (Expr)\n\n@derive(Expr)\ndata T = A\n\n1\n"),
    ("refuse", "d", "use Derives (Refuse)\n\n@derive(Refuse)\ndata T = A\n\n1\n"),
    ("never", "d", "use Derives (Never, Names)\n\n@derive(Never, Names)\ndata T = A\n\ncountT\n"),
    ("nest", "d", "use Derives (Nest)\n\n@derive(Nest)\ndata T = A\n\n1\n"),
];

/// `run` cases of the tree's own (the rest are the repository's,
/// `repo_cases`): `parted/App`, which matches on the match patterns of each
/// of a dependency's parts, and programs of `macros/`.
pub fn tree_run_cases(dir: &Path) -> Vec<(String, String)> {
    let mut out = vec![(case_name("run", dir, &dir.join("parted/App")), format!("entry {}\n", dir.join("parted/App").display()))];
    // and programs that call macros (docs/MACROS.md)
    for name in ["vec", "consts", "recall", "getter", "rules-declare", "literals", "same-laid", "doubler", "places"] {
        let at = dir.join("macros").join(name);
        out.push((case_name("run", dir, &at), format!("entry {}\n", at.display())));
    }
    // and programs that use derives written in Idyll (docs/ELAB.md)
    for name in ["names", "inner", "fields", "twice", "use-alias", "tag", "through", "told", "cfg-sigs", "record", "size-label", "beside", "reflect", "modules", "placed"] {
        let at = dir.join("derives").join(name);
        out.push((case_name("run", dir, &at), format!("entry {}\n", at.display())));
    }
    out
}

/// `shop/`: a virtual workspace of `app`, which uses `text` and `util`,
/// and `text`, which uses `util` (`idyll-driver/tests/workspace.rs`'s).
fn shop(root: &Path) {
    write(
        &root.join("Idyll.toml"),
        "[workspace]\nmembers = [\n    \"app\",   # the program\n    \"libs/*\",\n]\n\n[workspace.package]\nversion = \"0.3.0\"\n\n[workspace.dependencies]\nUtil = { path = \"libs/util\" }\nText = { path = \"libs/text\" }\n\n[profile.release]\nbackend = \"glade\"\n",
    );
    write(&root.join("libs/util/Idyll.toml"), "[package]\nname = \"Util\"\nversion.workspace = true\n");
    write(&root.join("libs/util/src/Lib.idl"), "@pub double : Int -> Int\ndouble x = x * 2\n");
    write(&root.join("libs/text/Idyll.toml"), "[package]\nname = \"Text\"\nversion = { workspace = true }\n\n[dependencies]\nUtil.workspace = true\n");
    write(&root.join("libs/text/src/Lib.idl"), "use Util (double)\n\n@pub label : Int -> Int\nlabel s = s * 10 + double 1\n");
    write(
        &root.join("app/Idyll.toml"),
        "[package]\nname = \"App\"\nversion.workspace = true\n\n[dependencies]\nUtil = { workspace = true }\nText = { workspace = true }\n",
    );
    write(&root.join("app/src/Main.idl"), "use Util (double)\nuse Text (label)\n\nmain : () -> () ! Eff\nmain () = println (label 5)\n");
}

/// Manifests, modules and workspaces as the driver's tests do not write
/// them: each corner a directory of `dir`, its manifest the text, and a
/// module unless the text says otherwise.
pub const MANIFEST_CORNERS: &[&str] = &[
    // the top level, and what is not a section
    "name = \"Top\"\nversion = \"1.0.0\"\n",
    "name = \"Top\"\n[unknown]\nname = \"Not\"\n[package]\nversion = \"2\"\n",
    "",
    "# only a comment\n\n   \n",
    "[package]\nname = Bare\nversion = 3\nedition = \"2024\"\n",
    "[package]\nname = \"lower-case\"\n",
    "[package]\nname = \"With Space\"\n",
    "[package]\nname = \"\"\n",
    "[package]\nname = \"\"\"Quoted\"\"\"\n",
    "[package]\n  name   =   \"Spaced\"   # a comment\nversion=\"0.1.0\"#another\n",
    "[ package ]\nname = \"Padded\"\n",
    "[package]\nname = \"Hash#Inside\"\n",
    "[package]\nname = \"A\"\nname = \"B\"\n",
    "[package]\nname = \"Crlf\"\r\nversion = \"0.1.0\"\r\n\r\n[dependencies]\r\nU = { path = \"../u\" }\r\n",
    "[package]\nname = \"Ws\"\u{a0}\nversion = \"\u{3000}1.0\"\n",
    "[package\nname = \"Open\"\n",
    "[[package]]\nname = \"Doubled\"\n",
    "[package]\nname = \"Eq\" = \"x\"\n",
    "[package]\nnoequals\nname = \"Eq\"\n",
    // dependencies, every spelling
    "[package]\nname = \"Deps\"\n[dependencies]\nA = \"../a\"\nB = { path = \"../b\" }\nC = { path = \"../c\", features = [\"x\", \"y\"], default-features = false }\nD = { path = \"../d\", default_features = false }\nE = { features = [\"x\"] }\nF = {}\nG = { path = \"../g\" , features = [ \"a\" , \"b\" ] }\nH = 12\nI = [1, 2]\n",
    "[package]\nname = \"Deps\"\n[dependencies]\nA = { path = \"../a\", path = \"../b\" }\nB = { path = \"a,b\" }\nC = { path = \"../c\", features = [\"x\"\n, \"y\"] }\nD = {path=\"../d\",default-features=true}\nE = { path = '../e' }\n",
    "[package]\nname = \"Git\"\n[dependencies]\nA = { git = \"u\", version = \"^1.2.0\" }\nB = { git = \"u\", version = \"1.2\" }\nC = { git = \"u\", version = \" 1.2.3 \" }\nD = { git = \"u\", rev = \"r\", version = \"1.0.0\" }\nE = { git = \"u\", branch = \"b\", tag = \"t\", rev = \"r\" }\nF = { git = \"u\", path = \"../f\" }\nG = { git = \"u\", tag = \"\" }\nH = { git = \"\" }\nI = { git = \"u\", version = \"v1.0.0-rc.1+meta\" }\n",
    "[package]\nname = \"Inherit\"\n[dependencies]\nA.workspace = true\nB = { workspace = true, features = [\"f\"] }\nC.workspace = false\nD = { workspace = false, path = \"../d\" }\n",
    "[package]\nname = \"Inherit\"\nversion = { workspace = true }\n",
    "[package]\nname = \"Inherit\"\nversion.workspace = \"true\"\n",
    // features
    "[package]\nname = \"Feat\"\n[features]\ndefault = [\"a\"]\na = []\n\"b\" = [\"a\"]\nc = \"a\"\nd = [\"a\",\"\", \"b\" ]\na = [\"x\"]\nZ = []\n",
    "[package]\nname = \"Feat\"\n[features]\nlong = [\n  \"a\",  # the first\n  \"b\",\n]\nafter = []\n",
    "[package]\nname = \"Feat\"\n[features]\nopen = [\n  \"a\",\n[package]\nversion = \"9\"\n",
    "[package]\nname = \"Feat\"\n[features]\nshut = ]\nnext = [\"a\"]\nthen = [\n\"b\"]\n",
    // profiles
    "[package]\nname = \"Prof\"\n[profile.debug]\nbackend = \"silo\"\nbackend = \"nope\"\n[profile.release]\nnative = false\nprofile = true\n[profile.bench]\n[profile.custom]\nunknown = 1\n[profile.]\nnative = yes\n",
    "[package]\nname = \"Prof\"\n[profile.release]\ncfg = \"fast\"\ncfg = [\"slow\"]\ncfg = \"\\\"quoted\\\", x = \\\"y\\\"\"\n",
    // workspaces
    "[workspace]\n",
    "[workspace]\nmembers = [\"a\", \"b\"]\nexclude = [\"c\"]\ndefault_members = [\"a\"]\n[workspace.package]\nversion = \"9.9.9\"\nname = \"Ignored\"\n[workspace.dependencies]\nU = { path = \"u\" }\nV = \"v\"\nW = { git = \"w\", tag = \"t\", features = [\"f\"] }\n",
    "[package]\nname = \"Both\"\n[workspace]\nmembers = []\n",
    "name = \"TopWs\"\n[workspace.package]\n",
    // how much of a build runs at once
    "[package]\nname = \"Build\"\n[build]\njobs = 3\nparallel-parts = true\n",
    "[package]\nname = \"Build\"\n[build]\njobs = \"+04\"\nparallel_parts = \"NO\"\nunknown = 1\n",
    "[package]\nname = \"Build\"\n[build]\njobs = 2\njobs = many\nparallel-parts = On\nparallel-parts = maybe\n",
    "[package]\nname = \"Build\"\n[ build ]\njobs = -1\nparallel-parts = \"\"yes\"\"\n[package]\nversion = \"1.0.0\"\n",
    "[package]\nname = \"Build\"\n[build]\njobs = 0\n",
    "[package]\nname = \"Build\"\n[build]\njobs = 99999999999999999999999\n",
    "[package]\nname = \"Build\"\n[build]\nparallel-parts = 1\n[build.more]\njobs = 5\n",
    "[workspace]\nmembers = []\n[build]\njobs = 1\nparallel-parts = off\n",
    // what a mistake is told: where it is, and what to write (`manifest_errors.rs`)
    "[package\nname = \"App\"\n",
    "[package] x\nname = \"App\"\n",
    "[package]\nname = \"App\"\n\n# why\ngarbage\n",
    "[package]\nname =\n",
    "[package]\nname = \"App\n",
    "[package]\nname = \"App\" oops\n",
    "[package]\nname = \"App\"\n= 1\n",
    "[package]\nname = \"App\"\n[features]\nf = [\n  \"a\",\n\n[profile.debug]\ncfg = \"x\"\n",
    "[package]\nname = \"App\"\n[dependencies]\nA = { path = \"../a\"\nB = { path = \"../b\" }\n",
    "[]\nname = \"App\"\nabout = \"\"\"\nnever closed\n",
    "\u{feff}[package]\r\nname = \"App\"\r\nabout = \"\"\"\r\nnot a key\r\n[not a section\r\n\"\"\"\r\nversion = \"0.1.0\"\r\n\r\n[features]\nf = [\n  \"a\", # one\n\n  \"b\",\n]\n\n[dependencies]\nA = {\n  path = \"../a\", # here\n  features = [\"x\"],\n}\n",
    "[package]\nname = \"App\"\nversion = \"0.1.0\"\n[dependencies]\nA = { version = \"0.2.0\" }\nB = \"0.2\"\nC = { features = [\"x\"] }\nD = {}\nE = { versoin = \"1\" }\n",
    "[package]\nname = \"App\"\nversion = \"0.1.0\"\n[dependencies]\nA = { git = \"https://e.com/x\", version = \">=1.2\" }\nB = { git = \"https://e.com/x\", version = \"*\" }\nC = { git = \"https://e.com/x\", version = \"0\" }\nD = { git = \"https://e.com/x\", branch = \"a\", tag = \"b\" }\nE = { git = \"https://e.com/a\", version = \"0.2\" }\nF = { git = \"https://e.com/a\", tga = \"v1\", junk = = }\n",
    "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies.Dep]\npath = \"../dep\"\n[workspace.dependencies.U]\n",
    "[package]\nname = \"App\"\nversion = \"0.1.0\"\nversoin = \"1\"\nlicence = \"MIT\"\n[dependancies]\nA = { path = \"../a\" }\n[Features]\n[profile.relase]\nbackend = \"silo\"\n[metadata]\nanything = 1\n[[bin]]\nname = \"x\"\n[lints]\nall = \"deny\"\n",
    "[package]\nname = \"App\"\nversion = \"0.1.0\"\n[dependencies]\nA = { path = \"../a\", versoin = \"1\" }\n[profile.release]\nbakend = \"glade\"\n[build]\njosb = 1\ntimings = true\n[lint]\nallow = []\ndenny = []\n[workspace]\nmember = []\n[workspace.package]\nname = \"x\"\n",
    "[package]\nname = \"my-app\"\n",
    "[package]\nname = \"std\"\n",
    "[package]\nname = \"9\"\nversion = \"x\"\ngarbage\n",
    "[workspace]\nmembers = [\"app\"]\nexclud = []\n",
    "[workspace]\nmembers = [\"app\"]\n[workspace.dependencies]\nU = { version = \"1\" }\n",
];

/// Lockfiles: their entries, versions, comments, and what is passed over.
pub const LOCK_CORNERS: &[&str] = &[
    "",
    "version = 1\n",
    "# Written by idyll.\nversion = 1\n\n[[package]]\nname = \"json\"\nsource = \"git+https://e.com/json?tag=v1.2.0\"\nversion = \"1.2.0\"\nrev = \"a1b2c3\"\ntree = \"4842b3\"\n",
    "version = 1\n[[package]]\nname = \"b\"\nsource = \"git+https://e.com/b\"\nrev = \"r1\"\n[[package]]\nname = \"a\"\nsource = \"git+https://e.com/a?branch=main\"\nrev = \"r2\"\ntree = \"\"\n[[package]]\nname = \"a\"\nsource = \"git+https://e.com/a?branch=main\"\nrev = \"r3\"\n[[package]]\nname = \"a\"\nsource = \"git+https://e.com/a?tag=v2\"\nrev = \"r4\"\n",
    "version = 99\n\n[[package]]\nname = \"json\"\nsource = \"s\"\nrev = \"r\"\n",
    "version = \"1\"\n[[package]]\nname = \"norev\"\nsource = \"s\"\n[[package]]\nrev = \"noname\"\n[[package]]\nname = \"ok\"\nrev = \"r\"\nversion = 2\nversion = \"3\"\nunknown = \"x\"\n",
    "[[package]]\nname = \"first\"\nrev = \"r\"\nversion = 2\n",
    "  [[package]]  \n  name = \"\"\"q\"\"\"\n rev = r \n source = git+git+u?x?y\n",
    "version = 1\r\n[[package]]\r\nname = \"crlf\"\r\nrev = \"r\"\r\nsource = \"git+u?tag=t\"\r\n",
    "version = 1\n[package]\nname = \"single\"\nrev = \"r\"\n",
    "version = 1\nversion = 2\n[[package]]\nname = \"x\"\nrev = \"r\"\n",
    "version = 1\n[[package]]\nname = \"x\" # comment\nrev = \"r\"\n# whole line\n[[package]] # not a header\nname = \"y\"\nrev = \"s\"\n",
];

/// Texts read as versions and requirements: `semver.rs`'s tests' and the
/// corners of what is one and what is not.
pub const SEMVER_CORNERS: &[&str] = &[
    "1.2.3\nv1.2.3\nv1.2.3-rc1\n1.2.3+build7",
    "\nv\n1\n1.2\n1.2.3.4\n1.2.x\nv01.2.3\n1.2.-3\nrelease-1\n1.2.3-",
    "1.0.0\n1.0.0-rc2\n1.0.0-rc1\n1.0.0-rc.10\n1.0.0-rc.2\n1.0.0-rc10\n1.0.0-alpha\n1.0.0-beta\n1.0.0-1\n0.2.0\n0.1.9",
    "1.2.0\n1.9.3\n1.1.9\n2.0.0\n^1.2.0",
    "0.3.1\n0.3.9\n0.4.0\n0.3.0",
    "1.2.0\n1.3.0-rc1\n1.2.0-rc1\n1.2.0-rc2",
    "0.9.0\n1.0.0\n1.4.2\n1.4.10\n2.0.0\n3.0.0",
    "1.4.0\n2.0.0\n0.1.0\n0.2.0\n0.0.1\n0.0.2",
    "18446744073709551615.0.0\n18446744073709551616.0.0\n9223372036854775808.1.2\n0.0.0\n00.0.0\n0.00.0",
    "1.0.0-rc.01\n1.0.0-rc.1\n1.0.0-rc..1\n1.0.0-rc.\n1.0.0-.\n1.0.0--\n1.0.0-a-b\n1.0.0-99999999999999999999999\n1.0.0-0",
    "^ 1.0.0\n^^1.0.0\n vv1.0.0\n1.0.0+\n1.0.0+a+b\n1.0.0-a+b-c\n1.0.0-é\n１.0.0\n v1.0.0 ",
    "1.0.0-rc.1\n1.0.0-rc.1\n1.0.0\n1.0.0+x\n1.0.1-rc.1\n1.1.0-rc.1",
    // tails that are not semver's, and numbers in them past a `u64`
    "1.9.0\n1.9.0+bad_extra\n1.9.0+a..b\n1.9.0+007\n1.9.0-00\n1.9.0-0a.-1\n1.9.0-rc.0+sha-1\n^1.9.0-rc.01",
    "1.0.0-rc.0\n1.0.0-rc.2\n1.0.0-rc.10\n1.0.0-rc.18446744073709551615\n1.0.0-rc.18446744073709551616\n1.0.0-rc.99999999999999999999\n1.0.0-rc.a",
    // a shorter version, as Cargo's (`manifest_errors.rs`)
    "1\n1.2\n^1.2\n0.2\n0.0\n v1.2 \n0\n1.\n1.x\n1.2-rc1\n01\n^0\nv0\n1.9.3\n2.0.0\n0.9.0\n0.2.7\n0.3.0",
];

/// The corners: each of [`MANIFEST_CORNERS`] a package of its own, then
/// modules, manifests and workspaces laid out as the driver's tests do not.
fn corners(dir: &Path) {
    for (i, text) in MANIFEST_CORNERS.iter().enumerate() {
        package(&dir.join(format!("manifest-{i:02}")), text, "Main.idl", "1\n");
    }
    let w = |rel: &str, text: &str| write(&dir.join(rel), text);
    let manifest = |name: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    // modules
    w("modules/nested/Idyll.toml", &manifest("Nested"));
    for (file, text) in [
        ("src/Main.idl", "1\n"),
        ("src/a.txt", "not a module"),
        ("src/Sub/Deep.idl", "x = 1\n"),
        ("src/Sub/Main.idl", "x = 2\n"),
        ("src/Sub/Lib.idl", "x = 3\n"),
        ("src/Sub/Mod.idl", "x = 4\n"),
        ("src/Sub.idl", "x = 5\n"),
        ("src/Sub/Deeper/More.idl", "x = 6\n"),
        ("src/A.B.idl", "x = 7\n"),
        ("src/Z9.idl", "é\n"),
    ] {
        w(&format!("modules/nested/{file}"), text);
    }
    w("modules/lower/Idyll.toml", &manifest("Lower"));
    w("modules/lower/src/main.idl", "1\n");
    w("modules/lower/src/my-mod/x_y.idl", "1\n");
    w("modules/lower/src/Good.idl", "1\n");
    w("modules/lower/src/bad dir/Ok.idl", "1\n");
    w("modules/nosrc/Idyll.toml", &manifest("NoSrc"));
    w("modules/nosrc/Main.idl", "1\n");
    w("modules/nosrc/Other.idl", "2\n");
    w("modules/empty/Idyll.toml", &manifest("Empty"));
    std::fs::create_dir_all(dir.join("modules/empty/src")).expect("a directory");
    w("modules/empty/src/readme.md", "nothing\n");
    w("modules/srcfile/Idyll.toml", &manifest("SrcFile"));
    w("modules/srcfile/src", "a file called src\n");
    w("modules/srcfile/Main.idl", "1\n");
    w("modules/dotted/Idyll.toml", &manifest("Dotted"));
    w("modules/dotted/src/.idl", "1\n");
    w("modules/dotted/src/Main.IDL", "1\n");
    w("modules/dotted/src/Main.idl.bak", "1\n");
    w("modules/dotted/src/Two.idl", "1\n");
    w("modules/badutf8/Idyll.toml", &manifest("BadUtf8"));
    write(&dir.join("modules/badutf8/src/Main.idl"), "1\n");
    std::fs::write(dir.join("modules/badutf8/src/Bad.idl"), [0x66, 0x6f, 0xff, 0xfe]).expect("a file");
    w("modules/lone/Script.idl", "1\n");
    w("modules/lone/Tool.idl", "1\n");
    // (refused: a file alone is a module, named as one)
    w("modules/lone/lower.idl", "1\n");
    w("modules/lone/my-tool.idl", "1\n");
    w("modules/noman/src/Main.idl", "1\n");
    w("modules/noman/src/Helper.idl", "1\n");
    // manifests by other names, and none to be read
    w("names/pkg/Idyll.pkg", &manifest("Pkg"));
    w("names/pkg/src/Main.idl", "1\n");
    w("names/lower/idyll.toml", &manifest("Lower"));
    w("names/lower/src/Main.idl", "1\n");
    w("names/upper/IDYLL.TOML", &manifest("Upper"));
    w("names/upper/src/Main.idl", "1\n");
    w("names/both/Idyll.pkg", &manifest("FromPkg"));
    w("names/both/Idyll.toml", &manifest("FromToml"));
    w("names/both/src/Main.idl", "1\n");
    std::fs::create_dir_all(dir.join("names/dir/Idyll.toml")).expect("a directory");
    w("names/dir/src/Main.idl", "1\n");
    w("names/badutf8/src/Main.idl", "1\n");
    std::fs::write(dir.join("names/badutf8/Idyll.toml"), [0x5b, 0xff, 0x5d]).expect("a file");
    // dependencies
    package(&dir.join("deps/cycle/a"), "[package]\nname = \"A\"\n[dependencies]\nB = { path = \"../b\" }\n", "Main.idl", "1\n");
    package(&dir.join("deps/cycle/b"), "[package]\nname = \"B\"\n[dependencies]\nC = { path = \"../c\" }\n", "Lib.idl", "1\n");
    package(&dir.join("deps/cycle/c"), "[package]\nname = \"C\"\n[dependencies]\nA = { path = \"../a\" }\n", "Lib.idl", "1\n");
    package(&dir.join("deps/self"), "[package]\nname = \"Selfish\"\n[dependencies]\nMe = { path = \".\" }\n", "Main.idl", "1\n");
    package(&dir.join("deps/missing"), "[package]\nname = \"Missing\"\n[dependencies]\nGone = { path = \"../gone\" }\n", "Main.idl", "1\n");
    package(&dir.join("deps/file"), "[package]\nname = \"File\"\n[dependencies]\nScript = { path = \"../../modules/lone/Script.idl\" }\nTool = { path = \"../../modules/lone/Tool.idl\" }\n", "Main.idl", "1\n");
    package(
        &dir.join("deps/diamond/app"),
        "[package]\nname = \"App\"\n[dependencies]\nL = { path = \"../left\" }\nR = { path = \"../right/\" }\nAgain = { path = \"../left/../left\" }\n",
        "Main.idl",
        "1\n",
    );
    package(&dir.join("deps/diamond/left"), "[package]\nname = \"Left\"\n[dependencies]\nBase = { path = \"../base\", features = [\"l\"] }\n", "Lib.idl", "1\n");
    package(&dir.join("deps/diamond/right"), "[package]\nname = \"Right\"\n[dependencies]\nBase = { path = \"./../base\", default-features = false, features = [\"r\"] }\n", "Lib.idl", "1\n");
    package(&dir.join("deps/diamond/base"), "[package]\nname = \"Base\"\n[features]\nl = [\"shared\"]\nr = []\nshared = []\ndefault = [\"r\"]\n", "Lib.idl", "1\n");
    package(&dir.join("deps/noman"), "[package]\nname = \"UsesBare\"\n[dependencies]\nBare = { path = \"../../modules/noman\" }\nEmpty = { path = \"../../modules/empty\" }\n", "Main.idl", "1\n");
    package(&dir.join("deps/warned"), "[package]\nname = \"Warned\"\n[dependencies]\nU = \"../warned-u\"\nV = \"../warned-u\"\n", "Main.idl", "1\n");
    package(&dir.join("deps/warned-u"), "[package]\nname = \"U\"\n[dependencies]\nW = \"../warned-w\"\n", "Lib.idl", "1\n");
    package(&dir.join("deps/warned-w"), "[package]\nname = \"W\"\n", "Lib.idl", "1\n");
    package(&dir.join("deps/badname"), "[package]\nname = \"bad-name\"\n", "Main.idl", "1\n");
    package(&dir.join("deps/usesbad"), "[package]\nname = \"UsesBad\"\n[dependencies]\nX = { path = \"../badname\" }\n", "Main.idl", "1\n");
    package(&dir.join("deps/usesvirtual"), "[package]\nname = \"UsesVirtual\"\n[dependencies]\nV = { path = \"../../../ws/shop\" }\n", "Main.idl", "1\n");
    // directories in a repository (`check_directory_name`): one with a `.git`
    // in it, under which a package's directory is PascalCase, and the
    // package's name, or else its directory's respelt, is suggested; but not
    // a checkout's top, nor a single file; and one whose `.git` is a file, as
    // a worktree's is
    std::fs::create_dir_all(dir.join("repo/.git")).expect("a directory");
    package(&dir.join("repo/examples/miniml"), &manifest("MiniML"), "Main.idl", "1\n");
    package(&dir.join("repo/examples/Calc"), &manifest("Calculator"), "Main.idl", "1\n");
    package(&dir.join("repo/rps"), &manifest("RockPaperScissors"), "Main.idl", "1\n");
    package(&dir.join("repo/MiniML"), &manifest("MiniML"), "Main.idl", "1\n");
    w("repo/no-manifest/src/Main.idl", "1\n");
    package(&dir.join("repo/App"), "[package]\nname = \"App\"\n[dependencies]\nLower = { path = \"../lower-dep\" }\n", "Main.idl", "1\n");
    package(&dir.join("repo/lower-dep"), &manifest("Lower"), "Lib.idl", "1\n");
    package(&dir.join("repo/csv"), &manifest("Csv"), "Lib.idl", "1\n");
    std::fs::create_dir_all(dir.join("repo/csv/.git")).expect("a directory");
    w("repo/tools/my-tool.idl", "1\n");
    w("repo/wt/.git", "gitdir: elsewhere\n");
    package(&dir.join("repo/wt/inner"), &manifest("Inner"), "Main.idl", "1\n");
    // workspaces
    let ws = dir.join("ws");
    w("ws/nomatch/Idyll.toml", "[workspace]\nmembers = [\"libs/*\", \"x?\"]\n");
    w("ws/gone/Idyll.toml", "[workspace]\nmembers = [\"gone\"]\n");
    w("ws/bare/Idyll.toml", "[workspace]\nmembers = [\"bare\"]\n");
    std::fs::create_dir_all(ws.join("bare/bare")).expect("a directory");
    w("ws/twice/Idyll.toml", "[workspace]\nmembers = [\"one\", \"two\", \"one\", \"./one/\"]\n");
    package(&ws.join("twice/one"), &manifest("Same"), "Lib.idl", "1\n");
    package(&ws.join("twice/two"), &manifest("Same"), "Lib.idl", "1\n");
    w("ws/default/Idyll.toml", "[workspace]\nmembers = [\"m*\"]\ndefault-members = [\"m1\", \"m?\", \"other\"]\n");
    for m in ["m1", "m2"] {
        package(&ws.join("default").join(m), &manifest(&m.to_uppercase()), "Lib.idl", "1\n");
    }
    package(&ws.join("default/other"), &manifest("Other"), "Lib.idl", "1\n");
    w(
        "ws/rooted/Idyll.toml",
        "[package]\nname = \"Rooted\"\nversion = \"1.0.0\"\n\n[dependencies]\nIn = { path = \"inner\" }\nOut = { path = \"../outside\" }\n\n[workspace]\nmembers = [\"m?\", \"../rooted/m1\", \"./nested/../m2\"]\nexclude = [\"m3\", \"inner/*\"]\n\n[profile.debug]\ncfg = \"fast\"\n",
    );
    w("ws/rooted/src/Main.idl", "1\n");
    for m in ["m1", "m2", "m3"] {
        package(&ws.join("rooted").join(m), &format!("[package]\nname = \"{}\"\n\n[profile.release]\nnative = true\n", m.to_uppercase()), "Lib.idl", "1\n");
    }
    std::fs::create_dir_all(ws.join("rooted/nested")).expect("a directory");
    package(&ws.join("rooted/inner"), "[package]\nname = \"Inner\"\n[dependencies]\nDeep = { path = \"deep\" }\nX = { path = \"../m3\" }\n", "Lib.idl", "1\n");
    package(&ws.join("rooted/inner/deep"), &manifest("Deep"), "Lib.idl", "1\n");
    package(&ws.join("outside"), &manifest("Outside"), "Lib.idl", "1\n");
    w("ws/nested/Idyll.toml", "[workspace]\nmembers = [\"inner\"]\n");
    w("ws/nested/inner/Idyll.toml", "[workspace]\nmembers = [\"pkg\"]\n");
    package(&ws.join("nested/inner/pkg"), &manifest("Pkg"), "Lib.idl", "1\n");
    w("ws/badroot/Idyll.toml", "[package]\nname = \"BadRoot\"\n");
    package(&ws.join("badroot/sub"), "[package]\nname = \"Sub\"\nversion.workspace = true\n[dependencies]\nX = { workspace = true }\n", "Lib.idl", "1\n");
    w("ws/wsversion/Idyll.toml", "[workspace]\nmembers = [\"*\"]\n[workspace.dependencies]\nG = { git = \"https://e.com/g\", branch = \"b\", features = [\"one\"] }\nP = { path = \"p\", default-features = false }\n");
    package(&ws.join("wsversion/a"), "[package]\nname = \"A\"\nversion.workspace = true\n[dependencies]\nG = { workspace = true, features = [\"two\"] }\nP.workspace = true\n", "Lib.idl", "1\n");
    package(&ws.join("wsversion/p"), &manifest("P"), "Lib.idl", "1\n");
    w("ws/edits/one.toml", "[workspace]\nmembers = []\n");
    w("ws/edits/two.toml", "[workspace]\nmembers = [\"a\"] # mine\n");
    w("ws/edits/three.toml", "[workspace]\nmembers = [\n    \"a\"\n]\n");
    w("ws/edits/four.toml", "[workspace]\nmembers = [\n  \"a\",\n]\n");
    w("ws/edits/five.toml", "[workspace]\nexclude = []\n\n[profile.debug]\n");
    w("ws/edits/six.toml", "[package]\nname = \"P\"");
    w("ws/edits/seven.toml", "");
    w("ws/edits/eight.toml", "[workspace]\r\nmembers = [\"a\",\r\n  \"b\" ]\r\n");
    w("ws/edits/nine.toml", "[workspace]\nmembers = [ # open\n  \"a\" # first\n  ] # closed\n");
    w("ws/edits/ten.toml", "[workspace]\nmembers = [\"a\", \"b\",]\n[workspace.package]\nmembers = []\n");
    w("ws/edits/eleven.toml", "[workspace]\nmembers = [\n\t\"a\",\n\t\"b\"\n]");
}

/// Every directory under `dir`, sorted, `dir` first.
fn directories(dir: &Path, out: &mut Vec<PathBuf>) {
    out.push(dir.to_path_buf());
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|es| es.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.ends_with("target")).collect())
        .unwrap_or_default();
    subs.sort();
    for s in subs {
        directories(&s, out);
    }
}

/// A case's name, from where it is.
fn case_name(kind: &str, dir: &Path, at: &Path) -> String {
    let rel = at.strip_prefix(dir).unwrap_or(at).to_string_lossy().replace(['/', '\\', ' ', '.'], "-");
    format!("{kind}-{}", if rel.is_empty() { "root".to_string() } else { rel })
}

/// The directories of every `Idyll.toml` of the repository.
pub fn repo_packages(repo: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    directories(repo, &mut all);
    all.into_iter()
        .filter(|d| d.join("Idyll.toml").is_file())
        .filter(|d| !d.components().any(|c| c.as_os_str() == "target" || c.as_os_str() == "node_modules" || c.as_os_str() == ".git"))
        .collect()
}

/// `manifest` cases: every directory of the tree, and every package of the
/// repository.
pub fn manifest_cases(dir: &Path, repo: &[PathBuf]) -> Vec<(String, String)> {
    let mut dirs = Vec::new();
    directories(dir, &mut dirs);
    let mut out: Vec<(String, String)> = dirs.iter().map(|d| (case_name("manifest", dir, d), d.display().to_string())).collect();
    out.extend(repo.iter().enumerate().map(|(i, d)| (format!("manifest-repo-{i:02}"), d.display().to_string())));
    out.push(("manifest-nowhere".to_string(), dir.join("no/such/place").display().to_string()));
    out
}

/// `resolve` cases: a build of every directory of the tree with a manifest
/// or modules, every lone file of it, every package of the repository, and
/// builds asked for more.
pub fn resolve_cases(dir: &Path, repo: &[PathBuf]) -> Vec<(String, String)> {
    let mut dirs = Vec::new();
    directories(dir, &mut dirs);
    let mut out: Vec<(String, String)> = Vec::new();
    for d in &dirs {
        let names: Vec<String> = std::fs::read_dir(d).map(|es| es.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        let has = names.iter().any(|n| n.eq_ignore_ascii_case("Idyll.toml") || n.eq_ignore_ascii_case("Idyll.pkg") || n == "src");
        if has && d.file_name().is_some_and(|n| n != "src") {
            out.push((case_name("resolve", dir, d), format!("entry {}\n", d.display())));
        }
    }
    for f in ["modules/lone/Script.idl", "modules/lone/Tool.idl", "modules/lone/lower.idl", "modules/lone/my-tool.idl", "modules/nested/src/Sub/Deep.idl", "features/Plain/src/Main.idl", "ws/shop/app/src/Main.idl", "corners/repo/tools/my-tool.idl"] {
        out.push((case_name("resolve-file", dir, &dir.join(f)), format!("entry {}\n", dir.join(f).display())));
    }
    for (i, d) in repo.iter().enumerate() {
        out.push((format!("resolve-repo-{i:02}"), format!("entry {}\n", d.display())));
    }
    let at = |rel: &str| dir.join(rel).display().to_string();
    for (name, text) in [
        ("several", format!("entry {}\nentry {}\nentry {}\n", at("ws/shop/app"), at("ws/shop/libs/text"), at("ws/shop/app"))),
        ("members", format!("entry {}\nentry {}\nentry {}\n", at("ws/shop/libs/util"), at("ws/shop/libs/text"), at("ws/shop/app"))),
        ("solo-none", format!("entry {}\nno-default-features\n", at("features/Solo"))),
        ("solo-fancy", format!("entry {}\nno-default-features\nfeature fancy\n", at("features/Solo"))),
        ("solo-all", format!("entry {}\nall-features\n", at("features/Solo"))),
        ("solo-loud", format!("entry {}\nfeature loud\nfeature loud\n", at("features/Solo"))),
        ("solo-unknown", format!("entry {}\nfeature gpu\n", at("features/Solo"))),
        ("solo-default", format!("entry {}\nfeature default\n", at("features/Solo"))),
        ("plain-gpu", format!("entry {}\nfeature gpu\n", at("features/Plain"))),
        ("flags-debug", format!("entry {}\ncfg fast\n", at("features/Flags"))),
        ("flags-gpu", format!("entry {}\ncfg feature=gpu\ncfg a, b = \"c\"\n", at("features/Flags"))),
        ("flags-release", format!("entry {}\nrelease\n", at("features/Flags"))),
        ("listed-debug", format!("entry {}\n", at("features/Listed"))),
        ("listed-release", format!("entry {}\nrelease\n", at("features/Listed"))),
        ("chosen-release", format!("entry {}\nrelease\n", at("chosen"))),
        ("shop-release", format!("entry {}\nrelease\n", at("ws/shop/app"))),
        ("profiles-release", format!("entry {}\nrelease\n", at("ws/profiles/app"))),
        ("rooted-release", format!("entry {}\nrelease\nall-features\n", at("ws/rooted"))),
        ("diamond-all", format!("entry {}\nall-features\nno-default-features\n", at("corners/deps/diamond/app"))),
        ("both-entries", format!("entry {}\nentry {}\n", at("features/Loud"), at("features/Both"))),
        ("cycle-entries", format!("entry {}\nentry {}\n", at("corners/deps/cycle/b"), at("corners/deps/cycle/a"))),
        ("stray-first", format!("entry {}\nentry {}\n", at("ws/shop/app"), at("ws/stray/stray"))),
        ("nowhere", format!("entry {}\n", at("no/such/place"))),
    ] {
        out.push((format!("resolve-asked-{name}"), text));
    }
    out
}

/// `workspace` cases: each workspace of the tree found from its root, a
/// member, a file and above; loaded; selections; and `add_member` on each
/// manifest text written for it, and on every manifest of the tree.
pub fn workspace_cases(dir: &Path, repo: &[PathBuf]) -> Vec<(String, String)> {
    let mut dirs = Vec::new();
    directories(dir, &mut dirs);
    let mut out: Vec<(String, String)> = Vec::new();
    for d in &dirs {
        out.push((case_name("workspace-find", dir, d), format!("find {}\nload {}\nselect {}\n", d.display(), d.display(), d.display())));
    }
    let at = |rel: &str| dir.join(rel).display().to_string();
    let shop = at("ws/shop");
    for (name, lines) in [
        (
            "shop",
            vec![
                format!("find {}", at("ws/shop/app/src/Main.idl")),
                format!("find {}", at("ws/shop/app/src")),
                format!("find {}", at("ws")),
                format!("find {}", at("ws/shop/nope")),
                format!("select {shop}"),
                format!("select {}", at("ws/shop/app")),
                format!("select {} -p Text", at("ws/shop/app/src")),
                format!("select {} --workspace --exclude App", at("ws/shop/app")),
                format!("select {shop} --workspace --exclude Nope"),
                format!("select {shop} -p nope"),
                format!("select {shop} -p Util -p Text -p Util"),
                format!("select {shop} --workspace"),
                format!("select {shop} --workspace --exclude App --exclude Text --exclude Util"),
            ],
        ),
        (
            "elsewhere",
            vec![
                format!("select {} --workspace", at("paths/app")),
                format!("select {} -p App", at("paths/app")),
                format!("select {} -p Util", at("paths/app")),
                format!("select {} -p App", at("paths/app/src/Main.idl")),
                format!("select {} -p X", at("modules/lone/Script.idl")),
                format!("select {}", at("modules/lone/Script.idl")),
                format!("select {}", at("modules/lone/lower.idl")),
            ],
        ),
        (
            "profiles",
            vec![
                format!("select {} --workspace", at("ws/profiles")),
                format!("select {} -p App", at("ws/profiles")),
                format!("select {} --workspace", at("corners/ws/rooted")),
                format!("select {}", at("corners/ws/rooted")),
                format!("select {}", at("corners/ws/rooted/m1/src")),
            ],
        ),
        ("defaults", vec![format!("select {}", at("ws/defaults")), format!("select {}", at("corners/ws/default"))]),
    ] {
        out.push((format!("workspace-asked-{name}"), lines.join("\n")));
    }
    let mut edits: Vec<String> = Vec::new();
    for d in &dirs {
        for f in ["Idyll.toml"].iter().map(|f| d.join(f)).filter(|f| f.is_file()) {
            edits.push(format!("add-member {} libs/new", f.display()));
        }
    }
    let mut texts: Vec<PathBuf> = std::fs::read_dir(dir.join("corners/ws/edits")).expect("the edits").flatten().map(|e| e.path()).collect();
    texts.sort();
    for f in texts {
        edits.push(format!("add-member {} app", f.display()));
    }
    for d in repo {
        edits.push(format!("add-member {} new/member", d.join("Idyll.toml").display()));
    }
    for (i, chunk) in edits.chunks(20).enumerate() {
        out.push((format!("workspace-edits-{i:02}"), chunk.join("\n")));
    }
    out
}

/// `semver` and `lock` cases: the corners.
pub fn text_cases(kind: &str, texts: &[&str]) -> Vec<(String, String)> {
    texts.iter().enumerate().map(|(i, t)| (format!("{kind}-{i:02}"), t.to_string())).collect()
}

// --- builds -----------------------------------------------------------------

/// The build a case asks for (`IdyllBoot cut`'s and `resolve`'s case: lines
/// `entry PATH`, `feature`, `release`, `cfg`, ..): its first entry, and how
/// it is configured.
pub fn build_config(text: &str) -> (PathBuf, idyll::pipeline::BuildConfig) {
    let mut entries: Vec<PathBuf> = Vec::new();
    let mut config = idyll::pipeline::BuildConfig::default();
    let mut profile = Profile::Debug;
    for line in saying(text) {
        match line.split(' ').collect::<Vec<_>>().as_slice() {
            ["entry", p] => entries.push(PathBuf::from(p)),
            ["feature", f] => config.features.push(f.to_string()),
            ["no-default-features"] => config.no_default_features = true,
            ["all-features"] => config.all_features = true,
            ["release"] => profile = Profile::Release,
            ["cfg", f] => config.cfg.push(f.to_string()),
            _ => {}
        }
    }
    let first = entries.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    config.profile = Resolved::resolve(profile, &first, ProfileConfig::default());
    (first, config)
}

fn plain() -> idyllic::pipeline::Options {
    idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false }
}

/// What the driver builds of a case (`pipeline::build`): the packages, or
/// what stopped it, as IdyllBoot/'s `cut` writes it: `(stopped) ..`, `(error)
/// NAME` for the first package that did not compile, `(nothing to run)`.
pub fn built(text: &str) -> Result<idyll::pipeline::BuildOutput, String> {
    let (entry, config) = build_config(text);
    let out = idyll::pipeline::build(&entry, config, &plain());
    if let Some(d) = &out.problem {
        return Err(format!("(stopped) {}", d.msg));
    }
    if let Some(r) = out.reported.iter().find(|r| r.errors() > 0) {
        return Err(format!("(error) {}", r.package));
    }
    if !out.runnable() {
        return Err("(nothing to run)".to_string());
    }
    Ok(out)
}

/// `cut`: the Cut the driver makes of a build, as `idyll build --emit cut`
/// writes it (`lower_compiled`, unmarked), or what it came to instead
/// (`built`), or `(not lowered)` and each reason.
pub fn cut_case(text: &str) -> String {
    let out = match built(text) {
        Ok(out) => out,
        Err(said) => return said,
    };
    let linked = idyllic::pipeline::lower_compiled(&out.packages(), &plain(), false);
    match &linked.cut {
        Some(cut) if linked.not_lowered.is_empty() => cut.clone(),
        _ => format!("(not lowered)\n{}", linked.not_lowered.join("\n")),
    }
}

/// What `idyll run` shows of a build run on Glade, and its status, as
/// IdyllBoot/'s `run` says it: what the program printed, then its answer (or
/// what it came to) on a line of its own; then `exit N`.
pub fn run_case(text: &str, args: &[String]) -> String {
    let out = match built(text) {
        Ok(out) => out,
        Err(said) => return said,
    };
    let linked = idyllic::pipeline::lower_compiled(&out.packages(), &plain(), true);
    let Some(cut) = linked.cut.clone().filter(|_| linked.not_lowered.is_empty()) else {
        return format!("(not lowered)\n{}", linked.not_lowered.join("\n"));
    };
    let mut ran = idyllic::pipeline::run_cut(&cut, &plain(), args.to_vec(), linked.ran_main, linked.body_type.clone());
    // what `idyll run` shows after what was printed, which it streams
    let printed = std::mem::take(&mut ran.printed);
    let shown = ran.display("", "", idyllic_diagnostics::OutputStyle::PLAIN);
    let code = match &ran.evaluation {
        Some(idyllic::pipeline::Evaluation::Exited(code)) => *code as u8 as i32,
        Some(idyllic::pipeline::Evaluation::Stopped(_) | idyllic::pipeline::Evaluation::Failed(_)) => 1,
        _ => 0,
    };
    format!("{printed}{}exit {code}", if shown.is_empty() { String::new() } else { format!("{shown}\n") })
}

/// `cut` cases: a build of each package of the tree with a manifest (each
/// directory `resolve_cases` builds alone), and of every example and
/// benchmark of the repository, copied under `dir` (a build writes its
/// `target` beside the package).
pub fn cut_cases(dir: &Path, repo: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = resolve_cases(dir, &[]).into_iter().filter(|(_, text)| saying(text).iter().filter(|l| l.starts_with("entry ")).count() == 1).collect();
    out.extend(repo_cases(dir, repo));
    out
}

/// A build of every example of the repository and every benchmark, copied
/// under `dir/repo`.
pub fn repo_cases(dir: &Path, repo: &Path) -> Vec<(String, String)> {
    let copy = dir.join("repo");
    let mut out = Vec::new();
    for top in ["examples", "bench"] {
        copy_tree(&repo.join(top), &copy.join(top));
    }
    let mut examples: Vec<PathBuf> = std::fs::read_dir(copy.join("examples")).expect("examples").flatten().map(|e| e.path()).filter(|p| p.join("Idyll.toml").is_file()).collect();
    examples.sort();
    for d in examples {
        out.push((case_name("cut-example", &copy, &d), format!("entry {}\n", d.display())));
    }
    let mut files = Vec::new();
    let mut benches: Vec<PathBuf> = std::fs::read_dir(copy.join("bench")).expect("bench").flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    benches.sort();
    for b in benches {
        let mut here: Vec<PathBuf> = std::fs::read_dir(&b).into_iter().flatten().flatten().map(|e| e.path()).collect();
        here.sort();
        for p in here {
            if p.extension().is_some_and(|x| x == "idl") {
                files.push(p);
            } else if p.is_dir() {
                let mut inner: Vec<PathBuf> = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "idl")).collect();
                inner.sort();
                files.extend(inner);
            }
        }
    }
    for f in files {
        out.push((case_name("cut-bench", &copy, &f), format!("entry {}\n", f.display())));
    }
    out
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a directory");
    for e in std::fs::read_dir(from).expect("a directory").flatten() {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() {
            if name != "target" && name != "build" {
                copy_tree(&p, &to.join(&name));
            }
        } else {
            std::fs::copy(&p, to.join(&name)).expect("a copy");
        }
    }
}

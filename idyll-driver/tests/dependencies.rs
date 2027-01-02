//! Git dependencies, end to end: fetched, built against, and pinned.
//!
//! The repository is made here rather than fetched from anywhere, so these need
//! no network -- only a `git` on the path, without which they skip.

mod common;

use common::{said, value};
use idyll::git::Net;
use idyll::lock::Lock;
use idyll::package::{DepSource, Dependency, GitRef, PackageGraph, Resolver};
use idyll::{Profile, pipeline};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A directory of this test's own, emptied first.
fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-dep-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

fn git(args: &[&str]) -> bool {
    Command::new("git").args(args).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Commit everything in the repository `d`, as `message`.
fn commit(d: &str, message: &str) -> bool {
    git(&["-C", d, "add", "-A"])
        && git(&["-C", d, "-c", "user.email=t@t", "-c", "user.name=t", "commit", "--quiet", "-m", message])
}

/// A library whose `greeting` is `answer`.
fn greeting(answer: &str) -> String {
    format!("@pub greeting : String\ngreeting = \"{answer}\"\n")
}

/// A one-commit package with the tag `v1.0.0`, as a repository to depend on.
/// `None` when there is no usable git, which is the signal to skip.
fn dependency_repo(what: &str, answer: &str) -> Option<PathBuf> {
    let dir = scratch(what);
    std::fs::create_dir_all(dir.join("src")).ok()?;
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Greet\"\nversion = \"0.1.0\"\n").ok()?;
    std::fs::write(dir.join("src/Lib.idl"), greeting(answer)).ok()?;
    let d = dir.display().to_string();
    let ok = git(&["init", "--quiet", "-b", "main", &d]) && commit(&d, "first") && git(&["-C", &d, "tag", "v1.0.0"]);
    ok.then_some(dir)
}

/// A package depending on `repo` at `v1.0.0`.
fn app_using(what: &str, repo: &Path) -> PathBuf {
    let dir = scratch(what);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nGreet = {{ git = \"{}\", tag = \"v1.0.0\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/Main.idl"), "use Greet (greeting)\n\ngreeting\n").unwrap();
    dir
}

/// Build `app` with a cache of this test's own.
///
/// A resolver rather than `IDYLL_HOME`: that variable is read by whatever
/// else is running at the same time, so setting it would move their cache
/// too.
fn build_in(app: &Path, cache: &str, set: impl FnOnce(&mut Resolver)) -> pipeline::BuildOutput {
    let mut resolver = Resolver::for_entry(app);
    resolver.cache = scratch(&format!("cache-{cache}"));
    set(&mut resolver);
    pipeline::build_resolved(app, Profile::Debug, &common::OPTS, &mut resolver)
}

#[test]
fn a_git_dependency_is_fetched_built_against_and_pinned() {
    let Some(repo) = dependency_repo("repo1", "hello from git") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app1", &repo);

    let out = build_in(&app, "one", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "\"hello from git\"");

    // The build wrote down what it used.
    let lock = Lock::load(&app);
    assert_eq!(lock.packages.len(), 1, "{:?}", lock.packages);
    let pinned = &lock.packages[0];
    assert_eq!(pinned.name, "Greet");
    assert!(pinned.source.starts_with("git+"), "{}", pinned.source);
    assert!(pinned.source.ends_with("?tag=v1.0.0"), "{}", pinned.source);
    assert_eq!(pinned.rev.len(), 40, "a full commit name");
    assert!(!pinned.tree.is_empty(), "a tree hash");
}

/// The lockfile is `Idyll.lock`, beside `Idyll.toml`; one by the name it had
/// before, `idyll.lock`, is what a build reads where there is no other, and
/// it takes the new name when the lock is next written.
#[test]
fn the_lockfile_is_idyll_lock_and_an_old_one_is_taken_over() {
    let Some(repo) = dependency_repo("repo-name", "named") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app-name", &repo);
    let out = build_in(&app, "name", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    let names = |dir: &Path| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".lock")).collect();
        v.sort();
        v
    };
    assert_eq!(names(&app), ["Idyll.lock"]);

    // as an install before this one left it
    let pinned = Lock::load(&app);
    std::fs::rename(app.join("Idyll.lock"), app.join("idyll.lock")).unwrap();
    assert_eq!(Lock::load(&app), pinned, "the old name is read");
    pinned.save(&app).unwrap();
    assert_eq!(names(&app), ["Idyll.lock"], "and renamed when the lock is written");
    assert_eq!(Lock::load(&app), pinned);
}

#[test]
fn a_second_build_needs_no_network() {
    let Some(repo) = dependency_repo("repo2", "cached") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app2", &repo);

    let cache = scratch("cache-two");
    let first = {
        let mut r = Resolver::for_entry(&app);
        r.cache = cache.clone();
        pipeline::build_resolved(&app, Profile::Debug, &common::OPTS, &mut r)
    };
    assert!(said(&first).is_empty(), "{:?}", said(&first));

    // The same graph again, offline and against the same cache. What was
    // pinned is already unpacked, so nothing has to be fetched.
    let mut resolver = Resolver::for_entry(&app);
    resolver.cache = cache;
    resolver.net = Net::Offline;
    let graph =
        PackageGraph::build_all_with(&[&app], &mut resolver).expect("an offline build of what is already cached");
    assert!(graph.packages.iter().any(|p| p.name == "Greet"), "the dependency is in the graph");
}

/// A workspace of members `One` and `Two`, each depending on a repository
/// of its own.
fn workspace_using(what: &str, one: &Path, two: &Path) -> PathBuf {
    let dir = scratch(what);
    std::fs::write(dir.join("Idyll.toml"), "[workspace]\nmembers = [\"one\", \"two\"]\n").unwrap();
    for (member, name, repo) in [("one", "One", one), ("two", "Two", two)] {
        let at = dir.join(member);
        std::fs::create_dir_all(at.join("src")).unwrap();
        std::fs::write(
            at.join("Idyll.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n\
                 [dependencies]\nGreet = {{ git = \"{}\", tag = \"v1.0.0\" }}\n",
                repo.display()
            ),
        )
        .unwrap();
        std::fs::write(at.join("src/Lib.idl"), "use Greet (greeting)\n\n@pub said : String\nsaid = greeting\n").unwrap();
    }
    dir
}

#[test]
fn a_build_of_one_member_keeps_what_the_others_pinned() {
    let (Some(a), Some(b)) = (dependency_repo("repo-one", "one"), dependency_repo("repo-two", "two")) else {
        eprintln!("skipped: no usable git");
        return;
    };
    let ws = workspace_using("ws", &a, &b);
    let (one, two) = (ws.join("one"), ws.join("two"));
    let cache = scratch("cache-ws");
    let discover = |entries: &[&Path]| {
        let mut resolver = Resolver::for_entry(&ws);
        resolver.cache = cache.clone();
        pipeline::discover_with(entries, &mut resolver).expect("the members resolve");
    };
    discover(&[&one, &two]);
    assert_eq!(Lock::load(&ws).packages.len(), 2);
    // one member, by itself or the other: the other's pin stays
    discover(&[&one]);
    assert_eq!(Lock::load(&ws).packages.len(), 2, "what the other member pinned");
    discover(&[&two]);
    assert_eq!(Lock::load(&ws).packages.len(), 2, "what the other member pinned");
    // and a build of everything still drops what nothing names any more
    std::fs::write(two.join("Idyll.toml"), "[package]\nname = \"Two\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(two.join("src/Lib.idl"), "@pub said : String\nsaid = \"two\"\n").unwrap();
    discover(&[&one, &two]);
    assert_eq!(Lock::load(&ws).packages.len(), 1, "what no manifest names");
}

#[test]
fn update_in_one_member_keeps_what_the_others_pinned() {
    let (Some(a), Some(b)) = (dependency_repo("repo-three", "one"), dependency_repo("repo-four", "two")) else {
        eprintln!("skipped: no usable git");
        return;
    };
    let ws = workspace_using("ws-update", &a, &b);
    let home = scratch("home-ws-update");
    let idyll = |dir: &Path, args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_idyll")).args(args).current_dir(dir).env("IDYLL_HOME", &home).output().expect("idyll runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    idyll(&ws, &["build", "--workspace"]);
    assert_eq!(Lock::load(&ws).packages.len(), 2);
    idyll(&ws.join("one"), &["update"]);
    assert_eq!(Lock::load(&ws).packages.len(), 2, "what the other member pinned");
    idyll(&ws, &["update"]);
    assert_eq!(Lock::load(&ws).packages.len(), 2, "a virtual root updates its members");
}

#[test]
fn a_locked_build_refuses_a_dependency_that_is_not_pinned() {
    let Some(repo) = dependency_repo("repo3", "unpinned") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app3", &repo);

    // No lockfile has been written, so there is nothing to build against.
    let mut resolver = Resolver::for_entry(&app);
    resolver.cache = scratch("cache-three");
    resolver.locked = true;
    let err = PackageGraph::build_all_with(&[&app], &mut resolver).expect_err("`--locked` with nothing pinned");
    assert!(err.msg.contains("Idyll.lock"), "{}", err.msg);
}

#[test]
fn a_tag_that_moved_stops_a_build_that_pinned_the_old_one() {
    let Some(repo) = dependency_repo("repo4", "before") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app4", &repo);

    // One machine builds and pins.
    let out = build_in(&app, "four-before", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    let pinned = Lock::load(&app).packages[0].rev.clone();

    // The tag is moved under it, as a force-push would move it.
    let d = repo.display().to_string();
    std::fs::write(repo.join("src/Lib.idl"), greeting("after")).unwrap();
    assert!(commit(&d, "second"));
    assert!(git(&["-C", &d, "tag", "-f", "v1.0.0"]));

    // Another machine builds from that lockfile with nothing cached -- what CI
    // does. The tag no longer names what was pinned, so it stops.
    let out = build_in(&app, "four-after", |_| {});
    let said = said(&out).join("\n");
    assert!(said.contains("now names commit"), "{said}");
    // And the commit it was pinned to is named, so the reader can see which.
    assert!(said.contains(&pinned[..9]), "{said}");
}

#[test]
fn a_path_dependency_is_not_pinned() {
    // There is nothing to pin: a directory is whatever is in it. Only git
    // dependencies belong in the lockfile.
    let dir = scratch("paths");
    let dep = dir.join("util");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(dep.join("Idyll.toml"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dep.join("src/Lib.idl"), "@pub answer : Int\nanswer = 42\n").unwrap();

    let app = dir.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
         [dependencies]\nUtil = { path = \"../util\" }\n",
    )
    .unwrap();
    std::fs::write(app.join("src/Main.idl"), "use Util (answer)\n\nanswer\n").unwrap();

    let out = build_in(&app, "paths", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "42");
    assert!(!app.join("Idyll.lock").exists(), "a path dependency should not write a lockfile");
}

#[test]
fn a_manifest_can_name_every_way_of_choosing_a_commit() {
    let dir = scratch("manifest");
    std::fs::write(
        dir.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
         a = { git = \"https://e.com/a\" }\n\
         b = { git = \"https://e.com/b\", branch = \"dev\" }\n\
         c = { git = \"https://e.com/c\", tag = \"v1\" }\n\
         d = { git = \"https://e.com/d\", rev = \"abc123\" }\n",
    )
    .unwrap();
    let m = idyll::package::Manifest::load(&dir).unwrap().unwrap();
    let want = |name: &str, r: GitRef| Dependency {
        name: name.to_string(),
        source: DepSource::Git { url: format!("https://e.com/{name}"), reference: r },
        features: Vec::new(),
        default_features: true,
    };
    assert_eq!(m.deps.len(), 4, "{:?}", m.deps);
    assert_eq!(m.deps[0], want("a", GitRef::Default));
    assert_eq!(m.deps[1], want("b", GitRef::Branch("dev".into())));
    assert_eq!(m.deps[2], want("c", GitRef::Tag("v1".into())));
    assert_eq!(m.deps[3], want("d", GitRef::Rev("abc123".into())));
}

#[test]
fn naming_two_ways_of_choosing_a_commit_is_refused() {
    // Which was meant cannot be guessed, so it is said rather than picked.
    let dir = scratch("conflict");
    std::fs::write(
        dir.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
         a = { git = \"https://e.com/a\", branch = \"main\", tag = \"v1\" }\n",
    )
    .unwrap();
    let m = idyll::package::Manifest::load(&dir).unwrap().unwrap();
    assert!(m.deps.is_empty(), "{:?}", m.deps);
    assert!(m.problems.iter().any(|p| p.contains("only one of")), "{:?}", m.problems);
}

#[test]
fn update_moves_a_branch_forward_and_a_build_does_not() {
    let Some(repo) = dependency_repo("repo5", "first") else {
        eprintln!("skipped: no usable git");
        return;
    };
    // Following the branch, not the tag: a branch is what moves.
    let app = scratch("app5");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Idyll.toml"),
        format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nGreet = {{ git = \"{}\", branch = \"main\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(app.join("src/Main.idl"), "use Greet (greeting)\n\ngreeting\n").unwrap();

    let cache = scratch("cache-five");
    let build = |set: fn(&mut Resolver)| {
        let mut r = Resolver::for_entry(&app);
        r.cache = cache.clone();
        set(&mut r);
        pipeline::build_resolved(&app, Profile::Debug, &common::OPTS, &mut r)
    };

    let out = build(|_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "\"first\"");
    let pinned = Lock::load(&app).packages[0].rev.clone();

    // The branch moves.
    let d = repo.display().to_string();
    std::fs::write(repo.join("src/Lib.idl"), greeting("second")).unwrap();
    assert!(commit(&d, "two"));

    // An ordinary build must not follow it: the lockfile says which commit.
    let out = build(|_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "\"first\"", "a build followed the branch instead of the lockfile");

    // Updating is how it moves, and it is then pinned to the new commit.
    let out = build(|r| r.update = true);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "\"second\"");
    let now = Lock::load(&app).packages[0].rev.clone();
    assert_ne!(now, pinned, "the lockfile still names the old commit");
}

// --- releases ---------------------------------------------------------------

/// A repository whose every release tags a `label` saying which it is.
fn released_repo(what: &str, releases: &[&str]) -> Option<PathBuf> {
    let dir = scratch(what);
    std::fs::create_dir_all(dir.join("src")).ok()?;
    let d = dir.display().to_string();
    if !git(&["init", "--quiet", "-b", "main", &d]) {
        return None;
    }
    for release in releases {
        std::fs::write(dir.join("Idyll.toml"), format!("[package]\nname = \"Widget\"\nversion = \"{release}\"\n"))
            .ok()?;
        std::fs::write(
            dir.join("src/Lib.idl"),
            format!("@pub label : String\nlabel = \"{release}\"\n\n@pub data Tag = Tag Int\n"),
        )
        .ok()?;
        let ok = commit(&d, release) && git(&["-C", &d, "tag", &format!("v{release}")]);
        if !ok {
            return None;
        }
    }
    Some(dir)
}

/// An app wanting `version` of `repo`, whose value shows which release it
/// was built against.
fn app_wanting(what: &str, repo: &Path, version: &str) -> PathBuf {
    let dir = scratch(what);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nWidget = {{ git = \"{}\", version = \"{version}\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/Main.idl"), "use Widget (label)\n\nlabel\n").unwrap();
    dir
}

/// Two libraries, each wanting a release of `repo`, and an app printing the
/// label each was built against. `libs` is each library's directory, name
/// and the version it wants.
fn libraries_wanting(what: &str, repo: &Path, libs: [(&str, &str, &str); 2]) -> PathBuf {
    let dir = scratch(what);
    for (lib, name, want) in libs {
        let at = dir.join(lib);
        std::fs::create_dir_all(at.join("src")).unwrap();
        std::fs::write(
            at.join("Idyll.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n\
                 [dependencies]\nWidget = {{ git = \"{}\", version = \"{want}\" }}\n",
                repo.display()
            ),
        )
        .unwrap();
        std::fs::write(
            at.join("src/Lib.idl"),
            format!("use Widget (label)\n\n@pub {lib}Label : String\n{lib}Label = label\n"),
        )
        .unwrap();
    }
    let [(a, an, _), (b, bn, _)] = libs;
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\n{an} = {{ path = \"{a}\" }}\n{bn} = {{ path = \"{b}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/Main.idl"),
        format!(
            "use {an} ({a}Label)\nuse {bn} ({b}Label)\n\n\
             main : () -> () ! Eff\nmain () = let u = writeLine {a}Label in writeLine {b}Label\n"
        ),
    )
    .unwrap();
    dir
}

#[test]
fn a_version_takes_the_newest_release_that_does_not_break_it() {
    let Some(repo) = released_repo("rel-newest", &["0.1.0", "0.1.1", "0.2.0"]) else {
        return;
    };
    let app = app_wanting("rel-newest-app", &repo, "0.1.0");
    let out = build_in(&app, "rel-newest", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    // 0.1.1, not 0.2.0: below 1.0 the minor is the breaking digit.
    assert_eq!(value(&out), "\"0.1.1\"");
}

/// `0.1` is `0.1.0`, and `1` is `1.0.0`: what is built, and what the
/// lockfile says of it, which a `--locked` build then agrees with.
#[test]
fn a_shorter_version_takes_what_it_begins() {
    let Some(repo) = released_repo("rel-short", &["0.1.0", "0.1.1", "0.2.0", "1.0.0", "1.3.0", "2.0.0"]) else {
        return;
    };
    for (version, takes) in [("0.1", "0.1.1"), ("1", "1.3.0")] {
        let app = app_wanting("rel-short-app", &repo, version);
        let cache = scratch("cache-rel-short");
        for locked in [false, true] {
            let mut resolver = resolver_in(&app, &cache);
            resolver.locked = locked;
            let out = pipeline::build_resolved(&app, Profile::Debug, &common::OPTS, &mut resolver);
            assert!(said(&out).is_empty(), "{version}: {:?}", said(&out));
            assert_eq!(value(&out), format!("\"{takes}\""), "{version}");
        }
    }
}

/// What a repository's manifest says that this idyll does not know is no
/// reason not to build what depends on it.
#[test]
fn a_git_dependency_may_say_what_this_idyll_does_not_know() {
    let Some(repo) = dependency_repo("repo-newer", "from the future") else {
        return;
    };
    let d = repo.display().to_string();
    std::fs::write(
        repo.join("Idyll.toml"),
        "[package]\nname = \"Greet\"\nversion = \"0.1.0\"\nedition = \"2030\"\n\n[lints]\nall = \"deny\"\n\n[profile.release]\nspeed = 11\n\n\
         [dependencies]\nInner = { path = \"inner\", public = true }\n",
    )
    .unwrap();
    common::write(&repo.join("inner/Idyll.toml"), "[package]\nname = \"Inner\"\nversion = \"0.1.0\"\n");
    common::write(&repo.join("inner/src/Lib.idl"), "@pub one : Int\none = 1\n");
    if !(commit(&d, "newer") && git(&["-C", &d, "tag", "-f", "v1.0.0"])) {
        return;
    }
    let out = build_in(&app_using("app-newer", &repo), "newer", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(value(&out), "\"from the future\"");
}

#[test]
fn the_release_a_version_resolved_to_is_written_to_the_lockfile() {
    let Some(repo) = released_repo("rel-lock", &["1.0.0", "1.1.0"]) else {
        return;
    };
    let app = app_wanting("rel-lock-app", &repo, "1.0.0");
    let out = build_in(&app, "rel-lock", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    let lock = Lock::load(&app);
    let entry = lock.packages.iter().find(|p| p.name == "Widget").expect("a locked widget");
    assert_eq!(entry.version.as_deref(), Some("1.1.0"));
    assert!(entry.source.ends_with("?version=1.0.0"), "{}", entry.source);
}

/// A tag that is no version, though it begins as one, is no release.
#[test]
fn a_malformed_tag_is_not_a_release() {
    let Some(repo) = released_repo("rel-malformed", &["1.2.0"]) else {
        return;
    };
    for tag in ["v1.9.0+", "v1.9.0+bad_extra"] {
        assert!(git(&["-C", &repo.display().to_string(), "tag", tag]), "{tag}");
    }
    let app = app_wanting("rel-malformed-app", &repo, "1.2");
    pipeline::discover_with(&[&app], &mut resolver_in(&app, &scratch("cache-rel-malformed"))).unwrap_or_else(|d| panic!("{}", d.msg));
    assert_eq!(Lock::load(&app).packages[0].version.as_deref(), Some("1.2.0"));
}

/// Tag a further `release` of a repository [`released_repo`] made.
fn release(repo: &Path, release: &str) {
    let d = repo.display().to_string();
    std::fs::write(repo.join("Idyll.toml"), format!("[package]\nname = \"Widget\"\nversion = \"{release}\"\n")).unwrap();
    std::fs::write(
        repo.join("src/Lib.idl"),
        format!("@pub label : String\nlabel = \"{release}\"\n\n@pub data Tag = Tag Int\n"),
    )
    .unwrap();
    assert!(commit(&d, release) && git(&["-C", &d, "tag", &format!("v{release}")]));
}

/// What is locked stays as it is until `idyll update`, whatever is released
/// since: here, on another machine that has fetched nothing yet, and where
/// `--locked` refuses any change.
#[test]
fn a_release_after_the_lock_changes_nothing() {
    let Some(repo) = released_repo("rel-after", &["1.0.0"]) else {
        return;
    };
    let app = app_wanting("rel-after-app", &repo, "1.0.0");
    let here = scratch("cache-rel-after");
    let build = |cache: &Path, set: fn(&mut Resolver)| {
        let mut r = Resolver::for_entry(&app);
        r.cache = cache.to_path_buf();
        set(&mut r);
        let out = pipeline::build_resolved(&app, Profile::Debug, &common::OPTS, &mut r);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        value(&out)
    };
    assert_eq!(build(&here, |_| {}), "\"1.0.0\"");
    let written = || std::fs::read_to_string(app.join("Idyll.lock")).unwrap();
    let locked = written();

    release(&repo, "1.1.0");
    assert_eq!(build(&here, |_| {}), "\"1.0.0\"");
    assert_eq!(written(), locked, "in the same cache");
    assert_eq!(build(&scratch("cache-rel-after-elsewhere"), |_| {}), "\"1.0.0\"");
    assert_eq!(written(), locked, "in a cache of its own");
    assert_eq!(build(&scratch("cache-rel-after-locked"), |r| r.locked = true), "\"1.0.0\"");

    // and an update takes it, the version and the commit both
    assert_eq!(build(&here, |r| r.update = true), "\"1.1.0\"");
    let entry = &Lock::load(&app).packages[0];
    assert_eq!(entry.version.as_deref(), Some("1.1.0"));
    assert!(!locked.contains(&entry.rev), "{entry:?}");
}

/// A library that comes to want a later release takes the other library with
/// it: both are built against one copy, and the lock says one commit of both.
#[test]
fn a_locked_release_too_old_for_one_moves_for_all() {
    let Some(repo) = released_repo("rel-raise", &["1.0.0"]) else {
        return;
    };
    let app = libraries_wanting("rel-raise-app", &repo, [("one", "One", "1.0.0"), ("two", "Two", "1.0")]);
    let cache = scratch("cache-rel-raise");
    let build = || {
        let mut r = Resolver::for_entry(&app);
        r.cache = cache.clone();
        let out = pipeline::build_resolved(&app, Profile::Debug, &common::OPTS, &mut r);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
    };
    let entries = || -> Vec<(Option<String>, String)> {
        Lock::load(&app).packages.into_iter().map(|p| (p.version, p.rev)).collect()
    };
    build();
    let first = entries();
    assert!(first.iter().all(|(v, _)| v.as_deref() == Some("1.0.0")), "{first:?}");

    release(&repo, "1.1.0");
    release(&repo, "1.2.0");
    let two = app.join("two/Idyll.toml");
    let text = std::fs::read_to_string(&two).unwrap();
    std::fs::write(&two, text.replace("version = \"1.0\"", "version = \"1.1.0\"")).unwrap();
    build();
    let then = entries();
    assert!(then.iter().all(|(v, _)| v.as_deref() == Some("1.2.0")), "{then:?}");
    assert!(then.iter().all(|(_, rev)| *rev == then[0].1 && *rev != first[0].1), "{first:?} {then:?}");
}

#[test]
fn a_version_with_no_release_to_meet_it_says_what_there_is() {
    let Some(repo) = released_repo("rel-none", &["0.1.0", "0.2.0"]) else {
        return;
    };
    let app = app_wanting("rel-none-app", &repo, "3.0.0");
    let out = build_in(&app, "rel-none", |_| {});
    let said = format!("{:?}", said(&out));
    assert!(said.contains("no release of `Widget`"), "{said}");
    assert!(said.contains("0.2.0"), "{said}");
}

#[test]
fn a_repository_with_no_releases_says_so_rather_than_guessing() {
    let Some(repo) = dependency_repo("rel-untagged", "hi") else {
        return;
    };
    // The repository has `v1.0.0`, so ask for something no tag can meet: a
    // release of a repository that tags none is the case this names.
    let dir = scratch("rel-untagged-app");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nGreet = {{ git = \"{}\", version = \"2.0.0\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/Main.idl"), "use Greet (greeting)\n\ngreeting\n").unwrap();
    let out = build_in(&dir, "rel-untagged", |_| {});
    let said = format!("{:?}", said(&out));
    assert!(said.contains("no release of `Greet`"), "{said}");
}

#[test]
fn everything_that_can_share_a_release_shares_one() {
    let Some(repo) = released_repo("rel-share", &["1.0.0", "1.2.0", "1.4.0"]) else {
        return;
    };
    // Two libraries want different releases of one package, and both are met
    // by the newest: the build takes one copy, not two.
    let dir = libraries_wanting("rel-share-app", &repo, [("one", "One", "1.0.0"), ("two", "Two", "1.2.0")]);
    let cache = scratch("cache-rel-share");
    let mut resolver = Resolver::for_entry(&dir);
    resolver.cache = cache.clone();
    let out = pipeline::build_resolved(&dir, Profile::Debug, &common::OPTS, &mut resolver);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::printed(&out), "1.4.0\n1.4.0\n");
    // (Against the same cache, rather than `~/.idyll`: what was pinned is
    // already there.)
    let mut resolver = Resolver::for_entry(&dir);
    resolver.cache = cache;
    let graph = PackageGraph::build_all_with(&[&dir], &mut resolver).expect("a graph");
    let copies = graph.packages.iter().filter(|p| p.name == "Widget").count();
    assert_eq!(copies, 1, "one release serves both");
}

/// The releases of `repo` that a build of `libs` takes, or why there is no
/// build; and whether it wrote a lockfile.
fn shared(what: &str, repo: &Path, libs: [(&str, &str, &str); 2]) -> (Result<Vec<String>, String>, bool) {
    let dir = libraries_wanting(&format!("{what}-app"), repo, libs);
    let taken = pipeline::discover_with(&[&dir], &mut resolver_in(&dir, &scratch(&format!("cache-{what}"))))
        .map(|g| versions_of(&g, "Widget"))
        .map_err(|d| d.msg);
    (taken, dir.join("Idyll.lock").exists())
}

/// The version of every copy of `package` in a build.
fn versions_of(graph: &PackageGraph, package: &str) -> Vec<String> {
    graph.packages.iter().filter(|p| p.name == package).filter_map(|p| p.version.clone()).collect()
}

/// A pre-release is only for whoever asks for one: beside a requirement that
/// does not, only the release after it will do, and where there is none the
/// build stops and says who asks for what -- whichever is come to first.
#[test]
fn a_pre_release_one_asks_for_is_not_given_to_another() {
    let Some(repo) = released_repo("rel-pre", &["1.0.0", "1.1.0-rc.1"]) else {
        return;
    };
    let stable = ("one", "One", "1.0.0");
    let candidate = ("two", "Two", "1.1.0-rc.1");
    for (what, libs) in [("rel-pre-stable-first", [stable, candidate]), ("rel-pre-last", [candidate, stable])] {
        let (taken, locked) = shared(what, &repo, libs);
        let said = taken.expect_err("no release is both");
        for want in ["`One` asks for 1.0.0", "`Two` asks for 1.1.0-rc.1", "it has 1.1.0-rc.1, 1.0.0"] {
            assert!(said.contains(want), "{what}: no {want:?} in {said}");
        }
        assert!(!locked, "{what}: a lockfile of a build there is not");
    }

    release(&repo, "1.1.0");
    for (what, libs) in [("rel-pre-released", [stable, candidate]), ("rel-pre-released-last", [candidate, stable])] {
        assert_eq!(shared(what, &repo, libs), (Ok(vec!["1.1.0".to_string()]), true), "{what}");
    }
}

/// What a release asked for does not count once a later one is built with
/// instead: it does not stop the build, and nothing of it is in the lockfile.
#[test]
fn a_release_passed_over_asks_for_nothing() {
    let (Some(widget), Some(gadget)) = (released_repo("rel-over-widget", &["1.0.0", "1.1.0-rc.1"]), released_repo("rel-over-gadget", &[]))
    else {
        return;
    };
    // each release of Gadget wants a Widget the other cannot be built with
    let gadgets = |release: &str, wants: &str| {
        let d = gadget.display().to_string();
        std::fs::write(
            gadget.join("Idyll.toml"),
            format!(
                "[package]\nname = \"Gadget\"\nversion = \"{release}\"\n\n\
                 [dependencies]\nWidget = {{ git = \"{}\", version = \"{wants}\" }}\n",
                widget.display()
            ),
        )
        .unwrap();
        std::fs::write(gadget.join("src/Lib.idl"), "@pub use Widget (label)\n").unwrap();
        assert!(commit(&d, release) && git(&["-C", &d, "tag", &format!("v{release}")]));
    };
    gadgets("1.0.0", "1.0.0");
    let app = libraries_wanting("rel-over-app", &gadget, [("one", "One", "1.0.0"), ("two", "Two", "1.0")]);
    for lib in ["one", "two"] {
        let manifest = app.join(lib).join("Idyll.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(&manifest, text.replace("Widget =", "Gadget =")).unwrap();
    }
    let cache = scratch("cache-rel-over");
    let graph = || pipeline::discover_with(&[&app], &mut resolver_in(&app, &cache)).unwrap_or_else(|d| panic!("{}", d.msg));
    assert_eq!(versions_of(&graph(), "Widget"), ["1.0.0"]);

    gadgets("1.1.0", "1.1.0-rc.1");
    let two = app.join("two/Idyll.toml");
    let text = std::fs::read_to_string(&two).unwrap();
    std::fs::write(&two, text.replace("version = \"1.0\"", "version = \"1.1.0\"")).unwrap();
    // (come to first, the pre-release cannot be met beside what Gadget 1.0.0
    // asks for, until a later library passes that over)
    let manifest = app.join("Idyll.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let first = format!("[dependencies]\nWidget = {{ git = \"{}\", version = \"1.1.0-rc.1\" }}\n", widget.display());
    let lock_file = app.join("Idyll.lock");
    let before = std::fs::read_to_string(&lock_file).unwrap();
    std::fs::write(&manifest, text.replace("[dependencies]\n", &first)).unwrap();
    assert_eq!(versions_of(&graph(), "Widget"), ["1.1.0-rc.1"]);
    std::fs::write(&manifest, text).unwrap();
    std::fs::write(&lock_file, before).unwrap();

    let graph = graph();
    assert_eq!((versions_of(&graph, "Gadget"), versions_of(&graph, "Widget")), (vec!["1.1.0".into()], vec!["1.1.0-rc.1".into()]));
    let mut locked: Vec<(String, Option<String>)> = Lock::load(&app).packages.into_iter().map(|p| (p.name, p.version)).collect();
    locked.sort();
    locked.dedup();
    assert_eq!(locked, [("Gadget".into(), Some("1.1.0".into())), ("Widget".into(), Some("1.1.0-rc.1".into()))]);
}

#[test]
fn requirements_that_cannot_meet_take_a_copy_each() {
    let Some(repo) = released_repo("rel-two", &["0.1.0", "0.2.0"]) else {
        return;
    };
    let dir = libraries_wanting("rel-two-app", &repo, [("old", "Old", "0.1.0"), ("new", "New", "0.2.0")]);
    let out = build_in(&dir, "rel-two", |_| {});
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    // `0.1` and `0.2` cannot be met by one release, so both are built, and
    // each library gets the one it asked for.
    assert_eq!(common::printed(&out), "0.1.0\n0.2.0\n");
}

#[test]
fn two_copies_of_a_package_declare_two_types() {
    let Some(repo) = released_repo("rel-types", &["0.1.0", "0.2.0"]) else {
        return;
    };
    let dir = scratch("rel-types-app");
    std::fs::create_dir_all(dir.join("maker/src")).unwrap();
    std::fs::write(
        dir.join("maker/Idyll.toml"),
        format!(
            "[package]\nname = \"Maker\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nWidget = {{ git = \"{}\", version = \"0.1.0\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("maker/src/Lib.idl"), "use Widget (Tag)\n\n@pub aTag : Tag\naTag = Tag.Tag 1\n").unwrap();
    std::fs::create_dir_all(dir.join("taker/src")).unwrap();
    std::fs::write(
        dir.join("taker/Idyll.toml"),
        format!(
            "[package]\nname = \"Taker\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nWidget = {{ git = \"{}\", version = \"0.2.0\" }}\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("taker/src/Lib.idl"),
        "use Widget (Tag)\n\n@pub takeTag : Tag -> Int\ntakeTag t = case t of\n  Tag.Tag n -> n\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
         [dependencies]\nMaker = { path = \"maker\" }\nTaker = { path = \"taker\" }\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/Main.idl"), "use Maker (aTag)\nuse Taker (takeTag)\n\ntakeTag aTag\n").unwrap();
    let out = build_in(&dir, "rel-types", |_| {});
    let said = format!("{:?}", said(&out));
    // One package's `Tag` is not the other's. (The message does not yet say
    // which is which by version, as `Tag (from Widget@0.1.0)` would: both are
    // printed `Tag`.)
    assert!(said.contains("type mismatch: expected Tag, but this has type Tag"), "{said}");
}

#[test]
fn a_version_dependency_reads_back_as_one() {
    let dir = scratch("rel-manifest");
    std::fs::write(
        dir.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
         a = { git = \"https://e.com/a\", version = \"1.2.0\" }\n",
    )
    .unwrap();
    let m = idyll::package::Manifest::load(&dir).unwrap().unwrap();
    assert_eq!(
        m.deps[0],
        Dependency {
            name: "a".to_string(),
            source: DepSource::Git {
                url: "https://e.com/a".to_string(),
                reference: GitRef::Version(idyll::semver::Req::parse("1.2.0").unwrap()),
            },
            features: Vec::new(),
            default_features: true,
        }
    );
}

/// A resolver of this test's own, with its own cache.
fn resolver_in(app: &Path, cache: &Path) -> Resolver {
    let mut r = Resolver::for_entry(app);
    r.cache = cache.to_path_buf();
    r
}

/// `--locked` leaves the lockfile exactly as it is: a build that would
/// rewrite it -- an entry nothing uses any more, a tree that is not the
/// commit's -- stops instead.
#[test]
fn a_locked_build_leaves_the_lockfile_as_it_is() {
    let Some(repo) = dependency_repo("repo-locked", "locked") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app-locked", &repo);
    let cache = scratch("cache-locked");
    pipeline::discover_with(&[&app], &mut resolver_in(&app, &cache)).expect("a first build pins");
    let lock_file = app.join("Idyll.lock");
    let pinned = std::fs::read_to_string(&lock_file).unwrap();

    // as it was written: a locked build goes ahead
    let mut r = resolver_in(&app, &cache);
    r.locked = true;
    pipeline::discover_with(&[&app], &mut r).expect("nothing to change");

    let stale = format!("{pinned}\n[[package]]\nname = \"Gone\"\nsource = \"git+https://example.com/gone\"\nrev = \"{}\"\n", "b".repeat(40));
    std::fs::write(&lock_file, &stale).unwrap();
    let mut r = resolver_in(&app, &cache);
    r.locked = true;
    let err = pipeline::discover_with(&[&app], &mut r).expect_err("a lockfile that would change");
    assert!(err.msg.contains("--locked"), "{}", err.msg);
    assert_eq!(std::fs::read_to_string(&lock_file).unwrap(), stale, "untouched");
}

/// The lockfile's `tree` is checked: a commit whose source is not the tree
/// recorded for it stops the build rather than being written over.
#[test]
fn a_tree_that_is_not_the_commits_is_refused() {
    let Some(repo) = dependency_repo("repo-tree", "tree") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app-tree", &repo);
    let cache = scratch("cache-tree");
    pipeline::discover_with(&[&app], &mut resolver_in(&app, &cache)).expect("a first build pins");
    let lock_file = app.join("Idyll.lock");
    let real = Lock::load(&app).packages[0].tree.clone();
    let wrong = std::fs::read_to_string(&lock_file).unwrap().replace(&real, &"0".repeat(40));
    std::fs::write(&lock_file, &wrong).unwrap();
    for cache in [cache, scratch("cache-tree-fresh")] {
        let err = pipeline::discover_with(&[&app], &mut resolver_in(&app, &cache)).expect_err("a tree that is not the commit's");
        assert!(err.msg.contains("tree") && err.msg.contains("Idyll.lock"), "{}", err.msg);
        assert_eq!(std::fs::read_to_string(&lock_file).unwrap(), wrong, "untouched");
    }
}

/// A checkout in the cache is the commit it is named for: one edited since
/// it was unpacked is unpacked again, not built as it now is.
#[test]
fn a_checkout_edited_in_the_cache_is_not_built_as_it_is() {
    let Some(repo) = dependency_repo("repo-edited", "as committed") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app-edited", &repo);
    let cache = scratch("cache-edited");
    let graph = pipeline::discover_with(&[&app], &mut resolver_in(&app, &cache)).expect("a first build pins");
    let greet = graph.packages.iter().find(|p| p.name == "Greet").expect("the dependency");
    let lib = greet.root.join("src/Lib.idl");
    std::fs::write(&lib, greeting("edited in the cache")).unwrap();
    std::fs::write(greet.root.join("src/Extra.idl"), "@pub x : Int\nx = 1\n").unwrap();
    let mut r = resolver_in(&app, &cache);
    r.net = Net::Offline;
    let graph = pipeline::discover_with(&[&app], &mut r).expect("built from the commit");
    let greet = graph.packages.iter().find(|p| p.name == "Greet").expect("the dependency");
    let text: Vec<&str> = greet.modules.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(text, [greeting("as committed").as_str()]);
}

/// A git dependency's path dependencies are its own repository's: one that
/// is anywhere else on the machine is refused, and one inside is built.
#[test]
fn a_git_dependency_depends_only_on_paths_in_its_own_repository() {
    let dir = scratch("confined");
    let elsewhere = dir.join("Elsewhere");
    std::fs::create_dir_all(elsewhere.join("src")).unwrap();
    std::fs::write(elsewhere.join("Idyll.toml"), "[package]\nname = \"Elsewhere\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(elsewhere.join("src/Lib.idl"), "@pub x : Int\nx = 1\n").unwrap();
    for (what, path, ok) in [
        ("absolute", elsewhere.display().to_string(), false),
        ("up", "../../../../../../../../../../../..".to_string() + &elsewhere.display().to_string(), false),
        ("inside", "libs/Inner".to_string(), true),
    ] {
        let Some(repo) = dependency_repo(&format!("repo-confined-{what}"), "confined") else {
            eprintln!("skipped: no usable git");
            return;
        };
        std::fs::create_dir_all(repo.join("libs/Inner/src")).unwrap();
        std::fs::write(repo.join("libs/Inner/Idyll.toml"), "[package]\nname = \"Inner\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::write(repo.join("libs/Inner/src/Lib.idl"), "@pub x : Int\nx = 1\n").unwrap();
        std::fs::write(
            repo.join("Idyll.toml"),
            format!("[package]\nname = \"Greet\"\nversion = \"0.1.0\"\n\n[dependencies]\nOther = {{ path = \"{path}\" }}\n"),
        )
        .unwrap();
        let d = repo.display().to_string();
        assert!(commit(&d, "with a path dependency") && git(&["-C", &d, "tag", "-f", "v1.0.0"]));
        let app = app_using(&format!("app-confined-{what}"), &repo);
        let got = pipeline::discover_with(&[&app], &mut resolver_in(&app, &scratch(&format!("cache-confined-{what}"))));
        match (ok, got) {
            (true, Ok(graph)) => assert!(graph.packages.iter().any(|p| p.name == "Inner")),
            (false, Err(e)) => assert!(e.msg.contains("inside its own repository"), "{what}: {}", e.msg),
            (_, other) => panic!("{what}: {:?}", other.map(|g| g.packages.iter().map(|p| p.name.clone()).collect::<Vec<_>>())),
        }
    }
}

/// A version is a release, and nothing else: one that is a path is
/// refused before anything is written by it.
#[test]
fn a_version_that_is_not_a_release_is_refused() {
    let dir = scratch("bad-version");
    let app = dir.join("Deep/Er/App");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0/../../../../escaped\"\n").unwrap();
    std::fs::write(app.join("src/Main.idl"), "1\n").unwrap();
    let out = build_in(&app, "bad-version", |_| {});
    let said = said(&out).join("\n");
    assert!(said.contains("is not a version"), "{said}");
    let mut stray = Vec::new();
    for d in [dir.clone(), dir.join("Deep"), dir.join("Deep/Er")] {
        stray.extend(std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "ipk")));
    }
    assert!(stray.is_empty(), "{stray:?}");
}

/// A library with a type of its own, `Reply`, to write signatures with.
fn reply_repo(what: &str) -> Option<PathBuf> {
    let dir = scratch(what);
    std::fs::create_dir_all(dir.join("src")).ok()?;
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Greet\"\nversion = \"0.1.0\"\n").ok()?;
    std::fs::write(dir.join("src/Lib.idl"), "@pub data Reply = Said String | Leave String\n").ok()?;
    let d = dir.display().to_string();
    let ok = git(&["init", "--quiet", "-b", "main", &d]) && commit(&d, "first") && git(&["-C", &d, "tag", "v1.0.0"]);
    ok.then_some(dir)
}

#[test]
fn lint_reads_the_package_with_its_dependencies_fetched() {
    let Some(repo) = reply_repo("repo-lint") else {
        eprintln!("skipped: no usable git");
        return;
    };
    let app = app_using("app-lint", &repo);
    // `rest`'s `[]` is needed: without it an unused `rest` would be graded
    // `[0..1]`, which `table` refuses. Only a checker that has `Reply` can
    // say so; one reading the file without `Greet` said it could go.
    std::fs::write(
        app.join("src/Main.idl"),
        "use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\nuse Greet (Reply)\n\n\
         table : Vector (() -> String -> Reply)\ntable = V.fromList #[bye]\n\n\
         bye : () -> (rest : [] String) -> Reply\nbye u rest = Reply.Leave \"bye\"\n\n\
         V.length table\n",
    )
    .unwrap();
    // a home of its own, with nothing fetched into it yet
    let home = scratch("home-lint");
    let out = Command::new(env!("CARGO_BIN_EXE_idyll")).args(["lint", "--deny", "warnings", "."]).current_dir(&app).env("IDYLL_HOME", &home).output().expect("idyll runs");
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{said}");
    assert!(!said.contains("default-grade"), "{said}");
}

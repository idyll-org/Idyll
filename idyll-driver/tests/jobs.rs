//! How much of a build runs at once (`idyll::jobs`): packages side by side,
//! and with `parallel-parts` a package's parts too. What is built does not
//! depend on it.

mod common;

use common::{on_big_stack, said, write};
use idyll::pipeline;
use idyll::profile::Profile;
use std::path::PathBuf;

/// A directory of our own, named after the test so concurrent ones do not
/// collide.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-jobs-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

/// `app`, which uses `util` and `text`, which do not use each other: so
/// that two packages can compile at once. `util` has parts that import each
/// other in a circle, and one besides; `app` builds with this `[build]`.
fn packages(who: &str, build: &str) -> PathBuf {
    let root = scratch(who);
    write(&root.join("util/Idyll.toml"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n");
    write(
        &root.join("util/src/Lib.idl"),
        "use Twice (twice)\nuse Even (isEven)\n\n@pub double : Int -> Int\ndouble x = twice x\n\n@pub parity : Int -> Bool\nparity n = isEven n\n",
    );
    write(&root.join("util/src/Twice.idl"), "@pub twice : Int -> Int\ntwice x = x + x\n");
    write(&root.join("util/src/Even.idl"), "use Odd (isOdd)\n\n@pub isEven : Int -> Bool\nisEven n = if n <= 0 then True else isOdd (n - 1)\n");
    write(&root.join("util/src/Odd.idl"), "use Even (isEven)\n\n@pub isOdd : Int -> Bool\nisOdd n = if n <= 0 then False else isEven (n - 1)\n");
    write(&root.join("text/Idyll.toml"), "[package]\nname = \"Text\"\nversion = \"0.1.0\"\n");
    write(&root.join("text/src/Lib.idl"), "use Ten (ten)\n\n@pub label : Int -> Int\nlabel s = s * ten + 2\n");
    write(&root.join("text/src/Ten.idl"), "@pub ten : Int\nten = 10\n");
    write(
        &root.join("app/Idyll.toml"),
        &format!("[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = {{ path = \"../util\" }}\nText = {{ path = \"../text\" }}\n\n[build]\n{build}\n"),
    );
    write(
        &root.join("app/src/Main.idl"),
        "use Util (double, parity)\nuse Text (label)\n\n\
         main : () -> () ! Eff\n\
         main () = let u = printInt (double 21) in let v = printInt (label 5) in printInt (if parity 7 then 1 else 0)\n",
    );
    root.join("app")
}

/// What building `app` with this `[build]` comes to: each package's uniques,
/// and the program's Cut.
fn built(who: &str, build: &str) -> (Vec<(String, std::ops::Range<usize>)>, String) {
    let app = packages(who, build);
    on_big_stack(|| {
        let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
        assert_eq!(out.errors(), 0, "{:?}", said(&out));
        let uniques = out.packages().iter().map(|p| (p.name.clone(), p.uniques.clone())).collect();
        let cut = idyllic::pipeline::lower_compiled(&out.packages(), &common::OPTS, false).cut.expect("it lowers");
        (uniques, cut)
    })
}

#[test]
fn the_settings_come_from_the_manifest_at_the_root() {
    let app = packages("settings", "jobs = 3\nparallel-parts = true\ntimings = true");
    let manifest = idyll::package::Manifest::load(&app).unwrap().unwrap();
    assert_eq!(manifest.build, idyll::jobs::BuildSection { jobs: Some(3), parallel_parts: Some(true), timings: Some(true) });
}

#[test]
fn packages_compiled_at_once_are_those_compiled_one_at_a_time() {
    let (one_uniques, one_cut) = built("one", "jobs = 1");
    let (many_uniques, many_cut) = built("many", "jobs = 4");
    assert_eq!(one_uniques, many_uniques, "each package is named the same whichever finishes first");
    assert_eq!(one_cut, many_cut);
    // each package has a slot of its own, by its place in the build
    let starts: Vec<usize> = one_uniques.iter().map(|(_, u)| u.start).collect();
    assert!(starts.windows(2).all(|w| w[0] / idyllic::pipeline::PACKAGE_SLOT != w[1] / idyllic::pipeline::PACKAGE_SLOT), "{one_uniques:?}");
}

#[test]
fn parts_checked_at_once_make_the_same_program() {
    let (_, in_order) = built("parts-in-order", "jobs = 1");
    let (alone, alone_cut) = built("parts-alone", "jobs = 1\nparallel-parts = true");
    let (side_by_side, side_by_side_cut) = built("parts-side-by-side", "jobs = 4\nparallel-parts = true");
    assert_eq!(alone, side_by_side);
    assert_eq!(alone_cut, side_by_side_cut);
    // named apart, but the same program
    assert_eq!(in_order, alone_cut);
}

#[test]
fn the_command_line_says_how_many_at_once_and_how_long_each_took() {
    let app = packages("flags", "jobs = 4");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(&app)
        .args(["build", "-j", "1", "--parallel-parts", "--timings"])
        .env_remove("IDYLL_JOBS")
        .env_remove("IDYLL_PARALLEL_PARTS")
        .output()
        .expect("the idyll binary runs");
    let said = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
    assert!(out.status.success(), "{said}");
    // one at a time, as the command line says over the manifest's four
    assert!(said.contains("Timings 3 packages compiled in") && said.contains("one at a time"), "{said}");
    for name in ["App v0.1.0", "Util v0.1.0", "Text v0.1.0"] {
        assert!(said.lines().any(|l| l.trim_end().ends_with(name) && l.trim_start().starts_with(char::is_numeric)), "{name}: {said}");
    }
}

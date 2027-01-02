//! The practice set, `:practice`, beyond what `tests/learn.rs` replays for
//! every course: each problem's worked solution (its walkthrough notebook)
//! checks, and its own code passes the problem's tests; its links go to
//! notebooks the set ships; every concept a problem names is a lesson of the
//! set; and every notebook in `practice/` is one the binary ships.

mod common;

use common::OPTS;
use idyll::notebook::learn::{self, Which};
use idyll::notebook::link;
use idyll::notebook::worker::{self, Reply, Request};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn practice_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/notebook/practice")
}

#[test]
fn every_notebook_in_the_folder_ships_and_every_one_named_is_there() {
    let p = learn::practice();
    let mut on_disk = Vec::new();
    for dir in ["", "Solutions"] {
        for entry in std::fs::read_dir(practice_dir().join(dir)).expect("the folder") {
            let name = entry.expect("an entry").file_name().to_string_lossy().into_owned();
            if name.ends_with(".lidl") {
                on_disk.push(if dir.is_empty() { name } else { format!("{dir}/{name}") });
            }
        }
    }
    on_disk.sort();
    let mut shipped: Vec<String> = p.files().iter().map(|(f, _)| f.to_string()).collect();
    shipped.sort();
    assert_eq!(on_disk, shipped, "practice/files.rs lists every notebook in the folder");
    for l in &p.lessons {
        assert!(p.text_of(&l.file).is_some(), "{}: {} ships", l.id, l.file);
        if !l.walkthrough.is_empty() {
            assert!(p.text_of(&l.walkthrough).is_some(), "{}: {} ships", l.id, l.walkthrough);
        }
    }
}

#[test]
fn the_problems_get_harder_and_each_has_a_walkthrough_and_its_concepts() {
    let p = learn::practice();
    let concepts = p.parts.len() - 1;
    let mut last = 0;
    for l in &p.lessons {
        assert!(l.part >= last, "{}: the parts come in order", l.id);
        last = l.part;
        if l.part == concepts {
            assert!(l.walkthrough.is_empty() && l.concepts.is_empty(), "{}: a concept lesson", l.id);
            continue;
        }
        assert!(!l.walkthrough.is_empty(), "{}: a problem has a worked solution", l.id);
        assert!(!l.concepts.is_empty(), "{}: a problem names the ideas it uses", l.id);
        assert!(l.hints.len() >= 2, "{}: hints that tell more each time", l.id);
        assert!(l.tests.len() >= 5, "{}: tests enough to be sure", l.id);
        for c in &l.concepts {
            let (_, lesson) = p.lesson(c).unwrap_or_else(|| panic!("{}: no lesson on {c}", l.id));
            assert_eq!(lesson.part, concepts, "{}: {c} is a concept lesson", l.id);
        }
    }
}

#[test]
fn every_link_in_the_set_goes_to_a_notebook_it_ships() {
    let p = learn::practice();
    let folder = Path::new("/notebooks/Practice");
    let mut broken = Vec::new();
    for (file, text) in p.files() {
        let from = folder.join(file);
        for line in text.lines() {
            for l in link::links(line) {
                let to = link::resolve(&from, &l.target).expect("a notebook, not a web address");
                if learn::shipped(&to).is_none() {
                    broken.push(format!("{file}: {}", l.target));
                }
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    // and each walkthrough links back to its problem and to its concepts
    for l in p.lessons.iter().filter(|l| !l.walkthrough.is_empty()) {
        let text = p.text_of(&l.walkthrough).expect("shipped");
        assert!(text.contains(&format!("](../{})", l.file)), "{}: links back to the problem", l.id);
        for c in &l.concepts {
            let (_, lesson) = p.lesson(c).expect("a lesson");
            assert!(text.contains(&format!("](../{})", lesson.file)), "{}: links to {c}", l.id);
        }
    }
}

/// What the checks say after the code of the notebook `text`.
fn check(to: &crossbeam_channel::Sender<Request>, from: &crossbeam_channel::Receiver<Reply>, text: &str, steps: Vec<worker::CheckStep>) -> (bool, Vec<String>, usize) {
    let nb = idyll::notebook::doc::Notebook::new(Path::new("Walkthrough.lidl"), text.to_string());
    to.send(Request::Load { generation: 1, file: "Walkthrough.lidl".into(), code: nb.read.code.clone(), cells: Vec::new(), package: None }).expect("sent");
    let errors = loop {
        if let Reply::Loaded { errors, .. } = from.recv_timeout(Duration::from_secs(120)).expect("loaded") {
            break errors;
        }
    };
    to.send(Request::Check { generation: 1, steps }).expect("sent");
    loop {
        if let Reply::Checked { passed, said, .. } = from.recv_timeout(Duration::from_secs(300)).expect("checked") {
            return (passed, said, errors);
        }
    }
}

#[test]
fn every_worked_solution_checks_and_passes_its_problems_tests() {
    let (to, from) = worker::start(OPTS);
    let p = Which::Practice.course();
    let mut wrongly = Vec::new();
    for l in p.lessons.iter().filter(|l| !l.walkthrough.is_empty()) {
        let text = p.text_of(&l.walkthrough).expect("shipped");
        let (passed, said, errors) = check(&to, &from, text, learn::checks(l));
        if errors > 0 || !passed {
            wrongly.push(format!("{}: {errors} errors; {}", l.id, said.join(" / ")));
        }
    }
    assert!(wrongly.is_empty(), "{}", wrongly.join("\n"));
}

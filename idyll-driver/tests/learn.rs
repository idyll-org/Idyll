//! The course, `:learn`, replayed: every lesson's model solution passes its
//! check, a plausible wrong one does not, and neither does the exercise as
//! the lesson's notebook starts it.

mod common;

use common::OPTS;
use idyll::notebook::doc::Notebook;
use idyll::notebook::learn::{self, Answer, Kind};
use idyll::notebook::worker::{self, CheckStep, Reply, Request};
use std::path::Path;
use std::time::Duration;

/// Whether `steps` pass after the code of `nb`.
fn passes(to: &crossbeam_channel::Sender<Request>, from: &crossbeam_channel::Receiver<Reply>, nb: &Notebook, steps: Vec<CheckStep>) -> (bool, Vec<String>) {
    to.send(Request::Load { generation: 1, file: "Lesson.lidl".into(), code: nb.read.code.clone(), cells: Vec::new(), package: None }).expect("sent");
    loop {
        if let Reply::Loaded { .. } = from.recv_timeout(Duration::from_secs(120)).expect("loaded") {
            break;
        }
    }
    to.send(Request::Check { generation: 1, steps }).expect("sent");
    loop {
        if let Reply::Checked { passed, said, .. } = from.recv_timeout(Duration::from_secs(120)).expect("checked") {
            return (passed, said);
        }
    }
}

fn with_exercise(text: &str, body: &str) -> Notebook {
    let mut nb = Notebook::new(Path::new("Lesson.lidl"), text.to_string());
    let cell = nb.cells().iter().position(|c| c.id.as_deref() == Some("exercise")).expect("an exercise cell");
    nb.set_body(cell, body);
    nb
}

#[test]
fn every_lesson_passes_with_its_solution_and_not_without_it() {
    let (to, from) = worker::start(OPTS);
    let mut wrongly = Vec::new();
    for lesson in &learn::course().lessons {
        let text = learn::text_of(&lesson.file).expect("a notebook");
        match lesson.kind {
            Kind::Define | Kind::Fix => {
                let as_given = Notebook::new(Path::new("Lesson.lidl"), text.to_string());
                let (ok, _) = passes(&to, &from, &as_given, learn::checks(lesson));
                if ok {
                    wrongly.push(format!("{}: passes as it starts", lesson.id));
                }
                let (ok, said) = passes(&to, &from, &with_exercise(text, &lesson.solution), learn::checks(lesson));
                if !ok {
                    wrongly.push(format!("{}: its solution fails: {}", lesson.id, said.join(" / ")));
                }
                let (ok, _) = passes(&to, &from, &with_exercise(text, &lesson.wrong), learn::checks(lesson));
                if ok {
                    wrongly.push(format!("{}: the wrong answer passes", lesson.id));
                }
            }
            Kind::Predict => match lesson.answer.as_ref().expect("an answer") {
                Answer::Typed(want) => {
                    let nb = Notebook::new(Path::new("Lesson.lidl"), text.to_string());
                    let (ok, said) = passes(&to, &from, &nb, learn::typed_checks(&lesson.solution, want));
                    if !ok {
                        wrongly.push(format!("{}: its answer fails: {}", lesson.id, said.join(" / ")));
                    }
                    let (ok, _) = passes(&to, &from, &nb, learn::typed_checks(&lesson.wrong, want));
                    if ok {
                        wrongly.push(format!("{}: the wrong answer passes", lesson.id));
                    }
                }
                Answer::Said(yes, no) => {
                    if !learn::says(&lesson.solution, yes, no) {
                        wrongly.push(format!("{}: its answer is not taken", lesson.id));
                    }
                    if learn::says(&lesson.wrong, yes, no) {
                        wrongly.push(format!("{}: the wrong answer is taken", lesson.id));
                    }
                }
            },
        }
    }
    assert!(wrongly.is_empty(), "{}", wrongly.join("\n"));
}

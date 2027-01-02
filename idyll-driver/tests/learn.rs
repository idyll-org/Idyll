//! The courses, `:learn` and `:practice`, replayed: every lesson's model solution passes its
//! check, a plausible wrong one does not, and neither does the exercise as
//! the lesson's notebook starts it. And the lesson's answer box, checked as
//! it is typed (or as the exercise is edited), tells what is not finished
//! yet from what is wrong.

mod common;

use common::OPTS;
use idyll::notebook::doc::Notebook;
use idyll::notebook::learn::{self, Answer, Kind, Lesson, Which};
use idyll::notebook::worker::{self, CheckStep, Reply, Request, Verdict};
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

/// Every lesson of every course.
fn every_lesson() -> impl Iterator<Item = &'static Lesson> {
    Which::ALL.into_iter().flat_map(|w| w.course().lessons.iter())
}

/// A lesson's notebook, as its course ships it.
fn notebook_of(lesson: &Lesson) -> &'static str {
    lesson.which.course().text_of(&lesson.file).expect("a notebook")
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
    for lesson in every_lesson() {
        let text = notebook_of(lesson);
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

/// What the lesson's answer box says of `input`, after the code of `nb`.
fn live(to: &crossbeam_channel::Sender<Request>, from: &crossbeam_channel::Receiver<Reply>, nb: &Notebook, input: &str, steps: Vec<CheckStep>) -> Verdict {
    to.send(Request::Load { generation: 1, file: "Lesson.lidl".into(), code: nb.read.code.clone(), cells: Vec::new(), package: None }).expect("sent");
    loop {
        if let Reply::Loaded { .. } = from.recv_timeout(Duration::from_secs(120)).expect("loaded") {
            break;
        }
    }
    to.send(Request::Live { generation: 1, input: input.to_string(), steps }).expect("sent");
    loop {
        if let Reply::Live { input: said_for, verdict, .. } = from.recv_timeout(Duration::from_secs(120)).expect("checked") {
            assert_eq!(said_for, input, "the answer says what it was for");
            return verdict;
        }
    }
}

#[test]
fn the_answer_box_stays_neutral_on_the_way_to_a_typed_answer() {
    let (to, from) = worker::start(OPTS);
    let mut wrongly = Vec::new();
    for lesson in every_lesson() {
        let Some(Answer::Typed(want)) = lesson.answer.as_ref() else { continue };
        let nb = Notebook::new(Path::new("Lesson.lidl"), notebook_of(lesson).to_string());
        match live(&to, &from, &nb, &lesson.solution, learn::live_typed_checks(&lesson.solution, want)) {
            Verdict::Right(_) => {}
            v => wrongly.push(format!("{}: its answer is {v:?}", lesson.id)),
        }
        match live(&to, &from, &nb, &lesson.wrong, learn::live_typed_checks(&lesson.wrong, want)) {
            Verdict::Wrong(_) => {}
            v => wrongly.push(format!("{}: the wrong answer is {v:?}", lesson.id)),
        }
        // each prefix of the answer, cut inside a word or a bracket, or
        // short of an argument, is no answer yet: not wrong
        let typed = lesson.solution.as_str();
        for cut in (1..typed.len()).filter(|&n| typed.is_char_boundary(n) && !typed[..n].ends_with(' ')) {
            let part = &typed[..cut];
            if let Verdict::Wrong(why) = live(&to, &from, &nb, part, learn::live_typed_checks(part, want)) {
                // a whole answer of its own on the way (`Type` on the way
                // to `Type 1`) is rightly wrong
                if part != lesson.wrong {
                    wrongly.push(format!("{}: `{part}` on the way is wrong: {why}", lesson.id));
                }
            }
        }
        // and a goal is no answer
        match live(&to, &from, &nb, "?t", learn::live_typed_checks("?t", want)) {
            Verdict::Unfinished(_) => {}
            v => wrongly.push(format!("{}: a goal is {v:?}", lesson.id)),
        }
    }
    assert!(wrongly.is_empty(), "{}", wrongly.join("\n"));
}

#[test]
fn a_finished_answer_that_is_no_type_is_wrong_rather_than_unfinished() {
    let (to, from) = worker::start(OPTS);
    let lesson = learn::course().lessons.iter().find(|l| l.id == "vectors").expect("the vectors lesson").clone();
    let Some(Answer::Typed(want)) = lesson.answer.as_ref() else { panic!("the vectors lesson wants a type") };
    let nb = Notebook::new(Path::new("Lesson.lidl"), notebook_of(&lesson).to_string());
    let mut wrongly = Vec::new();
    // the arguments swapped, a number for a `Nat`, an argument too many, a
    // name that is not in scope and starts none that is, and a bracket too
    // many: each finished, and wrong
    for answer in ["Vec Bool (S (S Z))", "Vec 2 Bool", "Vec (S (S Z)) Bool Bool", "Boolean", "Vec (S (S Z)) Bool)"] {
        match live(&to, &from, &nb, answer, learn::live_typed_checks(answer, want)) {
            Verdict::Wrong(_) => {}
            v => wrongly.push(format!("`{answer}` is {v:?}")),
        }
    }
    // and what is only on the way is not: a name begun, an argument still
    // to come, a bracket still open, an arrow still to finish
    for answer in ["Ve", "Vec (S (S Z)) Bo", "Vec (S (S Z))", "Vec (S (S", "Vec (S (S Z)) Bool ->", "Vec (S (S Z)) Bool -"] {
        match live(&to, &from, &nb, answer, learn::live_typed_checks(answer, want)) {
            Verdict::Unfinished(_) => {}
            v => wrongly.push(format!("`{answer}` on the way is {v:?}")),
        }
    }
    assert!(wrongly.is_empty(), "{}", wrongly.join("\n"));
}

#[test]
fn the_exercise_box_is_neutral_as_a_lesson_starts_and_green_with_its_solution() {
    let (to, from) = worker::start(OPTS);
    let mut wrongly = Vec::new();
    for lesson in every_lesson().filter(|l| l.kind != Kind::Predict) {
        let text = notebook_of(lesson);
        // as the notebook starts, with a goal to fill or a definition the
        // checker refuses: not finished, rather than wrong
        let as_given = Notebook::new(Path::new("Lesson.lidl"), text.to_string());
        match live(&to, &from, &as_given, "", learn::checks(lesson)) {
            Verdict::Unfinished(_) => {}
            v => wrongly.push(format!("{}: as it starts it is {v:?}", lesson.id)),
        }
        match live(&to, &from, &with_exercise(text, &lesson.solution), "", learn::checks(lesson)) {
            Verdict::Right(_) => {}
            v => wrongly.push(format!("{}: its solution is {v:?}", lesson.id)),
        }
        if let Verdict::Right(_) = live(&to, &from, &with_exercise(text, &lesson.wrong), "", learn::checks(lesson)) {
            wrongly.push(format!("{}: the wrong answer is right", lesson.id));
        }
    }
    assert!(wrongly.is_empty(), "{}", wrongly.join("\n"));
}

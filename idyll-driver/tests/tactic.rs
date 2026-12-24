//! Tactic mode in the notebook (`:tactic ?name`): each step is tried by the
//! checker and written into the file in the goal's place, a proof by
//! induction is built a step at a time, and `undo` and `:abandon` put the
//! text back.

mod common;

use common::OPTS;
use idyll::notebook::doc::Notebook;
use idyll::notebook::view::View;
use idyll::notebook::worker::{self, Reply, Request};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

const BOOK: &str = "# Times one\n\nA proof, a step at a time.\n\n```idyll\ndata Nat = Z | S Nat\n\nuse Nat.*\n\nplus : Nat -> Nat -> Nat\nplus Z m = m\nplus (S n) m = S (plus n m)\n\ntimes : Nat -> Nat -> Nat\ntimes Z m = Z\ntimes (S n) m = plus m (times n m)\n\ndata Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n\nuse Eq.*\n\ncong : {a b : Type} -> {x y : a} -> (f : [0] a -> b) -> Eq x y -> Eq (f x) (f y)\ncong f Refl = Refl\n\ntimesOne : (n : Nat) -> Eq (times n (S Z)) n\ntimesOne n = ?p\n```\n";

struct Run {
    view: View,
    to: crossbeam_channel::Sender<Request>,
    from: crossbeam_channel::Receiver<Reply>,
    waiting: usize,
}

impl Run {
    fn send(&mut self, requests: Vec<Request>) {
        for r in requests {
            self.waiting += 1;
            self.to.send(r).expect("sent");
        }
    }

    /// Until the worker has answered everything, and nothing is left to
    /// save.
    fn settle(&mut self) {
        loop {
            if let Some(load) = self.view.tick(Instant::now()) {
                self.send(vec![load]);
            }
            if self.waiting == 0 && !self.view.unsaved() {
                return;
            }
            if let Ok(reply) = self.from.recv_timeout(Duration::from_millis(50)) {
                self.waiting -= 1;
                self.view.reply(reply);
            }
        }
    }

    fn type_line(&mut self, text: &str) {
        for c in text.chars() {
            let step = self.view.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            self.send(step.requests);
        }
        let step = self.view.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        self.send(step.requests);
        self.settle();
    }

    fn code(&self) -> String {
        let nb = &self.view.notebook;
        nb.cell_text(0).to_string()
    }
}

fn start() -> Run {
    start_with(BOOK)
}

fn start_with(book: &str) -> Run {
    let dir = std::env::temp_dir().join(format!("idyll-tactic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join(format!("Proof{}.lidl", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a time").as_nanos()));
    std::fs::write(&path, book).expect("written");
    let nb = Notebook::open(&path).expect("opened");
    let (to, from) = worker::start(OPTS);
    let mut run = Run { view: View::new(nb, None).plain(), to, from, waiting: 0 };
    let load = run.view.load();
    run.send(vec![load]);
    run.settle();
    // to the prompt
    let step = run.view.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    run.send(step.requests);
    run
}

#[test]
fn a_proof_by_induction_is_built_a_step_at_a_time_in_the_file() {
    let mut run = start();
    run.type_line(":tactic ?p");
    run.type_line("induction n");
    assert!(run.code().contains("timesOne n = (case n of\n  Z -> ?p1\n  S n1 -> ?p2)"), "{}", run.code());
    // a step the checker does not take is not taken
    run.type_line("exact S Z");
    assert!(run.code().contains("Z -> ?p1"), "{}", run.code());
    run.type_line("exact Refl");
    assert!(run.code().contains("Z -> (Refl)"), "{}", run.code());
    // the goal after is the one the step before made: ?p2
    run.type_line("search");
    assert!(run.code().contains("S n1 -> ?p2"), "search cannot do it, as it does not call timesOne: {}", run.code());
    run.type_line("apply cong S");
    assert!(run.code().contains("S n1 -> (cong S ?p21)"), "{}", run.code());
    run.type_line("exact timesOne n1");
    assert!(run.code().contains("S n1 -> (cong S (timesOne n1))"), "{}", run.code());
    run.type_line(":qed");
    let on_disk = std::fs::read_to_string(&run.view.notebook.path).expect("read");
    assert!(on_disk.contains("(cong S (timesOne n1))"), "{on_disk}");
    assert!(!on_disk.contains('?'), "{on_disk}");
}

#[test]
fn undo_takes_a_step_back_and_abandon_puts_the_code_back() {
    let mut run = start();
    run.type_line(":tactic");
    run.type_line("cases n");
    run.type_line("exact Refl");
    assert!(run.code().contains("Z -> (Refl)"), "{}", run.code());
    run.type_line("undo");
    assert!(run.code().contains("Z -> ?p1"), "{}", run.code());
    run.type_line("undo");
    assert!(run.code().contains("timesOne n = ?p\n"), "{}", run.code());
    run.type_line("intro");
    assert!(run.code().contains("timesOne n = ?p\n"), "?p is no function: {}", run.code());
    run.type_line("cases n");
    run.type_line(":abandon");
    assert!(run.code().contains("timesOne n = ?p\n"), "{}", run.code());
}

#[test]
fn the_course_s_lesson_on_tactics_is_done_as_its_hints_say() {
    let lesson = idyll::notebook::learn::course().lessons.iter().find(|l| l.id == "tactics").expect("the lesson");
    let text = idyll::notebook::learn::text_of(&lesson.file).expect("its notebook");
    let mut run = start_with(text);
    for step in [":tactic ?p", "induction n", "exact Refl", "apply cong S", "apply cong S", "exact doublePlus n1", ":qed"] {
        run.type_line(step);
    }
    let code = run.view.notebook.cell_text(1).to_string();
    assert!(code.contains("S n1 -> (cong S (cong S (doublePlus n1)))"), "{code}");
    assert!(!code.contains('?'), "{code}");
}

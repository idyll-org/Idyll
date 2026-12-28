//! What the checker says of a program does not depend on how the program is
//! written. A rule that is checked in one shape and not in another was how
//! most holes in the checker were found, each by hand: a call thrown away, a
//! recursion inside another, a constructor that is one of two by its name.
//! Here the shapes are made: a program is changed in a way that changes
//! nothing of what it means ([`edit`]), one that is refused has to be
//! refused still, for the same kind of thing, and one that is not has to
//! have the types it had, and come to what it came to.
//!
//! `refused.txt` has the programs that are to be refused, each once accepted
//! or close to one that was; put the program of a new hole there.

mod edit;
mod known;
mod verdict;
mod written;

use edit::{edits, Done, Edit, How, ACCEPTED, REFUSED};
use idyll_props::check::{self, holds};
use idyll_props::generate::{On, Programs};
use idyll_props::seeds::{self, Seed};
use proptest::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use verdict::{alike, family, Housed, Verdict, OTHER};
use written::Written;

/// The programs of a file here, each with its first line for a name.
fn programs(text: &str) -> Vec<Seed> {
    let program = |p: &str| {
        let (name, text) = p.split_once('\n').expect("a program");
        Seed { name: name.trim_start_matches("-- ").to_string(), text: text.to_string() }
    };
    text.replace("\r\n", "\n").split("\n%%%\n").map(program).collect()
}

/// A program that is to be refused: `theme, name: Kind, Kind`.
struct Refused {
    theme: String,
    seed: Seed,
    kinds: BTreeSet<String>,
}

fn refused() -> Vec<Refused> {
    let read = |seed: Seed| {
        let (name, kinds) = seed.name.rsplit_once(": ").expect("the kinds of error in it");
        let theme = name.split(',').next().unwrap_or("").to_string();
        Refused { theme, kinds: kinds.split(", ").map(String::from).collect(), seed }
    };
    programs(include_str!("refused.txt")).into_iter().map(read).collect()
}

/// A program changed: some of `edits`, those there was a place for.
struct Changed {
    program: Housed,
    made: Vec<How>,
    /// what is called something else, and what it was called
    called: Vec<(String, String)>,
    /// what it declares itself, which it has to go on declaring
    own: BTreeSet<String>,
}

impl Changed {
    /// `text` as it is called where it was not changed: and not in another
    /// module.
    fn as_it_was(&self, text: &str) -> String {
        let text = text.replace(&format!("{OTHER}."), "");
        self.called.iter().rev().fold(text, |text, (new, old)| text.replace(new.as_str(), old))
    }
}

/// `text` with `edits` made to it: first what is put in, then where what is
/// declared goes, which is made once.
///
/// One there is no place for is left out, and one of the few after it among
/// `hows` made, so that most programs are changed.
fn changed(text: &str, edits: &[Edit], hows: &[How]) -> Result<Changed, String> {
    let mut at = Written::new(text).ok_or("the program does not read in braces")?;
    let own = at.items().into_iter().filter_map(|i| i.defines).collect();
    let mut out = Changed { program: Housed::One(at.text.clone()), made: Vec::new(), called: Vec::new(), own };
    // (once a type is said as it was found, `(a : [1] T)`, what `a` is given to
    // may not take it more often: as `|>` may, for all it knows of what it is
    // given to, and a function that a recursive one calls itself through)
    let more = |e: &Edit, at: &Written, made: &[How]| {
        matches!(e.how, How::PipedTo | How::PipedFrom | How::Through) && made.contains(&How::Signed) && at.text.contains(": [1] ")
    };
    let last = |e: &&Edit| matches!(e.how, How::InModule | How::InFile | How::InPackage | How::SetOut);
    for e in edits.iter().filter(|e| !last(e)) {
        let from = hows.iter().position(|h| *h == e.how).unwrap_or(0);
        let next = hows.iter().cycle().skip(from).take(5).map(|&how| Edit { how, ..*e });
        let Some((e, done)) = next.filter(|e| !last(&e) && !more(e, &at, &out.made)).find_map(|e| Some((e, e.apply(&at)?))) else { continue };
        let text = match done {
            Done::Text(text) => text,
            Done::Renamed { text, called } => {
                out.called.extend(called);
                text
            }
            Done::Housed(_) => continue,
        };
        out.made.push(e.how);
        at = Written::again(text.clone()).ok_or_else(|| format!("{:?} makes something that is not a program\n{text}", e.how))?;
    }
    out.program = Housed::One(at.text.clone());
    if let Some(e) = edits.iter().find(last) {
        if let Some(done) = e.apply(&at) {
            out.made.push(e.how);
            out.program = match done {
                Done::Text(text) | Done::Renamed { text, .. } => Housed::One(text),
                Done::Housed(housed) => housed,
            };
        }
    }
    Ok(out)
}

/// How many cases there were something to say of, and what was done in them:
/// to a program changed in no way, or that is refused as it is, nothing is
/// held.
#[derive(Default)]
struct Counted {
    asked: Cell<usize>,
    compared: Cell<usize>,
    /// those that come to something, and the types looked at in them all
    answers: Cell<usize>,
    types: Cell<usize>,
    made: RefCell<BTreeMap<How, usize>>,
}

impl Counted {
    fn one(&self, made: &[How]) {
        self.compared.set(self.compared.get() + 1);
        made.iter().for_each(|h| *self.made.borrow_mut().entry(*h).or_default() += 1);
    }

    /// Most cases have to be compared, and most ways to change a program
    /// made.
    fn enough(&self, test: &str, hows: &[How]) {
        let (asked, compared, made) = (self.asked.get(), self.compared.get(), self.made.borrow());
        eprintln!("{test}: compared {compared} of {asked}, {} answers and {} types: {made:?}", self.answers.get(), self.types.get());
        assert!(compared * 10 >= asked * 7, "{test}: only {compared} of {asked} programs were compared");
        let of = hows.len() * if check::times() >= 10 { 8 } else { 6 } / 10;
        assert!(made.len() >= of, "{test}: only these changes were made: {made:?}");
    }

    /// And most of those that are accepted come to something, and have types.
    fn enough_said(&self, test: &str) {
        let (compared, answers, types) = (self.compared.get(), self.answers.get(), self.types.get());
        assert!(answers * 10 >= compared * 7 && types >= compared * 2, "{test}: of {compared} programs, only {answers} answers and {types} types were compared");
    }
}

fn families(kinds: &BTreeSet<String>) -> BTreeSet<&str> {
    kinds.iter().map(|k| family(k)).collect()
}

/// How a program that is refused for `kinds` is refused otherwise as it is
/// changed, if it is: and if not, whether that could be told.
fn still_refused(kinds: &BTreeSet<String>, changed: &Changed) -> Result<bool, String> {
    let now = verdict::of(&changed.program, false);
    let (was, is) = (families(kinds), families(&now.kinds));
    let why = |what: &str| Err(format!("{what}\nit is changed to ({:?}):\n{}\nand of that is said:\n{}", changed.made, changed.program.shown(), now.said));
    if is.is_empty() {
        return why("a program that is to be refused is accepted");
    }
    // a package with an error in it stops those that use it
    let fewer = changed.made.iter().any(|h| matches!(h, How::InFile | How::InPackage));
    if is == was || (fewer && is.is_subset(&was)) {
        return Ok(true);
    }
    // a name that is two things may not say which it is, wherever it is
    // used, and what it is used in is then not looked at
    if changed.made.contains(&How::Overloaded) && is.contains("AmbiguousName") {
        return Ok(false);
    }
    why(&format!("a program refused for {was:?} is refused for {is:?}"))
}

fn show(name: &str, text: &str, edits: &[Edit]) -> String {
    format!("on this, {name}, changed so: {edits:?}\n--------\n{}\n--------", text.trim_end())
}

/// Hold the programs of a theme to being refused, changed in `cases` ways.
fn stay_refused(test: &str, theme: &str, cases: u32) {
    let programs: Vec<Refused> = refused().into_iter().filter(|r| r.theme == theme).collect();
    assert!(programs.len() >= 10, "only {} programs for {theme}", programs.len());
    let counted = Counted::default();
    let values = (any::<u64>(), edits(REFUSED.to_vec(), 3));
    let program = |n: u64| seeds::pick_of(&programs, |r| &r.seed.name, n);
    let show = |(n, edits): &(u64, Vec<Edit>)| show(&program(*n).seed.name, &program(*n).seed.text, edits);
    holds(test, cases, values, show, |(n, edits)| {
        counted.asked.set(counted.asked.get() + 1);
        let program = program(*n);
        let changed = changed(&program.seed.text, edits, REFUSED)?;
        if changed.made.is_empty() {
            return Ok(());
        }
        if still_refused(&program.kinds, &changed)? {
            counted.one(&changed.made);
        }
        Ok(())
    });
    counted.enough(test, REFUSED);
}

#[test]
fn what_may_not_terminate_stays_refused() {
    stay_refused("what_may_not_terminate_stays_refused", "termination", 90);
}

#[test]
fn what_is_not_positive_stays_refused() {
    stay_refused("what_is_not_positive_stays_refused", "positivity", 60);
}

#[test]
fn effects_not_allowed_stay_refused() {
    stay_refused("effects_not_allowed_stay_refused", "effects", 90);
}

#[test]
fn linear_values_used_twice_stay_refused() {
    stay_refused("linear_values_used_twice_stay_refused", "linear", 60);
}

#[test]
fn uses_a_grade_does_not_allow_stay_refused() {
    stay_refused("uses_a_grade_does_not_allow_stay_refused", "grades", 60);
}

#[test]
fn what_has_no_type_stays_refused() {
    stay_refused("what_has_no_type_stays_refused", "types", 70);
}

/// Each program is refused as it is, and for what `refused.txt` says.
#[test]
fn every_program_to_be_refused_is() {
    let all = refused();
    assert!(all.len() > 90, "only {} programs", all.len());
    check::each("every_program_to_be_refused_is", &all, |r| &r.seed.name, |r| {
        let is = verdict::of(&Housed::One(r.seed.text.clone()), false);
        if is.kinds == r.kinds { Ok(()) } else { Err(format!("is refused for {:?}\n{}\n{}", is.kinds, r.seed.text, is.said)) }
    });
}

/// How a program is another as it is changed, if it is.
fn still_accepted(was: &Verdict, changed: &Changed, counted: &Counted) -> Result<(), String> {
    let now = verdict::of(&changed.program, true);
    let why = |what: &str| Err(format!("{what}\nit is changed to ({:?}):\n{}\n{}", changed.made, changed.program.shown(), now.said));
    if !now.kinds.is_empty() {
        return why("a program that is accepted is refused");
    }
    let answer = now.answer.as_deref().map(|a| changed.as_it_was(a));
    if answer != was.answer {
        return why(&format!("it comes to another answer\nit was: {:?}\nit is: {answer:?}", was.answer));
    }
    counted.answers.set(counted.answers.get() + usize::from(answer.is_some()));
    // (a type in which one name is two things is not compared: two types
    // are, by which names in them are the same)
    if changed.made.contains(&How::Hiding) {
        return Ok(());
    }
    let types: HashMap<String, String> = now.types.iter().map(|(name, ty)| (changed.as_it_was(name), changed.as_it_was(ty))).collect();
    for (name, was) in &was.types {
        match types.get(name) {
            Some(ty) if !alike(was, ty) => return why(&format!("{name} has another type\nit was: {was}\nit is: {ty}")),
            Some(_) => counted.types.set(counted.types.get() + 1),
            // (what is declared in another package is not among them, and what
            // is local to a program that is one expression is only there
            // until it declares something)
            None if changed.made.contains(&How::InPackage) || !changed.own.contains(name) => {}
            None => return why(&format!("{name} has no type\nit was: {was}\nthere are: {types:?}")),
        }
    }
    Ok(())
}

/// Hold those of `programs` that are accepted to being what they are,
/// changed in `cases` ways.
fn stay_the_same(test: &str, programs: &[Seed], cases: u32) {
    let counted = Counted::default();
    let known: RefCell<HashMap<&str, Option<Verdict>>> = RefCell::new(HashMap::new());
    let values = (any::<u64>(), edits(ACCEPTED.to_vec(), 3));
    let program = |n: u64| seeds::pick_of(programs, |s| &s.name, n);
    let show = |(n, edits): &(u64, Vec<Edit>)| show(&program(*n).name, &program(*n).text, edits);
    holds(test, cases, values, show, |(n, edits)| {
        let mut known = known.borrow_mut();
        let program = program(*n);
        let was = known.entry(&program.name).or_insert_with(|| {
            let read = Written::new(&program.text)?;
            Some(verdict::of(&Housed::One(read.text), true)).filter(|v| v.kinds.is_empty())
        });
        let Some(was) = was else { return Ok(()) };
        counted.asked.set(counted.asked.get() + 1);
        let changed = changed(&program.text, edits, ACCEPTED)?;
        if changed.made.is_empty() {
            return Ok(());
        }
        still_accepted(was, &changed, &counted)?;
        counted.one(&changed.made);
        Ok(())
    });
    assert!(counted.asked.get() * 2 >= (cases * check::times() as u32) as usize, "{test}: only {} programs are accepted as they are", counted.asked.get());
    counted.enough(test, ACCEPTED);
    counted.enough_said(test);
}

/// Those of a corpus that parse, but for one the compiler may work at for
/// ever, `known_bug_a_type_by_a_long_loop_is_not_worked_out`, and two that are
/// the case of `known_bug_a_recursion_in_a_case_is_worked_out`.
fn corpus(name: &str) -> Vec<Seed> {
    seeds::corpus(name).into_iter().filter(|s| idyll_props::read::syntax(&s.text).is_some() && !["-- worked-out-slow", "-- and what is proved of one is of that one", "-- and they compute in types, each by what it is under"].iter().any(|t| s.text.starts_with(t))).collect()
}

#[test]
fn ordinary_programs_stay_the_same() {
    stay_the_same("ordinary_programs_stay_the_same", &programs(include_str!("accepted.txt")), 70);
}

#[test]
fn families_stay_the_same() {
    stay_the_same("families_stay_the_same", &corpus("families"), 50);
}

#[test]
fn idioms_stay_the_same() {
    stay_the_same("idioms_stay_the_same", &corpus("idioms"), 50);
}

#[test]
fn programs_written_by_hand_stay_the_same() {
    let mut programs = corpus("handwritten");
    programs.extend(corpus("tutorial"));
    stay_the_same("programs_written_by_hand_stay_the_same", &programs, 50);
}

/// And of programs made up, which have more in them, and stranger.
#[test]
fn made_up_programs_stay_the_same() {
    let test = "made_up_programs_stay_the_same";
    let counted = Counted::default();
    let values = (Programs { each: 1, on: On::Any }, edits(ACCEPTED.to_vec(), 3));
    let show = |(b, edits): &(idyll_props::generate::Batch, Vec<Edit>)| show("made up", &b.text(), edits);
    holds(test, 40, values, show, |(b, edits)| {
        counted.asked.set(counted.asked.get() + 1);
        let text = b.text();
        let was = verdict::of(&Housed::One(text.clone()), true);
        if !was.kinds.is_empty() {
            return Err(format!("a well-typed program is refused\n{}", was.said));
        }
        let changed = changed(&text, edits, ACCEPTED)?;
        if changed.made.is_empty() {
            return Ok(());
        }
        still_accepted(&was, &changed, &counted)?;
        counted.one(&changed.made);
        Ok(())
    });
    counted.enough(test, ACCEPTED);
    counted.enough_said(test);
}

/// What a function is given is worked out whatever becomes of it, so a
/// definition that gives another a call of itself, on what it was given
/// itself, does not end. That is seen where the other is `g x = 3`, and not
/// where matching comes first: in an equation, a field, an observation.
#[test]
fn a_call_thrown_away_by_a_match_is_a_call() {
    let f = |g: &str, call: &str| format!("{g}\n\nf : Int -> Int\nf n = {call} (f n)\n\nf 1\n");
    let seen = [f("g : Int -> Int\ng = \\x -> 3", "g"), f("g : Bool -> Int -> Int\ng b = case b of { True -> \\x -> 3; False -> \\x -> 4 }", "g True")];
    let not_seen = [
        f("g : Bool -> Int -> Int\ng True x = 3\ng False x = x", "g True"),
        f("g : {a : Type} -> a -> Int\ng {a} x = 3", "g"),
        "use Std.Maybe as M\n\nf : Int -> Int\nf n = M.withDefault (f n) (Just 3)\n\nf 1\n".to_string(),
        f("g : Bool -> Int -> Int\ng True = \\x -> 3\ng False = \\x -> 4", "g True"),
        f("data Box = Box (Int -> Int)\n\ng : Box -> Int -> Int\ng (Box.Box k) = k", "g (Box.Box (\\x -> 3))"),
        f("record R = { d : Int -> Int }\n\nr : R\nr = R { d = \\x -> 3 }", "r.d"),
        f("codata C where\n  Op : C -> Int -> Int\n\nc : C\nc.Op = \\x -> 3", "c.Op"),
    ];
    let accepted = |p: &String| verdict::of(&Housed::One(p.clone()), false).kinds.is_empty();
    assert!(!seen.iter().any(accepted), "one that was refused is accepted");
    let wrong: Vec<&str> = not_seen.iter().filter(|p| accepted(p)).map(String::as_str).collect();
    assert!(wrong.is_empty(), "{} of {} are accepted:\n\n{}", wrong.len(), not_seen.len(), wrong.join("\n\n"));
}

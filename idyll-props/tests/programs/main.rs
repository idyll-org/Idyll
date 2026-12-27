//! What holds of every well-typed program, made up by
//! `idyll_props::generate`: the checker takes it, and each way there is to
//! run it comes to one answer.

mod arithmetic;
mod known;
mod made_of;
mod text;

use idyll_eval::EvalError;
use idyll_props::check::{self, holds};
use idyll_props::generate::{print, Batch, On, Programs};
use idyll_props::read::{first_difference, unplaced};
use idyllic::pipeline::{self, Options, Output};
use idyllic::runtime::{self, Running, Runtime};
use idyllic_cut::run::Outcome;
use idyllic_diagnostics::OutputStyle;
use std::cell::{Cell, RefCell};
use std::time::Duration;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Steps a program is given.
const FUEL: u64 = 20_000_000;

/// Hold `property` to `batches` lots of `each` made-up programs. The one it
/// fails with is made smaller while it fails in the same way, with the same
/// first line. How many were looked into to the end is what `property`
/// counts, and is to be most of them.
fn holds_of_programs(test: &str, batches: u32, programs: Programs, property: impl Fn(&Batch, &Cell<usize>) -> Result<(), String>) {
    let first: RefCell<Option<String>> = RefCell::new(None);
    let (compared, asked) = (Cell::new(0), Cell::new(0));
    let show = |b: &Batch| {
        let text = b.text();
        let text = idyllic_format::format(&text).unwrap_or(text);
        format!("on this, made smaller:\n--------\n{text}--------")
    };
    holds(test, batches, programs, show, |b| {
        if first.borrow().is_none() {
            asked.set(asked.get() + b.0.len());
        }
        let was = compared.get();
        let Err(why) = property(b, &compared) else { return Ok(()) };
        // (which `holds` counts, and what fails after it is as new)
        if idyll_props::known::bug(&why).is_some() {
            if first.borrow().is_none() {
                asked.set(asked.get() - b.0.len());
                compared.set(was);
            }
            return Err(why);
        }
        let kind = why.lines().next().unwrap_or("").to_string();
        let mut first = first.borrow_mut();
        if *first.get_or_insert_with(|| kind.clone()) == kind { Err(why) } else { Ok(()) }
    });
    let (compared, asked) = (compared.get(), asked.get());
    eprintln!("{test}: compared {compared} of {asked}");
    assert!(compared * 10 >= asked * 9, "{test}: only {compared} of {asked} programs were compared");
}

/// The programs checked and lowered to Cut; or what was said of them.
fn compiled(text: &str) -> Result<Output, String> {
    let out = pipeline::compile(text, &OPTIONS);
    if let Some(d) = out.diagnostics.iter().find(|d| d.is_error()) {
        return Err(format!("a well-typed program is refused: {}\n{}", d.message, out.display("a.idl", text, OutputStyle::PLAIN)));
    }
    // (some types worked out from values cannot be lowered yet, which the
    // compiler says; anything else it says is a mistake of its own)
    match &out.not_lowered[..] {
        why if !why.iter().all(|w| w.contains("this is not lowered yet")) => Err(format!("a well-typed program is not lowered\n{}", why.join("\n"))),
        _ => Ok(out),
    }
}

/// What the reference interpreter says the programs come to; `None` if they
/// take too long to say.
fn reference(out: &Output) -> Result<Option<String>, String> {
    let checked = out.checked.as_ref().ok_or("it was not checked")?;
    match idyll_eval::evaluate(checked, FUEL) {
        Some(Ok(o)) => o.answer.map(Some).ok_or_else(|| "the interpreter shows no answer".into()),
        Some(Err(EvalError::OutOfFuel)) => Ok(None),
        Some(Err(e)) => Err(format!("the interpreter does not come to an answer\n{e}")),
        None => Err("there is nothing to run".into()),
    }
}

fn agree(what: &str, got: &str, want: &str) -> Result<(), String> {
    if got == want {
        return Ok(());
    }
    Err(format!("{what} comes to another answer\n{what}: {got}\nthe interpreter: {want}"))
}

/// The Cut a program is lowered to holds each value as what takes it says,
/// reads back as it was written, and comes to the interpreter's answer.
#[test]
fn made_up_programs_run_as_the_reference_says() {
    let unkept = RefCell::new(Vec::new());
    holds_of_programs("made_up_programs_run_as_the_reference_says", 30, Programs { each: 10, on: On::Cut }, |b, compared| {
        let text = b.text();
        let out = compiled(&text)?;
        let Some(cut) = out.cut.as_deref() else { return Ok(()) };
        let program = idyllic_cut::parse::program(cut).map_err(|e| format!("its Cut does not read\n{e}"))?;
        if program.to_string() != cut {
            return Err("its Cut, read back, is written otherwise".into());
        }
        // (each place by itself: where functions go is told only of what a
        // program gets to, and these have cases that never are)
        let mut wrong = idyllic_cut::check::each_place(&program);
        // (one in many has these, and more would be another bug:
        // `known_bug_what_a_call_gives_is_kept_where_it_is_any`)
        let kept = |w: &String| !w.ends_with("is given what may be a word where it is not reached");
        if !wrong.iter().all(kept) {
            unkept.borrow_mut().push(wrong.join("\n"));
            wrong.retain(kept);
        }
        wrong.extend(idyllic_cut::copies::check(&program));
        if !wrong.is_empty() {
            return Err(format!("its Cut holds something wrongly\n{}", wrong.join("\n")));
        }
        let Some(want) = reference(&out)? else { return Ok(()) };
        match idyllic_cut::run::run(&program, FUEL as usize) {
            (_, Outcome::Done(Some(got))) => agree("Cut", &got, &want)?,
            (_, Outcome::Unfinished) => return Ok(()),
            (_, other) => return Err(format!("its Cut does not come to an answer\n{other:?}")),
        }
        // lowered again, it is the same
        let mut checked = out.checked.ok_or("it was not checked")?;
        match idyllic_cut::lower::lower(&mut checked, "Main").map(|p| p.to_string()) {
            Ok(again) if again == cut => {}
            Ok(again) => return Err(format!("lowered again, its Cut is another\n{}", first_difference(cut, &again))),
            Err(why) => return Err(format!("it is not lowered again\n{}", why.join("\n"))),
        }
        compared.set(compared.get() + b.0.len());
        Ok(())
    });
    let (unkept, batches) = (unkept.into_inner(), 30 * check::times() as usize);
    assert!(unkept.len() * 10 <= batches, "in {} of {batches} lots, one says of its Cut:\n{}", unkept.len(), unkept[0]);
}

/// Set out by `idyll fmt`, a program is lowered to the same Cut.
#[test]
fn made_up_programs_set_out_are_the_same_programs() {
    holds_of_programs("made_up_programs_set_out_are_the_same_programs", 15, Programs { each: 10, on: On::Any }, |b, compared| {
        let text = b.text();
        let set_out = idyllic_format::format(&text).map_err(|e| format!("it cannot be set out\n{e:?}"))?;
        if set_out == text {
            return Err("setting it out changes nothing".into());
        }
        let (one, other) = (compiled(&text)?, compiled(&set_out)?);
        if one.cut.is_none() {
            return Ok(()); // (not lowered yet, and so not counted)
        }
        // (an instance with no name is named after where it is)
        let cut = |o: &Output| unplaced(o.cut.as_deref().unwrap_or_default());
        if cut(&one) != cut(&other) {
            return Err(format!("set out, it is lowered otherwise\n{}", first_difference(&cut(&one), &cut(&other))));
        }
        compared.set(compared.get() + b.0.len());
        Ok(())
    });
}

/// What `cut` comes to on a runtime, which it is given with `flags`. It
/// prints nothing, so its answer is all it writes.
fn ran(on: Runtime, flags: &[&str], cut: &str) -> Result<String, String> {
    let flags = flags.iter().map(|f| f.to_string()).collect();
    let timeout = Some(Duration::from_secs(300));
    let ran = runtime::run(cut, &Running { runtime: on, flags, timeout, ..Running::default() });
    match ran.outcome {
        runtime::Outcome::Answered(_) => Ok(ran.printed),
        other => Err(format!("{} does not come to an answer\n{other:?}\n{}", on.name(), ran.errors)),
    }
}

/// `batches` lots of `each` programs come to the interpreter's answers on a
/// runtime: many to a run, as starting it is most of what a small one costs.
fn run_alike(test: &str, batches: u32, each: usize, on: Runtime, flags: &[&str]) {
    let made_for = if on == Runtime::Glade { On::Glade } else { On::Any };
    holds_of_programs(test, batches, Programs { each, on: made_for }, |b, compared| {
        let out = compiled(&b.text())?;
        let Some(cut) = out.cut.as_deref() else { return Ok(()) };
        let Some(want) = reference(&out)? else { return Ok(()) };
        agree(on.name(), &ran(on, flags, cut)?, &want)?;
        compared.set(compared.get() + b.0.len());
        Ok(())
    });
}

#[test]
fn made_up_programs_run_alike_on_glade() {
    run_alike("made_up_programs_run_alike_on_glade", 8, 40, Runtime::Glade, &[]);
}

/// Built with nothing optimised, which is most of the time a build takes: a
/// value held one way and taken another is as wrong so.
#[test]
fn made_up_programs_run_alike_on_silo() {
    run_alike("made_up_programs_run_alike_on_silo", 2, 40, Runtime::Silo, &["-O0"]);
}

/// Built as a release is.
#[test]
fn made_up_programs_run_alike_on_silo_optimised() {
    run_alike("made_up_programs_run_alike_on_silo_optimised", 1, 12, Runtime::Silo, &[]);
}

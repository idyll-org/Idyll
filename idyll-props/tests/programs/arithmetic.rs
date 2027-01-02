//! Arithmetic at its edges: every numeric native, at every type it has one
//! for, on the numbers where machines have disagreed before. `num::apply`
//! says what each gives, which the reference interpreter is made of; the
//! checker, the Cut test machine, Glade and Silo each have their own.

use super::*;
use idyllic_builtins::num::{self, Answer, Gives, NumOp, NumTy, Number};
use idyllic_builtins::{IntResult, Prim, Width};
use idyllic_world::World;
use proptest::prelude::*;

/// Numbers of each type at the edges of what it holds.
fn edges(ty: NumTy) -> Vec<Number> {
    let whole = |min: i128, max: i128, bits: u32| -> Vec<i128> {
        let mut all = vec![0, 1, -1, 2, 3, 7, 10, min, max, min + 1, max - 1, max / 2, max / 2 + 1, min / 2, 1 << (bits / 2), (1 << (bits / 2)) - 1];
        all.retain(|n| (min..=max).contains(n));
        all.sort();
        all.dedup();
        all
    };
    const FLOATS: [f64; 23] = [
        0.0, -0.0, 1.0, -1.0, 0.5, -1.5, 2.5, 0.1, 3.0, 255.5, 1e10, -1e19, 1e29, 9007199254740991.0, 9007199254740992.0, 9223372036854775807.0,
        f64::MAX, f64::MIN_POSITIVE, 5e-324, 1e-10, f64::NAN, f64::INFINITY, f64::NEG_INFINITY,
    ];
    const FLOATS32: [f32; 17] = [
        0.0, -0.0, 1.0, -1.5, 0.1, 3.0, 16777215.0, 16777216.0, 1e19, 3e9, f32::MAX, f32::MIN_POSITIVE, 1e-45, -1e-10, f32::NAN, f32::INFINITY, f32::NEG_INFINITY,
    ];
    match ty {
        NumTy::Int => whole(i64::MIN.into(), i64::MAX.into(), 64).into_iter().map(|n| Number::Int(n as i64)).collect(),
        NumTy::Word(w) => {
            let max = w.mask() >> u32::from(w.signed());
            let min = if w.signed() { -i128::from(max) - 1 } else { 0 };
            whole(min, max.into(), w.bits()).into_iter().map(|n| Number::Word(w, w.wrap(n))).collect()
        }
        NumTy::Float => FLOATS.map(Number::Float).to_vec(),
        NumTy::Float32 => FLOATS32.map(Number::Float32).to_vec(),
    }
}

/// How far a shift may be asked to go: to the width and past it, whatever
/// the width, and back.
const SHIFTS: [i64; 16] = [0, 1, 7, 8, 9, 15, 16, 31, 32, 33, 63, 64, 65, -1, 1 << 40, i64::MIN];

/// `n`, written; not as a literal where that is not how one is had.
fn written(n: Number) -> String {
    match n {
        Number::Int(n) => format!("({n})"),
        Number::Word(Width::U64, b) => format!("uint64FromInt ({})", b as i64),
        Number::Word(w, b) => format!("({} : {})", w.value(b), w.name()),
        // (worked out as it runs: `known_bug_glade_tells_the_two_zeros_apart`)
        Number::Float(x) if x == 0.0 && x.is_sign_negative() => "floatMul 0.0 (-1.0)".into(),
        Number::Float(x) => print::float(x),
        Number::Float32(x) => format!("floatToFloat32 ({})", written(Number::Float(x.into()))),
    }
}

/// An operation: a native's, or a primitive of `Int`'s.
#[derive(Clone, Copy, Debug)]
enum Does {
    Num(NumOp, NumTy),
    Int(Prim),
}

/// Every operation there is on numbers.
fn operations() -> Vec<Does> {
    let ints = Prim::ALL.into_iter().filter(|p| *p != Prim::StrAppend).map(Does::Int);
    let natives = NumTy::all().flat_map(|ty| NumOp::ALL.into_iter().filter(move |op| op.at(ty)).map(move |op| Does::Num(op, ty)));
    ints.chain(natives).collect()
}

impl Does {
    fn name(self) -> String {
        match self {
            Does::Num(op, ty) => op.name(ty),
            Does::Int(p) => p.alias().into(),
        }
    }

    fn takes(self) -> Vec<NumTy> {
        match self {
            Does::Num(op, ty) => op.takes_each(ty),
            Does::Int(_) => vec![NumTy::Int; 2],
        }
    }

    /// What it gives, as text; `None` if it stops the program.
    fn gives(self, args: &[Number]) -> Option<String> {
        let truth = |b: bool| if b { "yes" } else { "no" }.to_string();
        match self {
            Does::Num(op, ty) => num::apply(op, ty, args).ok().map(|a| match a {
                Answer::Num(n) => n.to_string(),
                Answer::Bool(b) => truth(b),
                Answer::Text(t) => t,
            }),
            Does::Int(p) => {
                let [Number::Int(a), Number::Int(b)] = args else { panic!("two Ints") };
                p.on_ints(*a, *b).map(|r| match r {
                    IntResult::Int(n) => n.to_string(),
                    IntResult::Bool(b) => truth(b),
                })
            }
        }
    }

    /// What Idyll calls it: Std has the operations on bits, and hashing, as
    /// methods.
    fn called(self) -> String {
        match self {
            Does::Num(op @ (NumOp::BitAnd | NumOp::BitOr | NumOp::BitXor | NumOp::BitNot | NumOp::Shl | NumOp::Shr | NumOp::Ushr | NumOp::PopCount | NumOp::Hash), ty) => op.prim(ty),
            _ => self.name(),
        }
    }

    /// It done to `args`, written, as text.
    fn shown(self, args: &str) -> String {
        let done = format!("{} {args}", self.called());
        let of = |ty: NumTy| if ty == NumTy::Int { format!("showInt ({done})") } else { format!("{} ({done})", NumOp::Show.name(ty)) };
        let gives = match self {
            Does::Num(op, ty) => op.gives(ty),
            Does::Int(Prim::IntLt | Prim::IntEq) => Gives::Bool,
            Does::Int(_) => Gives::Num(NumTy::Int),
        };
        match gives {
            Gives::Num(ty) => of(ty),
            Gives::Bool => format!("if {done} then \"yes\" else \"no\""),
            Gives::Text => done,
        }
    }
}

/// Runs of an operation: on every pair of these numbers, or on each of them.
struct Table {
    does: Does,
    /// what it is given: a list for each argument
    on: Vec<Vec<Number>>,
}

impl Table {
    /// Every run of `does` at the edges that does not stop the program.
    fn at_edges(does: Does) -> Table {
        let shift = matches!(does, Does::Num(NumOp::Shl | NumOp::Shr | NumOp::Ushr, _));
        let mut on: Vec<Vec<Number>> = does.takes().into_iter().map(edges).collect();
        if shift {
            on[1] = SHIFTS.map(Number::Int).to_vec();
        }
        Table::running(does, on)
    }

    /// The runs of `does` on these that do not stop the program: what stops
    /// one is the last argument's doing, a zero divided by, or what has no
    /// floor.
    fn running(does: Does, mut on: Vec<Vec<Number>>) -> Table {
        let last = on.pop().expect("an argument");
        let first = on.first().map(|xs| xs[xs.len() / 2]);
        let runs = |y: &Number| does.gives(&first.into_iter().chain([*y]).collect::<Vec<_>>()).is_some();
        on.push(last.into_iter().filter(runs).collect());
        Table { does, on }
    }

    /// Every run of `does` on the numbers `bits` are, of each type, that does
    /// not stop the program.
    fn at(does: Does, bits: &[u64]) -> Table {
        let number = |ty: NumTy, b: u64| match ty {
            NumTy::Int => Number::Int(b as i64),
            NumTy::Word(w) => Number::Word(w, b & w.mask()),
            NumTy::Float => Number::Float(f64::from_bits(b)),
            NumTy::Float32 => Number::Float32(f32::from_bits(b as u32)),
        };
        let on = does.takes().into_iter().map(|ty| bits.iter().map(|b| number(ty, *b)).collect()).collect();
        Table::running(does, on)
    }

    fn runs(&self) -> Vec<Vec<Number>> {
        match &self.on[..] {
            [xs] => xs.iter().map(|x| vec![*x]).collect(),
            [xs, ys] => xs.iter().flat_map(|x| ys.iter().map(move |y| vec![*x, *y])).collect(),
            _ => unreachable!("one or two"),
        }
    }

    /// What it comes to, each run's answer ended by a space.
    fn wanted(&self) -> String {
        self.runs().iter().map(|args| self.does.gives(args).expect("it runs") + " ").collect()
    }

    /// The same, for Idyll to work out.
    fn text(&self) -> String {
        let list = |xs: &[Number]| xs.iter().rev().fold("Nil".to_string(), |rest, x| format!("{} :: {rest}", written(*x)));
        let of: Vec<&str> = self.does.takes().into_iter().map(NumTy::name).collect();
        match &self.on[..] {
            [xs] => format!("each (\\(x : {}) -> {}) ({})", of[0], self.does.shown("x"), list(xs)),
            [xs, ys] => format!("pairs (\\(x : {}) (y : {}) -> {}) ({}) ({})", of[0], of[1], self.does.shown("x y"), list(xs), list(ys)),
            _ => unreachable!("one or two"),
        }
    }

    /// Where `got` is not what is wanted.
    fn wrong(&self, got: &str) -> Vec<String> {
        let wanted = self.wanted();
        let (got, wanted): (Vec<&str>, Vec<&str>) = (got.split(' ').collect(), wanted.split(' ').collect());
        let mut out = Vec::new();
        for (i, args) in self.runs().iter().enumerate() {
            if got.get(i) != wanted.get(i) {
                let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                out.push(format!("{} {}: {}, not {}", self.does.name(), args.join(" "), got.get(i).unwrap_or(&"(nothing)"), wanted[i]));
            }
        }
        out
    }
}

/// What a table is worked out by.
const TABLES: &str = "\
use Std.Hash (hash)
use Std.Num.Bits (bitAnd, bitOr, bitXor, bitNot, shl, shr, ushr, popCount)

each : {a : Type} -> (a -> String) -> List a -> String
each f Nil = \"\"
each f (x :: xs) = f x ++ \" \" ++ each f xs

pairs : {a b : Type} -> (a -> b -> String) -> List a -> List b -> String
pairs f Nil ys = \"\"
pairs f (x :: xs) ys = each (f x) ys ++ pairs f xs ys

";

/// A program that prints each table on a line.
fn printing(tables: &[Table]) -> String {
    let mut out = TABLES.to_string();
    for (i, t) in tables.iter().enumerate() {
        out += &format!("table{i} : () -> String\ntable{i} _ = {}\n\n", t.text());
    }
    let lines: Vec<String> = (0..tables.len()).map(|i| format!("  let u{i} = writeLine (table{i} ()) in\n")).collect();
    out + &format!("main : () -> () ! Console\nmain _ =\n{}  ()\n", lines.concat())
}

/// What a program that prints prints, by the interpreter and by the Cut test
/// machine.
fn printed_here(out: &Output) -> Result<[(&'static str, String); 2], String> {
    let mut world = World::captured();
    let checked = out.checked.as_ref().ok_or("it was not checked")?;
    match idyll_eval::evaluate_in(checked, 100 * FUEL, &mut world) {
        Some(Ok(_)) => {}
        other => return Err(format!("the interpreter does not end\n{:?}", other.map(|r| r.map(|o| o.answer)))),
    }
    let cut = out.cut.as_deref().ok_or("there is no Cut")?;
    let program = idyllic_cut::parse::program(cut)?;
    match idyllic_cut::run::run(&program, 100 * FUEL as usize) {
        (printed, Outcome::Done(_)) => Ok([("the interpreter", world.into_output()), ("Cut", printed)]),
        (_, other) => Err(format!("its Cut does not end\n{other:?}")),
    }
}

/// The tables as each machine works them out are what they are to be.
fn agree_on(tables: &[Table]) -> Result<(), String> {
    let out = compiled(&printing(tables))?;
    let mut all = printed_here(&out)?.to_vec();
    let cut = out.cut.as_deref().expect("it has run");
    all.push(("Glade", ran(Runtime::Glade, &[], cut)?));
    all.push(("Silo", ran(Runtime::Silo, &[], cut)?));
    let mut wrong = Vec::new();
    for (who, printed) in &all {
        let lines: Vec<&str> = printed.lines().collect();
        for (i, t) in tables.iter().enumerate() {
            wrong.extend(t.wrong(lines.get(i).unwrap_or(&"")).into_iter().map(|w| format!("{who}: {w}")));
        }
    }
    match &wrong[..] {
        [] => Ok(()),
        _ => Err(format!("{} runs are wrong\n{}", wrong.len(), wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n"))),
    }
}

#[test]
fn arithmetic_at_its_edges_is_the_same_everywhere() {
    let tables: Vec<Table> = operations().into_iter().map(Table::at_edges).collect();
    let runs: usize = tables.iter().map(|t| t.runs().len()).sum();
    assert!(tables.len() > 170 && runs > 15_000, "only {runs} runs of {} operations", tables.len());
    if let Err(why) = agree_on(&tables) {
        panic!("{why}");
    }
}

/// On any numbers, a few at a time: each operation on each two of them.
#[test]
fn arithmetic_on_any_numbers_is_the_same_everywhere() {
    let bits = proptest::collection::vec(any::<u64>(), 1..8);
    let show = |bits: &Vec<u64>| format!("on the numbers of these bits:\n{bits:#018x?}");
    check::holds("arithmetic_on_any_numbers_is_the_same_everywhere", 2, bits, show, |bits| {
        agree_on(&operations().into_iter().map(|does| Table::at(does, bits)).collect::<Vec<_>>())
    });
}

/// What the checker works out in a type, which of numbers is `Int`'s own
/// operations, is what a program would: that a table is the text it should be
/// is a proof by `Refl`.
#[test]
fn arithmetic_in_a_type_is_the_same() {
    let tables: Vec<Table> = operations().into_iter().filter(|does| matches!(does, Does::Int(_))).map(Table::at_edges).collect();
    assert_eq!(tables.len(), 7);
    let proofs = |tables: &[Table], wanted: &dyn Fn(&Table) -> String| {
        let mut out = format!("{TABLES}data Eq (a : Type) (x : a) : a -> Type where\n  Refl : Eq a x x\n\n");
        for (i, t) in tables.iter().enumerate() {
            out += &format!("is{i} : Eq String ({}) {}\nis{i} = Eq.Refl\n\n", t.text(), print::quoted(&wanted(t)));
        }
        out + "0\n"
    };
    if let Err(why) = compiled(&proofs(&tables, &Table::wanted)) {
        panic!("{why}");
    }
    // (and what is not so is not proved)
    let one = |t: &Table| t.wanted() + " ";
    assert!(compiled(&proofs(&tables[..1], &one)).is_err(), "it proves anything");
}

/// The integer natives too, on literals, which the checker computes as they
/// run (`Eval::reduce_native`): each table's answers, as a list of lists,
/// are proved by `Refl`. What is on or gives a float, or text, or a hash, is
/// not computed there, and what stops a program is not in a table.
#[test]
fn integer_natives_in_a_type_are_the_same() {
    let computed = |does: &Does| match *does {
        Does::Num(NumOp::Show | NumOp::Hash | NumOp::ToFloat | NumOp::ToFloat32 | NumOp::Floor, _) => false,
        Does::Num(op, ty) => !ty.is_float() && op.gives(ty) != Gives::Text,
        Does::Int(_) => false,
    };
    let tables: Vec<Table> = operations().into_iter().filter(computed).map(Table::at_edges).collect();
    let runs: usize = tables.iter().map(|t| t.runs().len()).sum();
    assert!(tables.len() > 100 && runs > 10_000, "only {runs} runs of {} operations", tables.len());
    // its answer, as Idyll writes one of its type
    let answer = |does: Does, args: &[Number]| match does {
        Does::Num(op, ty) => match num::apply(op, ty, args).expect("it runs") {
            Answer::Num(n) => written(n),
            Answer::Bool(b) => if b { "True" } else { "False" }.to_string(),
            Answer::Text(_) => unreachable!("not computed"),
        },
        Does::Int(_) => unreachable!("not a native"),
    };
    let gives = |does: Does| match does {
        Does::Num(op, ty) => match op.gives(ty) {
            Gives::Num(t) => t.name().to_string(),
            _ => "Bool".to_string(),
        },
        Does::Int(_) => unreachable!("not a native"),
    };
    let list = |xs: Vec<String>| xs.into_iter().rev().fold("Nil".to_string(), |rest, x| format!("{x} :: {rest}"));
    let proofs = |tables: &[Table], off: bool| {
        let mut out = format!(
            "{TABLES}data Eq (a : Type) (x : a) : a -> Type where\n  Refl : Eq a x x\n\n\
             eachL : {{a b : Type}} -> (a -> b) -> List a -> List b\neachL f Nil = Nil\neachL f (x :: xs) = f x :: eachL f xs\n\n\
             pairsL : {{a b c : Type}} -> (a -> b -> c) -> List a -> List b -> List (List c)\npairsL f Nil ys = Nil\npairsL f (x :: xs) ys = eachL (f x) ys :: pairsL f xs ys\n\n"
        );
        for (i, t) in tables.iter().enumerate() {
            let of: Vec<&str> = t.does.takes().into_iter().map(NumTy::name).collect();
            let items = |xs: &[Number]| list(xs.iter().map(|x| written(*x)).collect());
            let answers = |x: Option<Number>, ys: &[Number]| -> Vec<String> {
                ys.iter().map(|y| answer(t.does, &x.into_iter().chain([*y]).collect::<Vec<_>>())).collect()
            };
            // (one answer too many, which is not proved)
            let off = |mut xs: Vec<String>| {
                if off {
                    xs.insert(0, xs[0].clone());
                }
                xs
            };
            let (ty, done, wanted) = match &t.on[..] {
                [xs] => (
                    format!("List {}", gives(t.does)),
                    format!("eachL (\\(x : {}) -> {} x) ({})", of[0], t.does.called(), items(xs)),
                    list(off(answers(None, xs))),
                ),
                [xs, ys] => (
                    format!("List (List {})", gives(t.does)),
                    format!("pairsL (\\(x : {}) (y : {}) -> {} x y) ({}) ({})", of[0], of[1], t.does.called(), items(xs), items(ys)),
                    list(off(xs.iter().map(|x| format!("({})", list(answers(Some(*x), ys)))).collect())),
                ),
                _ => unreachable!("one or two"),
            };
            out += &format!("is{i} : Eq ({ty}) ({done}) ({wanted})\nis{i} = Eq.Refl\n\n");
        }
        out + "0\n"
    };
    if let Err(why) = compiled(&proofs(&tables, false)) {
        panic!("{why}");
    }
    // (and what is not so is not proved)
    assert!(compiled(&proofs(&tables[..1], true)).is_err(), "it proves anything");
}

/// Dividing by zero, and rounding down what has no floor, stop a program
/// there, on every machine: what came before is printed, and nothing after.
#[test]
fn what_stops_a_program_stops_it_everywhere() {
    let zero = |ty: NumTy| edges(ty).into_iter().find(|n| n.to_string() == "0").expect("a zero");
    let mut stops: Vec<(Does, Vec<Number>)> = Vec::new();
    for does in operations() {
        match does {
            Does::Int(Prim::IntDiv | Prim::IntMod) => stops.push((does, vec![Number::Int(5), Number::Int(0)])),
            Does::Num(NumOp::Div | NumOp::Mod, ty @ NumTy::Word(_)) => stops.push((does, vec![*edges(ty).last().expect("an edge"), zero(ty)])),
            Does::Num(NumOp::Floor, ty) => stops.extend(edges(ty).into_iter().filter(|n| does.gives(&[*n]).is_none()).map(|n| (does, vec![n]))),
            _ => {}
        }
    }
    assert_eq!(stops.len(), 22);
    assert!(stops.iter().all(|(does, args)| does.gives(args).is_none()));
    // the one a program is told to do, by its argument
    let mut text = TABLES.to_string();
    for (i, (does, args)) in stops.iter().enumerate() {
        let args: Vec<String> = args.iter().map(|a| format!("({})", written(*a))).collect();
        text += &format!("stop{i} : () -> String\nstop{i} _ = {}\n\n", does.shown(&args.join(" ")));
    }
    let cases: String = (0..stops.len()).map(|i| format!("  \"{i}\" -> stop{i} ()\n")).collect();
    text += &format!("stop : String -> String\nstop n = case n of\n{cases}  _ -> \"none\"\n\n");
    let doing = |n: &str| format!("{text}main : () -> () ! {{Console, Process}}\nmain _ =\n  let u = writeLine \"before\" in writeLine (stop ({n}))\n");
    let mut wrong = Vec::new();
    let told = compiled(&doing("case args () of { n :: _ -> n; Nil -> \"\" }")).unwrap_or_else(|why| panic!("{why}"));
    let cut = told.cut.as_deref().expect("its Cut");
    let dir = runtime::private_dir("idyll-props").expect("a directory");
    let built = runtime::build(cut, Runtime::Silo, &dir, "stops").unwrap_or_else(|why| panic!("{why}"));
    for (i, (does, args)) in stops.iter().enumerate() {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let what = format!("{} {}", does.name(), args.join(" "));
        let how = Running { args: vec![i.to_string()], timeout: Some(Duration::from_secs(60)), ..Running::default() };
        for (on, ran) in [("Glade", runtime::run(cut, &how)), ("Silo", runtime::run_executable(&built, &how))] {
            if !matches!(ran.outcome, runtime::Outcome::Stopped(_)) || ran.printed != "before\n" {
                wrong.push(format!("{what} on {on}: {:?}, having printed {:?}", ran.outcome, ran.printed));
            }
        }
        let out = compiled(&doing(&format!("\"{i}\""))).unwrap_or_else(|why| panic!("{why}"));
        let mut world = World::captured();
        let ended = idyll_eval::evaluate_in(out.checked.as_ref().expect("it was checked"), FUEL, &mut world);
        if !matches!(ended, Some(Err(EvalError::Stopped(_)))) || world.output() != "before\n" {
            wrong.push(format!("{what} in the interpreter: {:?}, having printed {:?}", ended.map(|r| r.map(|o| o.answer)), world.output()));
        }
        let program = idyllic_cut::parse::program(out.cut.as_deref().expect("its Cut")).expect("its Cut reads back");
        let (printed, ended) = idyllic_cut::run::run(&program, FUEL as usize);
        if !matches!(ended, Outcome::Stopped(_)) || printed != "before\n" {
            wrong.push(format!("{what} as Cut: {ended:?}, having printed {printed:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{} do not stop there:\n{}", wrong.len(), wrong.join("\n"));
}

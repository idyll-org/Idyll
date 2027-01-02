//! A checked Idyll program, lowered to Cut.
//!
//! The elaborated program is Core: the top-level definitions as `let`s
//! around the program's expression, and the recursive ones apart.  Each
//! top-level definition becomes a `def` if it is a function and a `val` if
//! not; the expression becomes the entry, a `def` with nothing but its
//! continuation.
//!
//! Terms are lowered in continuation-passing style: a term and the consumer
//! its value goes to make a statement, and an argument is computed into a
//! variable first, so that arguments are computed left to right, before the
//! call, as Idyll's are.  What erasure promised is kept: an argument of grade
//! `0` is never computed, and a binder of grade `0` is no parameter, except
//! that a type parameter becomes a descriptor parameter, and a type argument
//! a descriptor, which is how a function generic in a type is told how values
//! of it are represented.  Every binder's representation comes from its type,
//! by the checker's [`Typer`].
//!
//! A recursive definition inside another is lifted out to a `def` of its
//! own, since Cut has no local recursion (see [`Lower::lift`]): what it uses
//! of where it was defined becomes its first parameters, and every use of
//! it passes them.
//!
//! The program's answer is written out as the REPL writes it, since the
//! runtimes print only strings: see [`show`].
//!
//! A native the runtime has no primitive for is a `def` of the program's
//! own: see [`natives`].

mod natives;
mod nats;
mod pipes;
mod show;
mod wrappers;

use super::*;
use idyllic_ast::Lit;
use idyllic_builtins::{Builtin, Native, NumOp, NumTy, Prim};
use idyllic_typecheck::natives::NativeInfo;
use idyllic_typecheck::core::{Core, Head, Note, Place};
use idyllic_typecheck::grade::Grade;
use idyllic_typecheck::typer::{self, Scope, Typer};
use idyllic_typecheck::value::Value;
use idyllic_typecheck::persistent::PVec;
use idyllic_typecheck::{RecDef, TypeCheckResult};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

/// What a program run by [`lower_marked`] writes on standard output just
/// before it exits of its own accord (see [`Lower::exit_marked`]): a
/// failure its runtime stops it with comes with none.
pub const EXIT_MARK: char = '\u{1f}';

/// The runtime's operation for each world operation of the prelude's that
/// has one of the same shape.
/// The prelude's `Stm` operations: never the runtime's, but `Std.Stm`'s
/// handlers'.
const STM_SIGNALS: [&str; 2] = ["retrySignal", "conflictSignal"];

const NATIVE: &[(&str, &str)] = &[
    ("writeOutput", "Console.writeOutput"),
    ("writeError", "Console.writeError"),
    ("readLine", "Console.readLine"),
    ("rawMode", "Console.rawMode"),
    ("readKey", "Console.readKey"),
    ("terminalSize", "Console.terminalSize"),
    ("readExact", "Console.readExact"),
    ("readToString", "Fs.readToString"),
    ("readBytes", "Fs.readBytes"),
    ("writeString", "Fs.writeString"),
    ("writeBytes", "Fs.writeBytes"),
    ("appendString", "Fs.appendString"),
    ("removeFile", "Fs.removeFile"),
    ("createDir", "Fs.createDir"),
    ("createDirAll", "Fs.createDirAll"),
    ("removeDir", "Fs.removeDir"),
    ("removeDirAll", "Fs.removeDirAll"),
    ("rename", "Fs.rename"),
    ("copy", "Fs.copy"),
    ("listDir", "Fs.readDir"),
    ("exists", "Fs.exists"),
    ("isFile", "Fs.isFile"),
    ("isDir", "Fs.isDir"),
    ("metadata", "Fs.metadata"),
    ("exit", "Process.exit"),
    ("currentPid", "Process.currentPid"),
    ("currentExe", "Process.currentExe"),
    ("currentDir", "Process.currentDir"),
    ("argv", "Process.argv"),
    ("getEnv", "Process.getEnv"),
    ("setEnv", "Process.setEnv"),
    ("removeEnv", "Process.removeEnv"),
    ("isTerminal", "Process.isTerminal"),
    ("ffiOpen", "Process.ffiOpen"),
    ("ffiSymbol", "Process.ffiSymbol"),
    ("ffiAlloc", "Process.ffiAlloc"),
    ("ffiFree", "Process.ffiFree"),
    ("ffiWriteInts", "Process.ffiWriteInts"),
    ("ffiReadInts", "Process.ffiReadInts"),
    ("ffiWriteFloats", "Process.ffiWriteFloats"),
    ("ffiReadFloats", "Process.ffiReadFloats"),
    ("ffiReadText", "Process.ffiReadText"),
    ("ffiFailure", "Process.ffiFailure"),
    ("ffiCall", "Process.ffiCall"),
    ("tcpListen", "Net.tcpListen"),
    ("tcpAccept", "Net.tcpAccept"),
    ("tcpConnect", "Net.tcpConnect"),
    ("tcpRead", "Net.tcpRead"),
    ("tcpWrite", "Net.tcpWrite"),
    ("tcpClose", "Net.tcpClose"),
    ("tcpTimeout", "Net.tcpTimeout"),
    ("tcpLocalPort", "Net.tcpLocalPort"),
    ("netResolve", "Net.resolve"),
    ("tlsConnect", "Net.tlsConnect"),
    ("tlsAccept", "Net.tlsAccept"),
    ("spawnCaptured", "Process.spawn"),
    ("spawnInherited", "Process.status"),
    ("nextInt", "Random.nextInt"),
    ("intBetween", "Random.intBetween"),
    ("nextSeed", "Random.nextSeed"),
    ("secureBytes", "Entropy.secureBytes"),
    ("now", "Time.now"),
    ("monotonic", "Time.monotonic"),
    ("sleep", "Time.sleep"),
    ("fail", "Test.fail"),
    ("logAt", "Log.logAt"),
];

/// The roles the prelude's types play, by their paths there.
const ROLES: &[(&str, &str)] = &[
    ("none", "Maybe.Nothing"),
    ("some", "Maybe.Just"),
    ("err", "Result.Err"),
    ("ok", "Result.Ok"),
    ("nil", "List.Nil"),
    ("cons", "List.::"),
    ("file-meta", "FileMeta.FileMeta"),
];

/// What a parameter of a function becomes.
#[derive(Clone, Debug, PartialEq)]
enum Param {
    /// a value, with its representation
    Value(Rep),
    /// a descriptor, for a type parameter, or a family that takes no types
    Desc,
    /// two things, for a family that takes types, `f : Type -> Type`: the
    /// descriptor of what it makes, if that is the same whatever they are,
    /// and -1; or else, as `\a -> a` is as what it is given, anything, and
    /// the place of the one it is as
    Family,
    /// a value of what such a family makes, `f a`, and before it the
    /// descriptor of that, which no one parameter is
    Keyed,
    /// a value of a type that computes, `Of b`, as `any`
    Held,
    /// a record with fields that are types (a trait's dictionary with
    /// associated types): the record, with its representation, and then a
    /// descriptor for each of those fields, of the constructor's fields at
    /// these places (see `Typer::type_fields`)
    Dict(Rep, usize, Vec<usize>),
    /// nothing: erased
    Skip,
    /// a function that the `def` only gives two values at once (or passes
    /// on to itself, in the same place): an object whose one method,
    /// `apply2`, takes both (see [`Lower::pair_params`])
    Pair,
}

/// What a variable of Core's context is, in Cut.
#[derive(Clone, Debug)]
enum Slot {
    /// a value, and how its variable holds it, which is how it was bound
    /// (see [`Lower::holding`]): as its type says, or as `any` (see
    /// [`Lower::to_any`]) where nothing told how one of it is, `Of b`. It is
    /// taken out of that wherever what `b` is says what it is, and a type
    /// that is only a descriptor is held as one
    Var(String, Rep),
    /// a type parameter: the descriptor variable carrying it, if there is
    /// one, and the representation variable it is
    TypeVar(Option<String>, String),
    /// a family that takes types, `f : Type -> Type`: the variables of its
    /// descriptor and of which it is of those it takes (see [`Param::Family`])
    Family(String, String),
    /// nothing at run time
    Erased,
    /// something there where what is being made a `def` of its own was, and
    /// not passed to it, as nothing was seen to need it: if something does,
    /// whose it is wants it, and the program is lowered again (see
    /// [`Learned`])
    Missing(Owner),
    /// a top-level value
    Val(Symbol),
    /// a top-level function, with its parameters
    Def(Symbol, Rc<Vec<Param>>),
    Prim(Prim),
    /// a handler clause's resumption
    Resume(String),
}

/// Where a term is lowered. It is copied into each binder lowered under it
/// and kept for each top-level definition (`levels`), and a linked program's
/// holds every top-level definition it sees, so `slots` is persistent, as
/// `scope`'s context is: a copy is O(1), not O(slots).
#[derive(Clone)]
struct Env {
    /// what each variable in scope is, by level
    slots: PVec<Slot>,
    scope: Scope,
    /// the fields that are types of the records bound at these levels: the
    /// variable at that level, the field's place, and the descriptor
    /// variable passed for it, if there is one, and the representation
    /// variable it is (`typer::Rep::Field`)
    fields: Vec<(usize, usize, Option<String>, String)>,
    /// the effect variables the `def` being lowered declares, by level, with
    /// their names in Cut and kinds: what a row may name
    effect_vars: Vec<(usize, String, Kind)>,
    /// what is known of what families make of types, `f a`, and of types
    /// that compute, `Of b`: each by what it is of (`typer::Rep::Of`,
    /// `typer::Rep::Stuck`), with its descriptor's variable and its
    /// representation variable
    keys: Vec<Key>,
    /// the variables that are erased arguments of a constructor matched on,
    /// each with its name
    made: Vec<(usize, String)>,
    /// and those that are erased arguments of a function made here
    erased: Vec<usize>,
}

type Key = (typer::Rep, String, String);

/// What is done with a value once it is worked out (see [`Lower::atom`]),
/// with the lowering it is part of (`L`): called once, after which nothing
/// else is done with it.  That it is called once is what lets it move what
/// it holds, the continuation above all, into the statement it makes rather
/// than copy it; and that continuation may be a long one.  The rest of a list
/// literal, `#[a, b, ..]`, is computed with the `cons` of each element before
/// it as where it goes, and a copy of that at each element made lowering one
/// quadratic in its length.
type Then<'a, L, T> = Box<dyn FnOnce(&mut L, T) -> Statement + 'a>;

/// What a `def` made of part of another is of: a recursive definition
/// inside another, by its unique, or anything else, by its symbol.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Owner {
    Local(usize),
    /// (shared, as each variable a nested one is without says which)
    Part(Rc<Symbol>),
}

/// What lowering a program once tells of how to lower it again: as little
/// as was seen to be needed is done the first time, and what that leaves
/// out is found where it is missed.
#[derive(Default)]
struct Learned {
    /// the variables, by their levels, that a `def` made of part of another
    /// is to be given too
    wants: HashMap<Owner, BTreeSet<usize>>,
    /// what is known wherever each recursive definition inside another is
    /// used, which alone it may be lowered by: one used in two alternatives
    /// of a `case` is not to take what the first says for true in the other
    known: HashMap<usize, typer::Known>,
    /// the uniques of the copies of those, each by what it is a copy of, the
    /// level there are more variables at, and how many (see [`Lower::moved`])
    copies: HashMap<(usize, usize, usize), usize>,
    /// whether something was found that lowering this time did not know
    again: bool,
}

/// What a `def` made of part of another is given of it: see
/// [`Lower::enclosed`].
struct Enclosed {
    env: Env,
    params: Vec<Binder>,
    rep_vars: Vec<(String, String)>,
    /// what it is given for them, where it is made, with what has to be
    /// worked out first
    given: Vec<Producer>,
    bound: Bound,
    /// the representation variable each of the ones where it was made is
    rep_names: HashMap<String, String>,
}

struct Lower<'t> {
    typer: &'t mut Typer,
    symbols: &'t HashMap<usize, (String, String)>,
    ctors: &'t HashMap<usize, idyllic_typecheck::CtorInfo>,
    dtors: &'t HashMap<usize, idyllic_typecheck::DtorInfo>,
    ops: &'t HashMap<usize, idyllic_typecheck::handlers::OpInfo>,
    natives: &'t HashMap<usize, NativeInfo>,
    recs: HashMap<usize, RecDef>,
    /// each recursive definition's parameters, worked out when first needed
    rec_params: HashMap<usize, Rc<Vec<Param>>>,
    /// each recursive definition inside another: the level the top-level
    /// scope it is in reaches, and the levels from there to its own that
    /// it uses (see [`local_free_levels`])
    local: HashMap<usize, (usize, Uses)>,
    /// each such definition once lifted: its symbol, its parameters (what
    /// it captures first), and the levels it captures
    lifted: HashMap<usize, (Symbol, Rc<Vec<Param>>, Vec<usize>)>,
    package: String,
    /// the unique of each top-level `let`
    toplevel: Vec<usize>,
    /// the scope at each level the top-level `let`s reach
    levels: Vec<Env>,
    fresh: usize,
    defs: Vec<Def>,
    vals: Vec<Val>,
    datas: BTreeSet<usize>,
    effects: BTreeSet<usize>,
    performed: BTreeSet<usize>,
    errors: Vec<String>,
    /// what shows each type the answer has in it (see [`show`])
    shows: HashMap<String, Option<show::ShowDefs>>,
    /// each type shown, as it is written, with the constants each that is
    /// written so mentions (see `show.rs`)
    written: HashMap<String, Vec<Vec<usize>>>,
    /// an operation the entry handles itself (`abort`), which so needs no
    /// runtime operation
    handled_by_entry: Option<usize>,
    /// what C may call: each definition, the name C calls it by, and how
    /// what it answers is held
    c_exports: Vec<(usize, String, Rep)>,
    /// whether the program may put a release on a thread's release stack
    /// (see [`Lower::abort_handler`])
    releases: bool,
    /// the natives with no primitive whose `def`s have been made
    natives_made: std::collections::HashSet<Native>,
    /// The lambda that is the body of the closure being made, if that is
    /// one: what is after its last binder is a `def` of its own (see
    /// [`Self::closure`]).
    curried: Option<*const Core>,
    /// The variables of the `def` being lowered that are [`Param::Pair`]s.
    pairs: HashSet<String>,
    /// whether a value has been put in a box to go where an operation takes
    /// or gives `any` (see [`Lower::boxed`]), so the box's type is declared
    boxes_used: bool,
    /// the `def`s that give a pointer or a string as `any`, made so far (see
    /// [`Lower::keeper`])
    keepers: Vec<Def>,
    /// the resumptions of clauses whose operation gives `any`: what they
    /// resume with goes as `any`
    boxed_resumes: std::collections::HashSet<String>,
    /// the types whose `#atom` has been made
    atoms: std::collections::HashSet<String>,
    show_defs: Vec<Def>,
    /// the prelude's `showInt`, kept for showing an answer
    show_int: Option<Symbol>,
    /// whether the program was built to be debugged: then its Cut says
    /// where each position the elaborator put is (see [`Note::At`]), and what
    /// the source calls its names
    debug: bool,
    /// the package the program is, whose declarations are shown by their
    /// names alone, if it says
    own: Option<String>,
    /// the files the positions are in, by their place in `Program::sources`
    sources: Vec<Source>,
    source_places: HashMap<(String, String), u32>,
    names: Names,
    /// the local function a lambda about to be made an object is, `(the
    /// lambda, its name)`: what its method is shown as
    naming: Option<(*const Core, String)>,
    /// how many closures generic in a type have been made `def`s of their
    /// own (see [`Lower::generic_closure`]), in each `def`
    generics: HashMap<Option<Symbol>, usize>,
    /// the `def`s being lowered, innermost last
    frames: Vec<Symbol>,
    /// what lowering the program before told, and what this time does
    learned: &'t mut Learned,
    /// what is known wherever each definition lifted has been used so far,
    /// and what it was lowered by
    seen: HashMap<usize, (typer::Known, typer::Known)>,
    /// the continuations that take what they are given as `any`
    as_any: std::collections::HashSet<String>,
    /// the continuations that take the descriptor of a type, given the type
    /// (see [`Lower::describe`])
    as_desc: std::collections::HashSet<String>,
    /// each type family that computes, as the `def` that gives what its
    /// types are represented as (see [`Lower::family`])
    families: HashMap<usize, Option<(Symbol, Rc<Vec<Param>>)>>,
    /// the functions only types use that working one out calls, each made a
    /// `def` of the program's (see [`Lower::only_in_types`])
    in_types: HashMap<usize, Option<(Symbol, Rc<Vec<Param>>)>>,
    /// the variables that are functions made ones of `any` (see
    /// [`Lower::converted`])
    converted: std::collections::HashSet<String>,
    /// How each of those takes its first two values, where it takes two:
    /// as `any` where the type it was made of says so. What a function given
    /// two at once ([`Param::Pair`]) made of it gives it.
    converted_takes: HashMap<String, Vec<Rep>>,
    /// the data types being shown, each inside the one before it, with how
    /// long their types are, written out (see `show.rs`)
    showing: Vec<(usize, usize)>,
    /// the type a descriptor is being worked out for, written out
    telling: Option<String>,
    /// the functions given to others that take something erased: where, by
    /// how many variables there were, what that is called, what each is given
    /// to, and what it is called there (see [`Lower::refuse`])
    erasing: Vec<(usize, String, String, String)>,
}

/// `c` with each solved metavariable replaced by its solution (see
/// [`Core::zonked`]).
fn zonk(solutions: &[Option<Rc<Core>>], c: &Rc<Core>) -> Rc<Core> {
    c.zonked(solutions)
}

/// Lower a checked (and linked) program, whose own package is `package`.

pub fn lower(tc: &mut TypeCheckResult, package: &str) -> Result<Program, Vec<String>> {
    lower_with(tc, package, None)
}

/// The same, with `mark` written in front of the answer, so that whoever
/// runs it can tell the answer from what the program printed before it:
/// the runtimes write the answer right after.
pub fn lower_marked(tc: &mut TypeCheckResult, package: &str, mark: &str) -> Result<Program, Vec<String>> {
    lower_with(tc, package, Some(mark))
}

fn lower_with(tc: &mut TypeCheckResult, package: &str, mark: Option<&str>) -> Result<Program, Vec<String>> {
    // an answer is shown with the prelude's `showInt`, so it stays
    let show_int = tc.symbols.iter().find(|(_, (p, path))| p == "Prelude" && path == "showInt").map(|(u, _)| *u);
    if !tc.ran_main {
        tc.roots.extend(show_int);
    }
    // a hole is lowered as what it was solved with: first, so that what
    // only a solution uses is kept
    let solutions = tc.meta_solutions.clone();
    tc.program = tc.program.as_ref().map(|p| zonk(&solutions, p));
    for d in &mut tc.rec_defs {
        d.core = zonk(&solutions, &d.core);
    }
    // what the program never uses (most of the prelude, say) is left out
    let Some((program, live)) = idyllic_typecheck::prune::prune(tc) else {
        return Err(vec!["there is no program: it only declares".into()]);
    };
    // a small function of a trait given an instance is the call it makes
    let (program, live) = wrappers::unwrapped(tc, program, live);
    // the prelude's pipes given all they take are the calls they make
    let (program, live) = pipes::direct(tc, program, live);
    // the recursive definitions on natural numbers that need not count
    let fast = nats::recognised(tc, &live);
    let mut learned = Learned::default();
    // (a program built to be debugged has positions in it)
    let debug = placed(&program) || tc.rec_defs.iter().any(|d| live.contains(&d.unique) && placed(&d.core));
    // (each time knows more than the one before: a variable a `def` wants,
    // or less that is known where one is used. Only so many are there)
    for _ in 0..ROUNDS {
        let out = lower_once(tc, package, mark, show_int, &program, &live, &mut learned, debug, &fast);
        if !std::mem::take(&mut learned.again) {
            // (a program where a value is certainly not held as what takes it
            // says would answer wrongly or crash, so it is never given to a
            // runtime. What only may be wrong, the tests look for)
            let Ok(program) = &out else { return out };
            let wrong = crate::check::certain(program);
            if !wrong.is_empty() {
                return Err(vec![format!("{}: this is the compiler's mistake, and not the program's", wrong.join("; "))]);
            }
            return out;
        }
    }
    Err(vec!["what the program's local functions use could not be worked out: this is not lowered yet".into()])
}

/// Where the uniques of copies start (see [`Lower::moved`]): above any the
/// program has.
const COPIES: usize = 1 << 48;

/// How many times a program is lowered to learn what its parts use.
const ROUNDS: usize = 64;

#[allow(clippy::too_many_arguments)]
fn lower_once(
    tc: &mut TypeCheckResult,
    package: &str,
    mark: Option<&str>,
    show_int: Option<usize>,
    program: &Rc<Core>,
    live: &std::collections::HashSet<usize>,
    learned: &mut Learned,
    debug: bool,
    fast: &HashMap<usize, (usize, nats::Fast)>,
) -> Result<Program, Vec<String>> {
    let recs: HashMap<usize, RecDef> =
        tc.rec_defs.iter().filter(|d| live.contains(&d.unique)).map(|d| (d.unique, d.clone())).collect();
    let toplevel = tc.toplevel.clone();
    let (ran_main, body_type, answer_debug) = (tc.ran_main, tc.body_type.clone(), tc.answer_debug);
    let c_exports = c_exports(tc);
    let mut l = Lower {
        typer: &mut tc.typer,
        symbols: &tc.symbols,
        ctors: &tc.ctors,
        dtors: &tc.dtors,
        ops: &tc.ops,
        natives: &tc.natives,
        recs,
        rec_params: HashMap::new(),
        local: HashMap::new(),
        lifted: HashMap::new(),
        package: package.to_string(),
        toplevel: toplevel.clone(),
        levels: Vec::new(),
        fresh: 0,
        defs: Vec::new(),
        vals: Vec::new(),
        datas: BTreeSet::new(),
        effects: BTreeSet::new(),
        performed: BTreeSet::new(),
        errors: Vec::new(),
        shows: HashMap::new(),
        written: HashMap::new(),
        atoms: std::collections::HashSet::new(),
        natives_made: std::collections::HashSet::new(),
        curried: None,
        pairs: HashSet::new(),
        boxes_used: false,
        keepers: Vec::new(),
        generics: HashMap::new(),
        frames: Vec::new(),
        learned,
        seen: HashMap::new(),
        as_any: std::collections::HashSet::new(),
        as_desc: std::collections::HashSet::new(),
        families: HashMap::new(),
        in_types: HashMap::new(),
        converted: std::collections::HashSet::new(),
        converted_takes: HashMap::new(),
        showing: Vec::new(),
        telling: None,
        erasing: Vec::new(),
        boxed_resumes: std::collections::HashSet::new(),
        handled_by_entry: None,
        c_exports,
        show_defs: Vec::new(),
        show_int: None,
        releases: false,
        debug,
        own: tc.compiled.as_ref().map(|p| p.name.clone()),
        sources: Vec::new(),
        source_places: HashMap::new(),
        names: Names::default(),
        naming: None,
    };
    l.show_int = show_int.and_then(|u| l.symbol(u));
    l.releases = l.uses_releases(program);
    // the context every program starts in: the builtins, then the primitives
    let mut env = Env { slots: PVec::new(), scope: l.typer.scope(), fields: Vec::new(), effect_vars: Vec::new(), keys: Vec::new(), made: Vec::new(), erased: Vec::new() };
    env.slots.extend(Builtin::ALL.iter().map(|_| Slot::Erased));
    env.slots.extend(Prim::ALL.iter().map(|p| Slot::Prim(*p)));
    // the top-level definitions, and the scope at each level they reach,
    // which is where recursive definitions are; the ones defined inside
    // another are lifted, where they are first used
    let base = env.slots.len();
    l.local = local_free_levels(&l.recs, &owners(program, toplevel.len(), base, &l.recs));
    for (u, (_, uses)) in &mut l.local {
        uses.values.extend(l.learned.wants.get(&Owner::Local(*u)).into_iter().flatten());
        uses.all.extend(l.learned.wants.get(&Owner::Local(*u)).into_iter().flatten());
    }
    l.levels.push(env.clone());
    let mut c = program.clone();
    let mut i = 0;
    // what each is to the types: one left out, since only they use it, is
    // still what it says
    let mut whole = tc.program.clone();
    // (only the top-level definitions' `let`s: what comes after them is the
    // expression's own)
    while let (Core::Let(x, rhs, body), true) = (&*c, i < toplevel.len()) {
        let symbol = l.symbol(toplevel[i]).unwrap_or_else(|| Symbol::idyll(package, x));
        let slot = l.toplevel(&env, &symbol, rhs);
        let told = match whole.as_deref() {
            Some(Core::Let(_, told, rest)) => {
                let told = told.clone();
                whole = Some(rest.clone());
                told
            }
            _ => rhs.clone(),
        };
        env.scope = match &**rhs {
            // (what `prune` left in place of it)
            Core::Type(0) => l.typer.define_unused(&env.scope, toplevel[i], x, &told),
            _ => l.typer.define(&env.scope, x, &told),
        };
        env.slots.push_back(slot);
        l.levels.push(env.clone());
        c = body.clone();
        i += 1;
    }
    // in the order they were named, so that the same program is always the
    // same Cut (a build is known by what it is made of)
    let mut recs: Vec<(usize, RecDef)> = l.recs.clone().into_iter().collect();
    recs.sort_by_key(|(u, _)| *u);
    for (u, d) in recs {
        // one inside another is lifted where it is used, if it is
        if d.local {
            continue;
        }
        // (a type family is nothing at run time, but for what it makes of
        // what is told then: see `Lower::family`)
        if l.levels.iter().find(|e| e.slots.len() == d.lvl).cloned().is_some_and(|at| l.typer.is_type_former(&at.scope, &d.core)) {
            continue;
        }
        let Some(at) = l.levels.iter().find(|e| e.slots.len() == d.lvl).cloned() else {
            l.errors.push(format!("{} is a recursive definition the lowering cannot place", d.name));
            continue;
        };
        let symbol = l.symbol(u).unwrap_or_else(|| Symbol::idyll(package, &d.name));
        let me = l.symbol(u);
        let def = l.def(&symbol, &at, &d.core, me.as_ref());
        l.defs.push(def);
    }
    // the entry: the program's expression, written out as the REPL writes
    // it (see [`show`]), given to `halt`
    let k = l.name("k");
    let shown = match &body_type {
        Some(ty) if !ran_main => {
            let ty = l.typer.eval_type(&env.scope, ty);
            let k_answer = match mark {
                Some(mark) => {
                    let s = l.name("s");
                    let marked = Statement::Prim(
                        CONCAT.into(),
                        prim_args(CONCAT, vec![Producer::Str(mark.to_string()), Producer::Var(s.clone())]),
                        vec![Consumer::Var(k.clone())],
                    );
                    Consumer::MuTilde(Binder { name: s, rep: Rep::Str }, Box::new(marked))
                }
                None => Consumer::Var(k.clone()),
            };
            match answer_debug {
                // already the text its `Debug` instance writes
                true => Some(l.answer_text(k_answer)),
                false => l.show_answer(&env.scope, &ty, k_answer),
            }
        }
        _ => None,
    };
    let (answer, k_entry) = match shown {
        Some((_, shown)) => (Answer::Str, shown),
        None => (Answer::None, Consumer::Var(k.clone())),
    };
    if answer == Answer::Str {
        let shows = std::mem::take(&mut l.show_defs);
        l.defs.extend(shows);
    }
    let entry = Symbol::idyll(package, "#entry");
    // `abort`, which no runtime operation does, given up on in the program's
    // own code: a handler around everything, as Idyll's world does it
    let abort = l.ops.iter().find(|(u, op)| op.name == "abort" && l.symbols.get(u).is_some_and(|(p, _)| p == "Prelude")).map(|(u, _)| *u);
    let aborts = abort.filter(|u| mentions(&c, *u) || l.recs.values().any(|d| mentions(&d.core, *u)) || program_lets_mention(&program, toplevel.len(), *u));
    // When run (marked), what the entry hands on goes through `b`, so that a
    // handler of `exit` can go round it once it is known whether the
    // program exits (see [`Lower::exit_marked`]).
    let exit_mark = mark.map(|_| l.name("b"));
    let k_inner = match &exit_mark {
        Some(b) => Consumer::Var(b.clone()),
        None => k_entry.clone(),
    };
    let body = match aborts {
        Some(abort) => {
            let b = l.name("b");
            let body = l.term(&env, &c, Consumer::Var(b.clone()));
            let rep = l.rep_of(&env, &c);
            l.handled_by_entry = Some(abort);
            l.abort_handler(abort, b, body, rep, k_inner)
        }
        None => l.term(&env, &c, k_inner),
    };
    let body = match exit_mark {
        Some(b) => {
            let rep = l.rep_of(&env, &c);
            l.exit_marked(b, body, rep, k_entry)
        }
        None => body,
    };
    l.defs.push(Def { symbol: entry.clone(), rep_vars: Vec::new(), effect_vars: Vec::new(), params: Vec::new(), conts: vec![k], row: None, body });
    let out = l.declarations(Some(entry), answer);
    // a natural number is held as the number it is (see [`nats`])
    let nat = |succ: bool| -> HashSet<Symbol> {
        l.ctors.iter().filter(|(_, c)| c.nat && (c.fields == 1) == succ).filter_map(|(u, _)| l.symbol(*u)).collect()
    };
    let (zeros, succs) = (nat(false), nat(true));
    let fast: HashMap<Symbol, (usize, nats::Fast)> = fast.iter().filter_map(|(u, f)| Some((l.symbol(*u)?, *f))).collect();
    let out = nats::counted(out, &zeros, &succs, &fast, l.fresh);
    if l.errors.is_empty() {
        Ok(out)
    } else {
        Err(l.errors)
    }
}

/// What takes a value into `x` for `rest`: `μ̃ x. rest`, but where all
/// `rest` does is take `x` apart, and its arms do not name it, the `case`
/// itself. A pair a function gives back is then taken apart where it is
/// made, once the Cut back end has put the function where it is called: its
/// inliner moves a constructor of variables into a `case` it is given to, and
/// into a variable used once only where that is not in a method.
fn taken_apart(x: Binder, rest: Statement) -> Consumer {
    match rest {
        Statement::Cut(Producer::Var(v), Consumer::Case(arms)) if v == x.name && x.rep == Rep::Ptr && !arms.iter().any(|a| names_stmt(&a.body, &x.name)) => {
            Consumer::Case(arms)
        }
        rest => Consumer::MuTilde(x, Box::new(rest)),
    }
}

/// Whether `s` names the variable (or continuation) `x` anywhere. Every
/// name the lowering binds is its own, so any mention is of the one.
fn names_stmt(s: &Statement, x: &str) -> bool {
    match s {
        Statement::Cut(p, c) => names_prod(p, x) || names_cons(c, x),
        Statement::Call(_, ps, cs) | Statement::Prim(_, ps, cs) => ps.iter().any(|p| names_prod(p, x)) || cs.iter().any(|c| names_cons(c, x)),
        Statement::Let(_, p, rest) => names_prod(p, x) || names_stmt(rest, x),
        Statement::Handle(h) => {
            names_stmt(&h.ret.2, x) || names_stmt(&h.body, x) || names_cons(&h.cont, x) || h.clauses.iter().any(|c| names_stmt(&c.body, x))
        }
        Statement::Perform(_, ps, c) => ps.iter().any(|p| names_prod(p, x)) || names_cons(c, x),
        Statement::Error(_) => false,
        Statement::At(_, s) => names_stmt(s, x),
    }
}

fn names_prod(p: &Producer, x: &str) -> bool {
    match p {
        Producer::Var(v) => v == x,
        Producer::Con(_, ps) | Producer::Tuple(ps) | Producer::Array(ps) => ps.iter().any(|p| names_prod(p, x)),
        Producer::Mu(_, s) => names_stmt(s, x),
        Producer::Cocase(ms) => ms.iter().any(|m| names_stmt(&m.body, x)),
        _ => false,
    }
}

fn names_cons(c: &Consumer, x: &str) -> bool {
    match c {
        Consumer::Var(v) => v == x,
        Consumer::Halt => false,
        Consumer::MuTilde(_, s) => names_stmt(s, x),
        Consumer::Case(arms) => arms.iter().any(|a| names_stmt(&a.body, x)),
        Consumer::Method(_, ps, cs) => ps.iter().any(|p| names_prod(p, x)) || cs.iter().any(|c| names_cons(c, x)),
    }
}

/// Whether `c` mentions the constant `u`.
fn mentions(c: &Core, u: usize) -> bool {
    match c {
        Core::Opaque(v, _) => *v == u,
        Core::Pi { grade, in_type, dom, cod, .. } => [grade, in_type, dom, cod].iter().any(|c| mentions(c, u)),
        Core::Lam(_, b) | Core::BoxIntro(b) | Core::Unbox(b) | Core::Once(b) | Core::Runtime(_, b) => mentions(b, u),
        Core::App(a, b)
        | Core::BoxTy(a, b)
        | Core::Let(_, a, b)
        | Core::GradeAdd(a, b)
        | Core::GradeMul(a, b)
        | Core::GradeRange(a, b)
        | Core::Comp(a, b) => mentions(a, u) || mentions(b, u),
        Core::Case(s, alts) => mentions(s, u) || alts.iter().any(|a| mentions(&a.body, u)),
        Core::Row(a, b) => a.iter().chain(b).any(|c| mentions(c, u)),
        Core::Handle(b, r, ops) => mentions(b, u) || mentions(r, u) || ops.iter().any(|o| mentions(&o.body, u)),
        Core::Proj(e, ..) => mentions(e, u),
        Core::Cocase(ms) => ms.iter().any(|m| mentions(&m.body, u)),
        _ => false,
    }
}

/// Whether one of the program's first `n` (top-level) definitions mentions
/// `u`.
fn program_lets_mention(program: &Rc<Core>, n: usize, u: usize) -> bool {
    let mut at = program;
    for _ in 0..n {
        let Core::Let(_, rhs, rest) = &**at else { return false };
        if mentions(rhs, u) {
            return true;
        }
        at = rest;
    }
    false
}

impl Lower<'_> {
    /// `body`, sending its value to `b`, run under a handler for the
    /// prelude's `Abort` that does what Idyll's world does: the message on
    /// standard error, then exit status 1.
    fn abort_handler(&mut self, abort: usize, b: String, body: Statement, rep: Rep, k: Consumer) -> Statement {
        let prelude_op = |l: &Self, name: &str| {
            l.ops.iter().find(|(u, op)| op.name == name && l.symbols.get(u).is_some_and(|(p, _)| p == "Prelude")).map(|(u, op)| (*u, op.effect))
        };
        let (Some((put_err, console)), Some((exit, process))) = (prelude_op(self, "writeError"), prelude_op(self, "exit")) else {
            return body;
        };
        for (op, effect) in [(put_err, console), (exit, process), (abort, self.ops[&abort].effect)] {
            self.performed.insert(op);
            self.effects.insert(effect);
        }
        let (Some(abort_s), Some(put_err_s), Some(exit_s)) = (self.symbol(abort), self.symbol(put_err), self.symbol(exit)) else {
            return body;
        };
        let (message, line, r, kc, u, w) = (self.name("message"), self.name("line"), self.name("r"), self.name("k"), self.name("u"), self.name("u"));
        // A program that puts releases on its thread's release stack
        // (`Std.Thread`'s `bracket`) has them run when it aborts, as a
        // thread's are when it fails: the runtime's `abort` stops it, with
        // the message on standard error and status 1, once they have.
        if self.releases {
            let clause_body = Statement::Prim("abort".into(), vec![Producer::Var(message.clone())], vec![Consumer::Var(kc.clone())]);
            let clause = Clause { op: abort_s, params: vec![Binder { name: message, rep: Rep::Str }], resumption: r, cont: kc, body: clause_body };
            let (x, kr) = (self.name("x"), self.name("k"));
            let ret = (Binder { name: x.clone(), rep }, kr.clone(), Statement::Cut(Producer::Var(x), Consumer::Var(kr)));
            return Statement::Handle(Box::new(Handle { clauses: vec![clause], ret, body_cont: b, body, cont: k }));
        }
        let then_exit = Statement::Perform(
            exit_s,
            vec![Producer::Int(1)],
            Consumer::MuTilde(Binder { name: w.clone(), rep: Rep::Unit }, Box::new(Statement::Cut(Producer::Var(w), Consumer::Var(kc.clone())))),
        );
        let clause_body = Statement::Prim(
            CONCAT.into(),
            prim_args(CONCAT, vec![Producer::Var(message.clone()), Producer::Str("\n".into())]),
            vec![Consumer::MuTilde(
                Binder { name: line.clone(), rep: Rep::Str },
                Box::new(Statement::Perform(
                    put_err_s,
                    vec![Producer::Var(line)],
                    Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(then_exit)),
                )),
            )],
        );
        let clause = Clause { op: abort_s, params: vec![Binder { name: message, rep: Rep::Str }], resumption: r, cont: kc, body: clause_body };
        let (x, kr) = (self.name("x"), self.name("k"));
        let ret = (Binder { name: x.clone(), rep }, kr.clone(), Statement::Cut(Producer::Var(x), Consumer::Var(kr)));
        Statement::Handle(Box::new(Handle { clauses: vec![clause], ret, body_cont: b, body, cont: k }))
    }

    /// `body`, sending its value to `b`, run so that an `exit` of the
    /// program's own -- one it performs, or `abort`'s or a goal's -- first
    /// writes [`EXIT_MARK`] on standard output. Whoever runs it can then tell
    /// a program that exits from one its runtime stops: the runtimes say
    /// both bare on standard error, with status 1. A program that never exits
    /// gets no handler: `b` is bound around `body`, as `μb. body`.
    fn exit_marked(&mut self, b: String, body: Statement, rep: Rep, k: Consumer) -> Statement {
        let prelude_op = |l: &Self, name: &str| {
            l.ops.iter().find(|(u, op)| op.name == name && l.symbols.get(u).is_some_and(|(p, _)| p == "Prelude")).map(|(u, op)| (*u, op.effect))
        };
        let unhandled = |b: String, body: Statement, k: Consumer| Statement::Cut(Producer::Mu(b, Box::new(body)), k);
        let (Some((exit, process)), Some((put_str, console))) = (prelude_op(self, "exit"), prelude_op(self, "writeOutput")) else {
            return unhandled(b, body, k);
        };
        if !self.performed.contains(&exit) {
            return unhandled(b, body, k);
        }
        let (Some(exit_s), Some(put_str_s)) = (self.symbol(exit), self.symbol(put_str)) else {
            return unhandled(b, body, k);
        };
        self.performed.insert(put_str);
        self.effects.insert(console);
        self.effects.insert(process);
        let (code, r, kc, u, w) = (self.name("code"), self.name("r"), self.name("k"), self.name("u"), self.name("u"));
        let then_exit = Statement::Perform(
            exit_s.clone(),
            vec![Producer::Var(code.clone())],
            Consumer::MuTilde(Binder { name: w.clone(), rep: Rep::Unit }, Box::new(Statement::Cut(Producer::Var(w), Consumer::Var(kc.clone())))),
        );
        let clause_body = Statement::Perform(
            put_str_s,
            vec![Producer::Str(EXIT_MARK.to_string())],
            Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(then_exit)),
        );
        let clause = Clause { op: exit_s, params: vec![Binder { name: code, rep: Rep::I64 }], resumption: r, cont: kc, body: clause_body };
        let (x, kr) = (self.name("x"), self.name("k"));
        let ret = (Binder { name: x.clone(), rep }, kr.clone(), Statement::Cut(Producer::Var(x), Consumer::Var(kr)));
        Statement::Handle(Box::new(Handle { clauses: vec![clause], ret, body_cont: b, body, cont: k }))
    }

    /// A goal, `?name`, reached: the program stops, as one that gives up
    /// does (see [`Lower::abort_handler`]): it says so on standard error,
    /// and exits with status 1.
    fn goal_reached(&mut self, name: &str) -> Statement {
        let said = format!("reached the goal ?{name}");
        let prelude_op = |l: &Self, op: &str| {
            l.ops.iter().find(|(u, o)| o.name == op && l.symbols.get(u).is_some_and(|(p, _)| p == "Prelude")).map(|(u, o)| (*u, o.effect))
        };
        let (Some((put_err, console)), Some((exit, process))) = (prelude_op(self, "writeError"), prelude_op(self, "exit")) else {
            return Statement::Error(said);
        };
        for (op, effect) in [(put_err, console), (exit, process)] {
            self.performed.insert(op);
            self.effects.insert(effect);
        }
        let (Some(put_err_s), Some(exit_s)) = (self.symbol(put_err), self.symbol(exit)) else {
            return Statement::Error(said);
        };
        let (u, w) = (self.name("u"), self.name("u"));
        let then_exit = Statement::Perform(
            exit_s,
            vec![Producer::Int(1)],
            Consumer::MuTilde(Binder { name: w, rep: Rep::Unit }, Box::new(Statement::Error(said.clone()))),
        );
        Statement::Perform(
            put_err_s,
            vec![Producer::Str(format!("{said}\n"))],
            Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(then_exit)),
        )
    }

    fn name(&mut self, hint: &str) -> String {
        self.fresh += 1;
        let clean: String = hint.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let clean = if clean.starts_with(|c: char| c.is_ascii_alphabetic()) { clean } else { format!("v{clean}") };
        format!("{clean}_{}", self.fresh)
    }

    fn symbol(&self, u: usize) -> Option<Symbol> {
        self.symbols.get(&u).map(|(p, path)| Symbol::idyll(p, path))
    }

    /// A variable for a value that is held as `told` says, or, where nothing
    /// told how one of its type is, as `any`: what binds it, and its slot,
    /// which says the same. The one place that takes what is not told for
    /// `any`.
    fn holding(&mut self, hint: &str, told: Option<Rep>) -> (Binder, Slot) {
        let name = self.name(hint);
        let rep = told.unwrap_or(Rep::Any);
        (Binder { name: name.clone(), rep: rep.clone() }, Slot::Var(name, rep))
    }

    /// A representation the typer gave, in terms of `env`'s variables: how
    /// a value is wherever nothing says it is `any`. `None` if nothing here
    /// says what it is: whoever asks refuses the program, or holds the
    /// value as `any` and says so (see [`Self::holding`]).
    fn settled(&self, env: &Env, r: typer::Rep) -> Option<Rep> {
        Some(match r {
            typer::Rep::I64 => Rep::I64,
            typer::Rep::Word(w) => Rep::Word(w),
            typer::Rep::F64 => Rep::F64,
            typer::Rep::F32 => Rep::F32,
            typer::Rep::Bool => Rep::Bool,
            typer::Rep::Unit | typer::Rep::Erased => Rep::Unit,
            typer::Rep::Str => Rep::Str,
            typer::Rep::Char => Rep::Char,
            typer::Rep::Ptr => Rep::Ptr,
            typer::Rep::Any => Rep::Any,
            typer::Rep::Desc => Rep::Desc,
            typer::Rep::Var(lvl) => match env.slots.get(lvl) {
                Some(Slot::TypeVar(Some(_), a)) => Rep::Var(a.clone()),
                _ => return None,
            },
            typer::Rep::Field(lvl, i) => match env.fields.iter().find(|f| f.0 == lvl && f.1 == i) {
                Some((_, _, Some(_), a)) => Rep::Var(a.clone()),
                _ => Rep::Var(self.key(env, r)?.1),
            },
            typer::Rep::Of(_) | typer::Rep::Stuck(_) => Rep::Var(self.key(env, r)?.1),
            typer::Rep::Computed => return None,
        })
    }

    /// `env`, in an alternative's `scope`, which knows more of its variables:
    /// what is told of a type is told of it under the name it has there.
    fn knowing(&self, env: &Env, scope: Scope) -> Env {
        let mut keys = env.keys.clone();
        for (r, d, a) in &env.keys {
            let here = self.typer.again(&scope, *r);
            if matches!(here, typer::Rep::Of(_) | typer::Rep::Stuck(_)) && !keys.iter().any(|k| k.0 == here) {
                keys.push((here, d.clone(), a.clone()));
            }
        }
        Env { scope, keys, ..env.clone() }
    }

    /// The descriptor and representation variables of what a family makes of
    /// some types, `f a`, of a type that computes, `Of b`, or of one a record
    /// holds, where they have been worked out: given with a parameter, or to
    /// a `def` made for what needs them (see [`Self::opened`]).
    fn key(&self, env: &Env, r: typer::Rep) -> Option<(String, String)> {
        env.keys.iter().find(|k| k.0 == r).map(|(_, d, a)| (d.clone(), a.clone()))
    }

    /// Whether a descriptor of `r` can be had here: whether what tells it is
    /// there as the program runs.
    fn tellable(&mut self, env: &Env, r: typer::Rep) -> bool {
        let tells = |slot: Option<&Slot>| match (r, slot) {
            (typer::Rep::Var(_), Some(Slot::TypeVar(Some(_), _) | Slot::Var(_, Rep::Desc))) => true,
            (typer::Rep::Of(_), Some(Slot::TypeVar(Some(_), _) | Slot::Family(..) | Slot::Var(..))) => true,
            (typer::Rep::Field(..), Some(Slot::Var(..))) => true,
            (typer::Rep::Stuck(_), Some(Slot::Erased | Slot::TypeVar(None, _) | Slot::Resume(_) | Slot::Missing(_))) => false,
            (typer::Rep::Stuck(_), Some(_)) => true,
            _ => false,
        };
        let told = self.typer.told_by(r);
        if told.is_empty() {
            return false;
        }
        let (mut all, mut missing) = (true, Vec::new());
        for l in told {
            let slot = env.slots.get(l);
            if let Some(Slot::Missing(owner)) = slot {
                missing.push((owner.clone(), l));
            } else if !tells(slot) {
                all = false;
            }
        }
        // (there where this was made a `def` of its own, and wanted after
        // all)
        if all {
            missing.iter().for_each(|(owner, l)| self.want(owner, *l));
        }
        all && missing.is_empty()
    }

    /// Something that a `def` made of part of another was not given is
    /// needed in it.
    fn want(&mut self, owner: &Owner, lvl: usize) {
        if self.learned.wants.entry(owner.clone()).or_default().insert(lvl) {
            self.learned.again = true;
        }
    }

    /// Whether how a value of `r` is held has to be worked out, here, and
    /// can be: then what needs it is made a `def` that is given it (see
    /// [`Self::opened`]). It is worked out there and no sooner, as what tells
    /// it may be anything: `Of (10 / n == 5)`, where `n` is not `0` only
    /// here.
    fn opens(&mut self, env: &Env, r: typer::Rep) -> bool {
        matches!(r, typer::Rep::Of(_) | typer::Rep::Stuck(_) | typer::Rep::Field(..) | typer::Rep::Var(_))
            && self.settled(env, r).is_none()
            && self.tellable(env, r)
    }

    /// What lowering `c` itself, and not what is in it, needs to have worked
    /// out first.
    fn needs(&mut self, env: &Env, c: &Rc<Core>, any: bool) -> Option<typer::Rep> {
        let of = |this: &mut Self, c: &Rc<Core>| this.typer.rep_of(&env.scope, c);
        let mut inner = c;
        while let (Core::Runtime(note, e), None) = (&**inner, lambda(inner)) {
            if matches!(note, Note::Erased | Note::Goal(_) | Note::Forced) || matches!(note, Note::Binds { .. } if matches!(**e, Core::Unbox(_))) {
                break;
            }
            inner = e;
        }
        let r = match &**inner {
            Core::Let(_, rhs, _) => of(self, rhs),
            Core::Unbox(_) => of(self, inner),
            Core::Runtime(Note::Binds { .. }, e) if matches!(**e, Core::Unbox(_)) => of(self, inner),
            Core::BoxIntro(e) => of(self, e),
            Core::Handle(_, ret, _) => {
                let given = lambda(ret).and_then(|(_, _, ty, _)| ty);
                let r = given.map_or(typer::Rep::Computed, |ty| self.typer.rep_of_type(&env.scope, &ty));
                if any && !self.opens(env, r) { of(self, inner) } else { r }
            }
            Core::App(..) | Core::Opaque(..) => return self.captured(env, inner),
            _ => {
                let (_, _, ty, _) = lambda(inner)?;
                let ty = ty?;
                if self.typer.type_binder(&env.scope, &ty).is_some() {
                    return None;
                }
                self.typer.rep_of_type(&env.scope, &ty)
            }
        };
        self.opens(env, r).then_some(r)
    }

    /// What `c` needs, a recursive definition inside another or a call of one:
    /// that takes what it uses of where it was defined at what its type says,
    /// `'a` for an `x : a`, which where only `a`'s descriptor is nothing here
    /// is. (What is of a type that computes it takes as `any`.)
    fn captured(&mut self, env: &Env, c: &Rc<Core>) -> Option<typer::Rep> {
        let Core::Opaque(u, _) = &*applied_to(c).0 else { return None };
        let uses = self.local.get(u)?.1.values.clone();
        uses.into_iter().filter(|l| matches!(env.slots.get(*l), Some(Slot::Var(_, rep)) if *rep != Rep::Desc)).find_map(|l| {
            let ty = self.typer.var_type(&env.scope, l);
            let r = self.typer.rep(&env.scope, &ty);
            (matches!(r, typer::Rep::Var(_) | typer::Rep::Of(_) | typer::Rep::Field(..)) && self.opens(env, r)).then_some(r)
        })
    }

    /// The descriptor of the type `Of b` that `at` is, worked out from what
    /// `b` is as the family's definition says, with what that takes `bound`.
    fn describe(&mut self, env: &Env, at: u32, bound: &mut Bound) -> Producer {
        let ty = self.typer.stuck_type(at, env.slots.len());
        let j = self.name("j");
        self.as_desc.insert(j.clone());
        let s = self.described(env, &ty, Consumer::Var(j.clone()));
        let d = self.name("d");
        bound.push((d.clone(), Rep::Desc, Producer::Mu(j, Box::new(s))));
        Producer::Var(d)
    }

    /// `k` given the descriptor of the type `c`: the alternatives of a
    /// `case` are each looked at in turn, as the program's own are.
    fn described(&mut self, env: &Env, c: &Rc<Core>, k: Consumer) -> Statement {
        let mut c = c;
        while let Core::Runtime(_, inner) = &**c {
            c = inner;
        }
        if let Core::Case(scrutinee, alts) = &**c {
            return self.case(env, c, scrutinee, alts, k);
        }
        // (a family over values, as a record holds one: what it makes of any)
        let r = match self.typer.rep_of_type(&env.scope, c) {
            typer::Rep::Computed => self.typer.rep_of_former(&env.scope, c).0,
            r => r,
        };
        if let (typer::Rep::Stuck(at), None) = (r, self.key(env, r)) {
            let ty = self.typer.stuck_type(at, env.slots.len());
            let (head, args) = applied_to(&ty);
            // (a `case` that gives a family, `(case b of ..) a`: of what
            // each alternative gives)
            if let Core::Case(scrutinee, alts) = &*head {
                let alts = alts.iter().map(|alt| {
                    let n = alt.vars.len();
                    let body = args.iter().fold(alt.body.clone(), |f, a| Rc::new(Core::App(f, shifted(a, n))));
                    idyllic_typecheck::core::CaseAlt { body, ..alt.clone() }
                });
                let whole = Rc::new(Core::Case(scrutinee.clone(), Rc::new(alts.collect())));
                return self.described(env, &whole, k);
            }
            if let Core::Opaque(u, _) = &*head {
                if let Some((symbol, params)) = self.family(*u).filter(|f| f.1.len() == args.len()) {
                    return self.arguments(env, &params, &args, &[], Box::new(move |_, ps| Statement::Call(symbol, ps, vec![k])));
                }
            }
        }
        let ty = self.typer.text(&env.scope, c);
        let outer = self.telling.replace(ty);
        let mut bound = Vec::new();
        // (one no step of this could make anything else of is told by
        // nothing: not asked of itself again)
        let d = match (r, self.key(env, r)) {
            (_, Some((d, _))) => Producer::Var(d),
            (typer::Rep::Stuck(_) | typer::Rep::Computed, None) => self.untold(),
            _ => self.descriptor_of(env, r, &mut bound),
        };
        self.telling = outer;
        binding(bound, Statement::Cut(d, k))
    }

    /// The `def` that gives how a value of a type that the family `u` makes
    /// is represented, given what the family is, and its parameters.
    fn family(&mut self, u: usize) -> Option<(Symbol, Rc<Vec<Param>>)> {
        if let Some(known) = self.families.get(&u) {
            return known.clone();
        }
        let made = self.typer.family(u).zip(self.symbol(u)).map(|(c, symbol)| {
            let env = self.levels[0].clone();
            (c.clone(), env.clone(), symbol.child("#rep"), Rc::new(self.params_of(&env, &c, None)))
        });
        // (known before its body is lowered, which may call it)
        self.families.insert(u, made.as_ref().map(|(_, _, symbol, params)| (symbol.clone(), params.clone())));
        let (c, env, symbol, params) = made?;
        let outer = std::mem::take(&mut self.frames);
        let (mut env, mut c) = (env, c);
        let (mut binders, mut rep_vars) = (Vec::new(), Vec::new());
        while let Some((x, grade, ty, body)) = lambda(&c) {
            self.bind_param(&mut env, &x, grade, ty.as_ref(), &mut binders, &mut rep_vars);
            c = body;
        }
        self.frames.push(symbol.clone());
        let k = self.name("k");
        self.as_desc.insert(k.clone());
        let body = self.described(&env, &c, Consumer::Var(k.clone()));
        self.frames = outer;
        self.defs.push(Def { symbol: symbol.clone(), rep_vars, effect_vars: Vec::new(), params: binders, conts: vec![k], row: Some(EffectRow::default()), body });
        Some((symbol, params))
    }

    /// The representation of a term's value, which has to be known: where it
    /// is not, the program is refused.
    fn rep_of(&mut self, env: &Env, c: &Rc<Core>) -> Rep {
        let r = self.typer.rep_of(&env.scope, c);
        match self.settled(env, r) {
            Some(rep) => rep,
            None => {
                let ty = self.typer.type_text(&env.scope, c);
                self.refuse(env, &ty, r);
                Rep::Any
            }
        }
    }

    /// Refuse a program that does more with a value of type `ty` than is
    /// lowered, `ty` being a type that computes: `Of b`, an `Int` or a
    /// `String`, is an `i64` or a `str`. Where it is only that the `b` is
    /// erased, it says to take it as an argument that is not.
    fn refuse(&mut self, env: &Env, ty: &str, r: typer::Rep) {
        let told = match r {
            typer::Rep::Stuck(_) => self.typer.told_by(r),
            _ => Vec::new(),
        };
        let erased = told.into_iter().find(|l| matches!(env.slots.get(*l), Some(Slot::Erased)));
        let instead = erased.map_or(String::new(), |l| {
            let (x, is) = (self.typer.name_of(&env.scope, l), self.typer.var_type(&env.scope, l));
            let is = self.typer.value_text(&env.scope, &is);
            match env.made.iter().find(|m| m.0 == l) {
                Some((_, made)) => {
                    format!(", `{x}` being erased by `{made}` (give `{made}` one that is there when the program runs, `({x} : {is}) ->` after its implicit ones)")
                }
                None if env.erased.contains(&l) => {
                    let has = format!("(`{{{x} : [] {is}}} ->`");
                    match self.erasing.iter().rev().find(|e| e.0 <= l && e.1 == x) {
                        Some((_, _, to, name)) if name != "_" => {
                            format!(", `{x}` being erased in what `{to}` is given for its `{name}` {has} in the type of that `{name}` has it there when the program runs)")
                        }
                        Some((_, _, to, _)) => {
                            format!(", `{x}` being erased in a function that `{to}` is given {has} in the type `{to}` has for it has it there when the program runs)")
                        }
                        None => format!(", `{x}` being erased in a function made there {has} in its type has it there when the program runs)"),
                    }
                }
                None => format!(", `{x}` being erased (`{{{x} : [] {is}}} ->` has it there when the program runs, and leaves what calls this as it is; so does `({x} : {is}) ->`, where it is written out already)"),
            }
        });
        self.not_lowered(&format!("a value of type {ty} is used where what that type computes to, and so how the value is represented, is not known{instead}"));
    }

    /// Refuse the program for `what`, said once, with the `def` it is in.
    fn not_lowered(&mut self, what: &str) {
        // (the function as the program has it, and not a part made a `def`)
        let at = self.frames.last().map_or(String::new(), |f| {
            let mut f = f.clone();
            while f.path.len() > 1 && f.path.last().is_some_and(|s| s.starts_with('#') && s != "#entry") {
                f.path.pop();
            }
            if f.path.iter().all(|s| s.starts_with('#')) { String::new() } else { format!("in {f}, ") }
        });
        let said = format!("{at}{what}: this is not lowered yet");
        if !self.errors.contains(&said) {
            self.errors.push(said);
        }
    }

    /// A top-level definition: a `def` for a function, a `val` otherwise.
    fn toplevel(&mut self, env: &Env, symbol: &Symbol, rhs: &Rc<Core>) -> Slot {
        // a type, a row or a type family is nothing at run time
        if self.typer.is_type_former(&env.scope, rhs) {
            return Slot::Erased;
        }
        if lambda(rhs).is_some() {
            let params = Rc::new(self.params_of(env, rhs, Some(symbol)));
            let def = self.def(symbol, env, rhs, Some(symbol));
            self.defs.push(def);
            Slot::Def(symbol.clone(), params)
        } else {
            let rep = self.rep_of(env, rhs);
            // one that may abort gives up where it is, as the program does:
            // it runs before the entry, outside the entry's handler
            let body = match self.may_abort(env, rhs) {
                Some(abort) => {
                    let b = self.name("b");
                    let body = self.term(env, rhs, Consumer::Var(b.clone()));
                    self.abort_handler(abort, b, body, rep.clone(), Consumer::Halt)
                }
                None => self.term(env, rhs, Consumer::Halt),
            };
            self.vals.push(Val { symbol: symbol.clone(), rep, body });
            Slot::Val(symbol.clone())
        }
    }

    /// Whether the program may put a release on a thread's release stack:
    /// whether one of its definitions mentions `threadDefer`.
    fn uses_releases(&self, program: &Core) -> bool {
        let Some(u) = self.natives.iter().find(|(_, n)| n.native == Native::ThreadDefer).map(|(u, _)| *u) else { return false };
        mentions(program, u) || self.recs.values().any(|d| mentions(&d.core, u))
    }

    /// The prelude's `abort`, if computing `c` may perform it.
    fn may_abort(&mut self, env: &Env, c: &Rc<Core>) -> Option<usize> {
        let (effects, _) = self.typer.performs(&env.scope, c)?;
        let prelude = |u: &usize| self.symbols.get(u).is_some_and(|(p, _)| p == "Prelude");
        let (abort, op) = self.ops.iter().find(|(u, op)| op.name == "abort" && prelude(u))?;
        effects.contains(&op.effect).then_some(*abort)
    }

    /// What each of a function's leading lambdas binds, in `env`: of the
    /// `def` `me`, if it is one, whose functions it gives two values at once
    /// are [`Param::Pair`]s.
    fn params_of(&mut self, env: &Env, c: &Rc<Core>, me: Option<&Symbol>) -> Vec<Param> {
        let whole = c.clone();
        let mut env = env.clone();
        let mut out = Vec::new();
        let mut c = c.clone();
        while let Some((x, grade, ty, body)) = lambda(&c) {
            let (mut params, mut rep_vars) = (Vec::new(), Vec::new());
            let (lvl, keys) = (env.slots.len(), env.keys.len());
            self.bind_param(&mut env, &x, grade, ty.as_ref(), &mut params, &mut rep_vars);
            let fields: Vec<usize> = env.fields.iter().filter(|f| f.0 == lvl).map(|f| f.1).collect();
            out.push(match (params.first(), rep_vars.is_empty()) {
                _ if matches!(env.slots.last(), Some(Slot::Family(..))) => Param::Family,
                _ if env.keys.len() > keys => Param::Keyed,
                // (so is one that is `any` whatever it is of: see `Typer::rep`)
                _ if matches!(env.slots.last(), Some(Slot::Var(..))) && params.first().is_some_and(|b| b.rep == Rep::Any) => Param::Held,
                (Some(b), _) if !fields.is_empty() => {
                    let ty = self.typer.var_type(&env.scope, lvl);
                    let ctor = self.typer.record_type_fields(&ty).map_or(0, |(c, _)| c);
                    Param::Dict(b.rep.clone(), ctor, fields)
                }
                (Some(_), false) => Param::Desc,
                (Some(b), true) => Param::Value(b.rep.clone()),
                (None, _) => Param::Skip,
            });
            c = body;
        }
        if let Some(me) = me {
            for p in self.pair_params(&env, &whole, me) {
                out[p] = Param::Pair;
            }
        }
        out
    }

    /// Which of the leading lambdas of `c`, the `def` `me` (bound, in
    /// `env`), bind a function that it only ever gives two values at once,
    /// `f x y`, or passes on in the same place when it calls itself: those
    /// it is given as an object with one method, `apply2`, that takes both.
    /// So a loop's step, `forRange lo hi (\i st -> ..) st`, is no closure
    /// that makes another each time it is called.
    fn pair_params(&self, env: &Env, c: &Rc<Core>, me: &Symbol) -> Vec<usize> {
        let mut lambdas = 0;
        let mut body = c.clone();
        while let Some((_, _, _, b)) = lambda(&body) {
            lambdas += 1;
            body = b;
        }
        let Some(base) = env.slots.len().checked_sub(lambdas) else { return Vec::new() };
        let mut out = Vec::new();
        for p in 0..lambdas {
            if !matches!(env.slots.get(base + p), Some(Slot::Var(_, Rep::Ptr))) {
                continue;
            }
            let ty = self.typer.var_type(&env.scope, base + p);
            if !self.typer.takes_values(&env.scope, &ty, 2) {
                continue;
            }
            let f = lambdas - 1 - p;
            if self.only_paired(&body, 0, f, (p, lambdas, me)) {
                out.push(p);
            }
        }
        out
    }

    /// Whether `c`, `depth` binders inside the `def` `me`'s body, gives the
    /// variable `f` (its index there) two values wherever it names it, but
    /// where it passes it on to `me` as its parameter `at`, of `n`.
    fn only_paired(&self, c: &Rc<Core>, depth: usize, f: usize, (at, n, me): (usize, usize, &Symbol)) -> bool {
        let go = |c: &Rc<Core>, d: usize| self.only_paired(c, d, f, (at, n, me));
        let is_f = |c: &Rc<Core>| matches!(&**c, Core::Var(i, _) if *i == f + depth);
        match &**c {
            Core::App(..) => {
                let (head, args) = applied_to(c);
                if is_f(&head) {
                    return args.len() == 2 && args.iter().all(|a| !matches!(&**a, Core::Runtime(Note::Erased, _)) && go(a, depth));
                }
                if matches!(&*head, Core::Opaque(u, _) if self.symbol(*u).as_ref() == Some(me)) && args.len() >= n {
                    return args.iter().enumerate().all(|(j, a)| (j == at && is_f(a)) || go(a, depth));
                }
                go(&head, depth) && args.iter().all(|a| go(a, depth))
            }
            Core::Var(..) => !is_f(c),
            Core::Lam(_, b) => go(b, depth + 1),
            Core::Let(_, e, b) => go(e, depth) && go(b, depth + 1),
            Core::Case(scrutinee, alts) => go(scrutinee, depth) && alts.iter().all(|a| go(&a.body, depth + a.vars.len())),
            Core::Handle(b, r, ops) => go(b, depth) && go(r, depth) && ops.iter().all(|o| go(&o.body, depth)),
            Core::Runtime(_, e) | Core::BoxIntro(e) | Core::Unbox(e) | Core::Proj(e, ..) => go(e, depth),
            Core::Cocase(ms) => ms.iter().all(|m| go(&m.body, depth)),
            // (a type mentions no value that is run)
            _ => true,
        }
    }

    /// A recursive definition's parameters, in the scope it is defined in.
    fn rec_params(&mut self, u: usize) -> Option<Rc<Vec<Param>>> {
        if let Some(p) = self.rec_params.get(&u) {
            return Some(p.clone());
        }
        let d = self.recs.get(&u)?.clone();
        let at = self.levels.iter().find(|e| e.slots.len() == d.lvl)?.clone();
        let me = self.symbol(u);
        let params = Rc::new(self.params_of(&at, &d.core, me.as_ref()));
        self.rec_params.insert(u, params.clone());
        Some(params)
    }

    /// A recursive definition inside another, as a `def` of its own: lifted
    /// the first time it is used, from `env`, the scope of the use.  Cut has
    /// no local recursion: a closure that holds itself is a cycle reference
    /// counting cannot free.  So the variables of the enclosing definition
    /// that it uses (which a use sees at the same levels as the definition
    /// did) become its first parameters: a value as a value, a type as its
    /// descriptor.  The `def` is named under the top-level definition it
    /// was in (`Main/sumTo.go`).
    fn lift(&mut self, u: usize, env: &Env) -> Option<(Symbol, Rc<Vec<Param>>, Vec<usize>)> {
        let d = self.recs.get(&u)?.clone();
        // what is known at every use: here too
        let here = env.scope.known_before(d.lvl, self.typer);
        if let Some((all, by)) = self.seen.get_mut(&u) {
            *all = all.both(&here);
            if all != by {
                self.learned.known.insert(u, all.clone());
                self.learned.again = true;
            }
        }
        if let Some(done) = self.lifted.get(&u) {
            return Some(done.clone());
        }
        let known = self.learned.known.get(&u).map_or_else(|| here.clone(), |k| k.both(&here));
        self.seen.insert(u, (known.clone(), known.clone()));
        let (top, uses) = self.local.get(&u)?.clone();
        let Some(base) = self.levels.iter().find(|e| e.slots.len() == top).cloned() else {
            self.errors.push(format!("{} is defined where the lowering cannot place it", d.name));
            return None;
        };
        if env.slots.len() < d.lvl {
            self.errors.push(format!("{} is used outside where it is defined", d.name));
            return None;
        }
        let scope = env.scope.prefix_knowing(d.lvl, &known, self.typer);
        let uses = self.told(&scope, uses, d.lvl);
        // where it was defined, with only what it uses of it
        let mut at = Env { slots: base.slots.clone(), scope, fields: base.fields.clone(), effect_vars: Vec::new(), keys: Vec::new(), made: env.made.iter().filter(|m| m.0 < d.lvl).cloned().collect(), erased: env.erased.iter().filter(|l| **l < d.lvl).copied().collect() };
        let (mut binders, mut rep_vars, mut params, mut captured) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for lvl in top..d.lvl {
            let used = match &env.slots[lvl] {
                Slot::Var(_, rep) if *rep != Rep::Desc => uses.values.contains(&lvl),
                // (one only its types mention is not there either, till
                // something asks for it)
                Slot::Missing(owner) => {
                    if uses.values.contains(&lvl) {
                        let owner = owner.clone();
                        self.want(&owner, lvl);
                    }
                    false
                }
                _ => uses.all.contains(&lvl),
            };
            let slot = match &env.slots[lvl] {
                Slot::Var(..) | Slot::TypeVar(Some(_), _) | Slot::Family(..) | Slot::Missing(_) if !used => Slot::Missing(Owner::Local(u)),
                // a type, only its descriptor there
                Slot::Var(x, Rep::Desc) | Slot::TypeVar(Some(_), x) => {
                    let hint = hint(x);
                    let (dv, av) = (self.name(&format!("d_{hint}")), self.name(&hint));
                    binders.push(Binder { name: dv.clone(), rep: Rep::Desc });
                    rep_vars.push((av.clone(), dv.clone()));
                    params.push(Param::Desc);
                    captured.push(lvl);
                    Slot::TypeVar(Some(dv), av)
                }
                // (how it is passed is by its type where this was defined:
                // a use may know more, or hold it otherwise)
                Slot::Var(x, _) => {
                    let ty = self.typer.var_type(&at.scope, lvl);
                    let r = self.typer.rep(&at.scope, &ty);
                    let keyed = matches!(r, typer::Rep::Of(_)) && self.bind_key(&mut at, r, &mut binders, &mut rep_vars);
                    let told = self.settled(&at, r);
                    let (binder, slot) = self.holding(&hint(x), told);
                    self.name_binder(&binder, &hint(x), &at.scope, lvl);
                    if self.pairs.contains(x) {
                        self.pairs.insert(binder.name.clone());
                    }
                    let rep = binder.rep.clone();
                    binders.push(binder);
                    // a record with fields that are types: their descriptors too
                    match self.typer.record_type_fields(&ty) {
                        Some((ctor, fields)) if !fields.is_empty() => {
                            for (i, name) in &fields {
                                let of = format!("{}_{name}", hint(x));
                                let (dv, av) = (self.name(&format!("d_{of}")), self.name(&of));
                                binders.push(Binder { name: dv.clone(), rep: Rep::Desc });
                                rep_vars.push((av.clone(), dv.clone()));
                                at.fields.push((lvl, *i, Some(dv), av));
                            }
                            params.push(Param::Dict(rep, ctor, fields.iter().map(|f| f.0).collect()));
                        }
                        _ if keyed => params.push(Param::Keyed),
                        _ if rep == Rep::Any => params.push(Param::Held),
                        _ => params.push(Param::Value(rep)),
                    }
                    captured.push(lvl);
                    slot
                }
                Slot::Family(d, _) => {
                    let (dv, wv) = (self.name(&hint(d)), self.name("which"));
                    binders.push(Binder { name: dv.clone(), rep: Rep::Desc });
                    binders.push(Binder { name: wv.clone(), rep: Rep::I64 });
                    params.push(Param::Family);
                    captured.push(lvl);
                    Slot::Family(dv, wv)
                }
                Slot::Resume(_) if uses.values.contains(&lvl) => {
                    self.errors.push(format!("{} uses a handler's resumption, which is not lowered yet", d.name));
                    Slot::Erased
                }
                _ => Slot::Erased,
            };
            at.slots.push_back(slot);
        }
        let enclosing = match self.levels.iter().position(|e| e.slots.len() == top).and_then(|i| self.toplevel.get(i)) {
            Some(t) => self.symbol(*t).unwrap_or_else(|| Symbol::idyll(&self.package, "#entry")),
            None => Symbol::idyll(&self.package, "#entry"),
        };
        let mut symbol = enclosing.child(&d.name);
        let mut n = 1;
        while self.lifted.values().any(|(s, ..)| *s == symbol) || self.defs.iter().any(|def| def.symbol == symbol) {
            n += 1;
            symbol = enclosing.child(&format!("{}#{n}", d.name));
        }
        params.extend(self.params_of(&at, &d.core, None));
        let params = Rc::new(params);
        // known before its body is lowered, which may call it
        self.lifted.insert(u, (symbol.clone(), params.clone(), captured.clone()));
        // the enclosing definition's effect variables, which its body may
        // perform through as the enclosing one does
        for lvl in top..d.lvl {
            if let Some((e, many)) = self.typer.effect_var(&env.scope, lvl) {
                at.effect_vars.push((lvl, self.name(&e), if many { Kind::ManyEffect } else { Kind::Effect }));
            }
        }
        let def = self.def_after(&symbol, &at, &d.core, binders, rep_vars, None);
        self.defs.push(def);
        Some((symbol, params, captured))
    }

    /// `uses`, of the variables of `s` before `lvl`, and what tells how each
    /// value among them is represented: its type's descriptor, or the record
    /// one comes with.
    fn told(&mut self, s: &Scope, mut uses: Uses, lvl: usize) -> Uses {
        for l in uses.values.clone() {
            if l >= lvl || l >= s.len() {
                continue;
            }
            let ty = self.typer.var_type(s, l);
            let r = self.typer.rep(s, &ty);
            for by in self.typer.told_by(r) {
                uses.all.insert(by);
                if matches!(r, typer::Rep::Field(..) | typer::Rep::Stuck(_)) {
                    uses.values.insert(by);
                }
            }
        }
        uses
    }

    /// A function as a `def`: its leading lambdas are its parameters.  It
    /// declares the effect variables `env` has, and its own.
    fn def(&mut self, symbol: &Symbol, env: &Env, c: &Rc<Core>, me: Option<&Symbol>) -> Def {
        self.def_after(symbol, env, c, Vec::new(), Vec::new(), me)
    }

    /// The same, after the parameters `params`, with the representation
    /// variables they bind, which `env` has already: what a lifted one is
    /// given of where it was.
    fn def_after(
        &mut self,
        symbol: &Symbol,
        env: &Env,
        c: &Rc<Core>,
        mut params: Vec<Binder>,
        mut rep_vars: Vec<(String, String)>,
        me: Option<&Symbol>,
    ) -> Def {
        let whole = c.clone();
        let mut env = env.clone();
        let mut c = c.clone();
        while let Some((x, grade, ty, body)) = lambda(&c) {
            // an effect variable: declared, `<e: Effect>`, and erased
            if let Some(many) = ty.as_ref().and_then(|t| self.typer.effect_binder_kind(&env.scope, t)) {
                env.effect_vars.push((env.scope.len(), self.name(&x), if many { Kind::ManyEffect } else { Kind::Effect }));
            }
            self.bind_param(&mut env, &x, grade, ty.as_ref(), &mut params, &mut rep_vars);
            c = body;
        }
        // (the functions given two values at once, as objects that take both)
        if let Some(me) = me {
            let base = env.slots.len() - lambda_count(&whole);
            for p in self.pair_params(&env, &whole, me) {
                if let Some(Slot::Var(v, _)) = env.slots.get(base + p) {
                    self.pairs.insert(v.clone());
                }
            }
        }
        self.finished(symbol, &env, &c, params, rep_vars)
    }

    /// The `def` of `body`, in `env`, whose parameters are `params`.
    fn finished(&mut self, symbol: &Symbol, env: &Env, body: &Rc<Core>, params: Vec<Binder>, rep_vars: Vec<(String, String)>) -> Def {
        self.finished_for(symbol, env, body, params, rep_vars, (false, false))
    }

    /// The same, whose value is to be given as `any`, or which is a type and
    /// whose descriptor is, as `takes` says.
    fn finished_for(&mut self, symbol: &Symbol, env: &Env, body: &Rc<Core>, params: Vec<Binder>, rep_vars: Vec<(String, String)>, takes: (bool, bool)) -> Def {
        let takes = (takes.0 || !takes.1 && self.is_any(env, body), takes.1);
        let row = if takes.1 { Some(EffectRow::default()) } else { self.row(env, body) };
        self.finished_with(symbol, env, params, rep_vars, row, takes, &mut |this, k| this.term(env, body, k))
    }

    /// The same, of what `body` makes, given the continuation it is for.
    #[allow(clippy::too_many_arguments)]
    fn finished_with(
        &mut self,
        symbol: &Symbol,
        env: &Env,
        params: Vec<Binder>,
        rep_vars: Vec<(String, String)>,
        row: Option<EffectRow>,
        takes: (bool, bool),
        body: &mut dyn FnMut(&mut Self, Consumer) -> Statement,
    ) -> Def {
        let k = self.name("k");
        if takes.0 {
            self.as_any.insert(k.clone());
        }
        if takes.1 {
            self.as_desc.insert(k.clone());
        }
        self.frames.push(symbol.clone());
        let s = body(self, Consumer::Var(k.clone()));
        self.frames.pop();
        let effect_vars: Vec<(String, Kind)> = env.effect_vars.iter().map(|(_, e, kind)| (e.clone(), *kind)).collect();
        Def { symbol: symbol.clone(), rep_vars, effect_vars, params, conts: vec![k], row, body: s }
    }

    /// What `c` may perform, as a row in Cut: `None` if that is not known,
    /// or names an effect variable the `def` does not declare.  An effect a
    /// row names is declared, whether or not anything performs it.
    fn row(&mut self, env: &Env, c: &Rc<Core>) -> Option<EffectRow> {
        let (effects, vars) = self.typer.performs(&env.scope, c)?;
        let mut names = Vec::new();
        for u in effects {
            // (an effect whose operations are not known is not declared)
            if !self.ops.values().any(|o| o.effect == u) {
                return None;
            }
            names.push(self.symbol(u)?);
            self.effects.insert(u);
        }
        names.sort_by_key(|s| s.to_string());
        let mut vars: Vec<(usize, String)> =
            vars.into_iter().map(|l| env.effect_vars.iter().find(|v| v.0 == l).map(|v| (l, v.1.clone()))).collect::<Option<_>>()?;
        vars.sort();
        Some(EffectRow { effects: names, vars: vars.into_iter().map(|v| v.1).collect() })
    }

    /// Bind a lambda's variable in `env`: a value parameter, a descriptor
    /// parameter for a type, or nothing for anything else erased.
    fn bind_param(
        &mut self,
        env: &mut Env,
        x: &str,
        grade: Option<Grade>,
        ty: Option<&Rc<Core>>,
        params: &mut Vec<Binder>,
        rep_vars: &mut Vec<(String, String)>,
    ) {
        let former = ty.and_then(|t| self.typer.type_binder(&env.scope, t));
        env.scope = match ty {
            Some(t) => self.typer.bind(&env.scope, x, t),
            None => self.typer.bind_unknown(&env.scope, x),
        };
        if former.is_some_and(|n| n > 0) {
            let (d, w) = (self.name(&format!("d_{x}")), self.name("which"));
            params.push(Binder { name: d.clone(), rep: Rep::Desc });
            params.push(Binder { name: w.clone(), rep: Rep::I64 });
            env.slots.push_back(Slot::Family(d, w));
        } else if former.is_some() {
            let (d, a) = (self.name(&format!("d_{x}")), self.name(x));
            params.push(Binder { name: d.clone(), rep: Rep::Desc });
            rep_vars.push((a.clone(), d.clone()));
            env.slots.push_back(Slot::TypeVar(Some(d), a));
        } else if grade.is_some_and(|g| g.is_zero()) {
            env.slots.push_back(Slot::Erased);
        } else {
            let lvl = env.scope.len() - 1;
            let ty = self.typer.var_type(&env.scope, lvl);
            let r = self.typer.rep(&env.scope, &ty);
            if matches!(r, typer::Rep::Of(_)) {
                self.bind_key(env, r, params, rep_vars);
            }
            // (one of a type that computes comes as `any`, whatever else
            // the function is given)
            let told = self.settled(env, r);
            let (binder, slot) = self.holding(x, told);
            self.name_binder(&binder, x, &env.scope, lvl);
            env.slots.push_back(slot);
            params.push(binder);
            // a record with fields that are types, a dictionary with
            // associated types: a descriptor for each, which the types of
            // what comes after may read (`Elem c`)
            if let Some((_, fields)) = self.typer.record_type_fields(&ty) {
                for (i, name) in fields {
                    let hint = format!("{x}_{name}");
                    let (d, a) = (self.name(&format!("d_{hint}")), self.name(&hint));
                    params.push(Binder { name: d.clone(), rep: Rep::Desc });
                    rep_vars.push((a.clone(), d.clone()));
                    env.fields.push((lvl, i, Some(d), a));
                }
            }
        }
    }

    /// For a value about to be bound as a `def`'s parameter, represented as
    /// `r`: if that is what a family makes of some types, `f a`, which
    /// nothing before it told, its descriptor is bound first.  Whether it
    /// was.
    fn bind_key(&mut self, env: &mut Env, r: typer::Rep, params: &mut Vec<Binder>, rep_vars: &mut Vec<(String, String)>) -> bool {
        if env.keys.iter().any(|k| k.0 == r) {
            return false;
        }
        let (d, a) = (self.name("d_of"), self.name("of"));
        params.push(Binder { name: d.clone(), rep: Rep::Desc });
        rep_vars.push((a.clone(), d.clone()));
        env.keys.push((r, d, a));
        true
    }

    /// A method's parameter (a closure's, or a handler clause's), and the
    /// same for one that is erased, as whoever calls it has a place for one:
    /// a method binds no representation variable of its own (`docs/CUT.md`:
    /// only a `def`'s signature does), so how the value is held is what is
    /// told of its type outside it, which has to be, as whoever calls a
    /// closure gives it what it has. One an operation's clause is given as
    /// `any` (`as_any`) may be held so where it is not.
    fn bind_method_param(&mut self, env: &mut Env, x: &str, grade: Option<Grade>, ty: Option<&Rc<Core>>, as_any: bool) -> Binder {
        env.scope = match ty {
            Some(t) => self.typer.bind(&env.scope, x, t),
            None => self.typer.bind_unknown(&env.scope, x),
        };
        let lvl = env.scope.len() - 1;
        let ty = self.typer.var_type(&env.scope, lvl);
        let r = self.typer.rep(&env.scope, &ty);
        if grade.is_some_and(|g| g.is_zero()) {
            env.erased.push(env.slots.len());
            env.slots.push_back(Slot::Erased);
            let rep = if as_any { Rep::Unit } else { erased_as(self.rep_told(env, r, &ty)) };
            return Binder { name: self.name(x), rep };
        }
        let told = match self.settled(env, r) {
            None if !as_any => Some(self.rep_told(env, r, &ty)),
            told => told,
        };
        let (binder, slot) = self.holding(x, told);
        self.name_binder(&binder, x, &env.scope, lvl);
        env.slots.push_back(slot);
        binder
    }

    /// `c`'s value, given to `k`.
    fn term(&mut self, env: &Env, c: &Rc<Core>, k: Consumer) -> Statement {
        // (where it was written: a statement of its own, around what it is)
        if let Core::Runtime(Note::At(place), inner) = &**c {
            let s = self.term(env, inner, k);
            return self.positioned(env, place, inner, s);
        }
        if matches!(&k, Consumer::Var(k) if self.as_desc.contains(k)) {
            return self.described(env, c, k);
        }
        let any = self.takes_any(&k);
        if let Some(r) = self.needs(env, c, any) {
            return self.opened_after(env, c, r, k);
        }
        // (what only chooses among others hands `k` on to them)
        let inner = match &**c {
            Core::Runtime(Note::Binds { .. }, inner) => inner,
            _ => c,
        };
        let makes = matches!(**inner, Core::Lam(..) | Core::BoxIntro(_) | Core::Unbox(_) | Core::Handle(..) | Core::Cocase(_));
        let k = if any && makes { self.given_any(env, c, k) } else { k };
        if let Some(observed) = self.destructor_applied(c) {
            return self.term(env, &observed, k);
        }
        match &**c {
            Core::Var(..) | Core::Lit(_) | Core::Prim(_) | Core::Opaque(..) | Core::App(..) => self.application(env, c, k),
            Core::Runtime(Note::Erased, _) => Statement::Cut(Producer::Unit, k),
            Core::Runtime(Note::Goal(name), _) => self.goal_reached(name),
            Core::Runtime(Note::Forced, inner) => match &**inner {
                Core::Case(scrutinee, alts) => match alts.first() {
                    // the one alternative its type allows, nothing looked at:
                    // but what it says the variables of that type are
                    Some(alt) => {
                        let scope = self.typer.alt_scope(&env.scope, scrutinee, alt);
                        let mut inner_env = self.knowing(env, scope);
                        inner_env.slots.extend(alt.vars.iter().map(|_| Slot::Erased));
                        self.term(&inner_env, &alt.body, k)
                    }
                    None => Statement::Error("a case with no alternatives was reached".into()),
                },
                _ => self.term(env, inner, k),
            },
            Core::Runtime(Note::Binds { .. }, inner) if matches!(**inner, Core::Unbox(_)) => {
                let Core::Unbox(e) = &**inner else { unreachable!() };
                self.unbox(env, c, e, k)
            }
            Core::Runtime(_, inner) if lambda(c).is_none() => self.term(env, inner, k),
            Core::Runtime(..) | Core::Lam(..) => {
                let p = self.closure(env, c);
                Statement::Cut(p, k)
            }
            Core::Let(x, rhs, body) => {
                let r = self.typer.rep_of(&env.scope, rhs);
                let told = self.settled(env, r);
                let as_any = told.is_none();
                let (binder, slot) = self.holding(x, told);
                let mut inner = env.clone();
                inner.scope = self.typer.define(&env.scope, x, rhs);
                self.name_binder(&binder, x, &inner.scope, inner.slots.len());
                inner.slots.push_back(slot);
                // (a local function is shown by its name)
                if self.debug && lambda(rhs).is_some() {
                    self.naming = Some((Rc::as_ptr(rhs), x.clone()));
                }
                let rest = self.term(&inner, body, k);
                self.bound_to(env, rhs, binder, as_any, rest)
            }
            Core::Case(scrutinee, alts) => self.case(env, c, scrutinee, alts, k),
            Core::BoxIntro(e) => self.atom(env, e, Box::new(move |_, p| Statement::Cut(Producer::Tuple(vec![p]), k))),
            Core::Unbox(e) => self.unbox(env, c, e, k),
            Core::Handle(body, ret, clauses) => self.handle(env, body, ret, clauses, k),
            // a type, a grade or an effect is nothing at run time
            Core::Type(_)
            | Core::LitTy(_)
            | Core::Pi { .. }
            | Core::BoxTy(..)
            | Core::Once(_)
            | Core::Comp(..)
            | Core::Row(..)
            | Core::GradeLit(_)
            | Core::GradeAdd(..)
            | Core::GradeMul(..)
            | Core::GradeRange(..) => Statement::Cut(Producer::Unit, k),
            Core::Meta(_) => {
                self.errors.push("a hole's solution is not lowered yet".into());
                Statement::Error("a hole".into())
            }
            Core::Cocase(ms) => {
                let p = self.cocase(env, ms);
                Statement::Cut(p, k)
            }
            Core::Proj(e, d, _) => self.projection(env, c, e, *d, k),
            Core::Error => Statement::Error("this does not type check".into()),
        }
    }

    /// `s`, which `c` was lowered to, at `place`: unless `c` is what the
    /// lowering opens up, a primitive applied, which is no step of its own.
    fn positioned(&mut self, env: &Env, place: &Rc<Place>, c: &Rc<Core>, s: Statement) -> Statement {
        if !self.debug {
            return s;
        }
        // (a call that is of a primitive after all)
        let (head, args) = applied_to(c);
        let primitive = match &*head {
            Core::Prim(_) => true,
            Core::Var(i, _) => matches!(env.slots.len().checked_sub(i + 1).and_then(|l| env.slots.get(l)), Some(Slot::Prim(_))),
            _ => false,
        };
        if place.call && primitive && !args.is_empty() {
            return s;
        }
        let key = (place.file.package.clone(), place.file.name.clone());
        let source = match self.source_places.get(&key) {
            Some(i) => *i,
            None => {
                let symbol = Symbol { lang: "idyll".into(), package: place.file.package.clone(), path: vec![place.file.name.clone()] };
                self.sources.push(Source { symbol, path: place.file.path.clone() });
                let i = (self.sources.len() - 1) as u32;
                self.source_places.insert(key, i);
                i
            }
        };
        let pos = Pos { source, start: place.start, end: place.end };
        // (once, where a step and a call are the same, `double x = x + x`)
        match s {
            Statement::At(here, _) if here == pos => s,
            s => Statement::At(pos, Box::new(s)),
        }
    }

    /// What the source calls the binder `b` of the variable `x`, at `lvl` in
    /// `scope`, and its type, if the program is to be debugged and `x` is a
    /// name the source gave.
    fn name_binder(&mut self, b: &Binder, x: &str, scope: &Scope, lvl: usize) {
        if !self.debug || !shown_name(x) || lvl >= scope.len() {
            return;
        }
        let ty = self.typer.var_type(scope, lvl);
        let ty = self.typer.value_text(scope, &ty);
        self.names.binders.insert(b.name.clone(), Shown { name: x.to_string(), ty });
    }

    /// `[x] = e`: the box's one field.
    fn unbox(&mut self, env: &Env, whole: &Rc<Core>, e: &Rc<Core>, k: Consumer) -> Statement {
        let x = self.name("x");
        let rep = self.rep_of(env, whole);
        let arm = Arm { ctor: None, fields: vec![Binder { name: x.clone(), rep }], body: Statement::Cut(Producer::Var(x), k) };
        self.term(env, e, Consumer::Case(vec![arm]))
    }

    /// `c`'s value as a producer, for `rest` to use: as it is if it is a
    /// value already, or computed into a variable first.
    fn atom(&mut self, env: &Env, c: &Rc<Core>, rest: Then<'_, Self, Producer>) -> Statement {
        if let Some(p) = self.value(env, c) {
            return rest(self, p);
        }
        let v = self.name("v");
        let rep = self.rep_of(env, c);
        let body = rest(self, Producer::Var(v.clone()));
        self.bound_to(env, c, Binder { name: v, rep }, false, body)
    }

    /// Whether `c`'s value is held as `any`: of a type that computes to one
    /// whose values are pointers or strings, whichever it is. What an
    /// alternative gives of one is known to be either.
    fn is_any(&mut self, env: &Env, c: &Rc<Core>) -> bool {
        self.typer.rep_of(&env.scope, c) == typer::Rep::Any
    }

    /// `k`, a continuation given `c`'s value, takes it as `any` if that is how
    /// one of its type is held.
    fn answered(&mut self, env: &Env, c: &Rc<Core>, k: &str) {
        if self.is_any(env, c) {
            self.as_any.insert(k.into());
        }
    }

    /// Whether `k` takes what it is given as `any`.
    fn takes_any(&self, k: &Consumer) -> bool {
        matches!(k, Consumer::Var(k) if self.as_any.contains(k))
    }

    /// What gives `k` the value of `c` as `any`, given it as it is.
    fn given_any(&mut self, env: &Env, c: &Rc<Core>, k: Consumer) -> Consumer {
        let rep = self.rep_of(env, c);
        if rep == Rep::Any || self.makes(c) {
            return k;
        }
        let v = self.name("v");
        let mut bound = Vec::new();
        let p = self.to_any(env, Producer::Var(v.clone()), &rep, &mut bound);
        Consumer::MuTilde(Binder { name: v, rep }, Box::new(binding(bound, Statement::Cut(p, k))))
    }

    /// Whether `c` is made where it is, a function, a string or a
    /// constructor's value: a pointer or a string, whatever becomes of what is
    /// round it (see [`Self::kept`]).
    fn makes(&self, c: &Rc<Core>) -> bool {
        let mut c = c;
        while let Core::Runtime(Note::Binds { .. } | Note::Has(_), inner) = &**c {
            c = inner;
        }
        match &**c {
            Core::Lam(..) | Core::BoxIntro(_) | Core::Lit(Lit::Str(_)) | Core::Cocase(_) => true,
            _ => matches!(&*applied_to(c).0, Core::Opaque(u, _) if self.ctors.contains_key(u)),
        }
    }

    /// `p`, a pointer or a string as `rep` says, as `any`: as it is, but by a
    /// call that no optimiser sees through (`#any`).
    ///
    /// The Cut back end makes a copy of a function generic in `a` for each way
    /// an `a` is held, and puts a variable for another bound to it. In the
    /// alternative where a `Rep a` is `RS`, an `x : a` is bound again as a
    /// string; in the copy for an `Int` that alternative is never reached, but
    /// it is there, and has the number wherever the string was. Nothing minds
    /// that but `any`, where the back end refuses a word it can see
    /// (`docs/CUT.md` in the Cut repository, open question 2). Where the
    /// variable came from is no help: it may have been given to a small
    /// function, whose body is put where it was called.
    fn kept(&mut self, p: Producer, rep: &Rep, bound: &mut Bound) -> Producer {
        if !matches!(p, Producer::Var(_)) || *rep == Rep::Any {
            return p;
        }
        let (k, v) = (self.name("k"), self.name("v"));
        let symbol = self.keeper(rep);
        bound.push((v.clone(), Rep::Any, Producer::Mu(k.clone(), Box::new(Statement::Call(symbol, vec![p], vec![Consumer::Var(k)])))));
        Producer::Var(v)
    }

    /// The `def` that gives what it is given, a pointer or a string as `rep`
    /// says, as `any`. It calls itself where nothing gets to, as what does is
    /// put in place of no call of it.
    fn keeper(&mut self, rep: &Rep) -> Symbol {
        let symbol = Symbol::idyll("Prelude", "#any").child(if *rep == Rep::Str { "str" } else { "ptr" });
        if !self.keepers.iter().any(|d| d.symbol == symbol) {
            let [x, k, b, no, yes] = ["x", "k", "b", "u", "u"].map(|x| self.name(x));
            let unit = |u: String, s: Statement| Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(s));
            let given = Statement::Cut(Producer::Var(x.clone()), Consumer::Var(k.clone()));
            let again = Statement::Call(symbol.clone(), vec![Producer::Var(x.clone())], vec![Consumer::Var(k.clone())]);
            let test = Statement::Prim("if".into(), vec![Producer::Var(b.clone())], vec![unit(no, given), unit(yes, again)]);
            let body = Statement::Prim("eq".into(), vec![Producer::Int(0), Producer::Int(1)], vec![Consumer::MuTilde(Binder { name: b, rep: Rep::Bool }, Box::new(test))]);
            self.keepers.push(Def {
                symbol: symbol.clone(),
                rep_vars: Vec::new(),
                effect_vars: Vec::new(),
                params: vec![Binder { name: x, rep: rep.clone() }],
                conts: vec![k],
                row: Some(EffectRow::default()),
                body,
            });
        }
        symbol
    }

    /// `c`'s value in the variable `x` for `rest`, as `any` where that is how
    /// `x` holds it as nothing told more (`as_any`).
    fn bound_to(&mut self, env: &Env, c: &Rc<Core>, x: Binder, as_any: bool, rest: Statement) -> Statement {
        match as_any || x.rep == Rep::Any {
            false => self.term(env, c, taken_apart(x, rest)),
            true => self.term_as_any(env, c, x.name, rest),
        }
    }

    /// `c`'s value, as `any`, in the variable `v` for `rest`.
    fn term_as_any(&mut self, env: &Env, c: &Rc<Core>, v: String, rest: Statement) -> Statement {
        let j = self.name("j");
        self.as_any.insert(j.clone());
        let s = self.term(env, c, Consumer::Var(j.clone()));
        Statement::Cut(Producer::Mu(j, Box::new(s)), Consumer::MuTilde(Binder { name: v, rep: Rep::Any }, Box::new(rest)))
    }

    /// `c`'s value as a producer that is `any`, for `rest` to use.
    fn atom_as_any(&mut self, env: &Env, c: &Rc<Core>, rest: Then<'_, Self, Producer>) -> Statement {
        if let Some(v) = self.held(env, c) {
            return rest(self, Producer::Var(v));
        }
        let r = self.typer.rep_of(&env.scope, c);
        if let Some(rep) = self.settled(env, r) {
            return self.atom(env, c, Box::new(move |this, p| {
                let mut bound = Vec::new();
                let p = this.to_any(env, p, &rep, &mut bound);
                let s = rest(this, p);
                binding(bound, s)
            }));
        }
        let v = self.name("v");
        let body = rest(self, Producer::Var(v.clone()));
        self.term_as_any(env, c, v, body)
    }

    /// The variable `c` is, if it is one that holds its value as `any`.
    fn held(&self, env: &Env, c: &Core) -> Option<String> {
        let Core::Var(i, _) = c else { return None };
        match env.slots.get(env.slots.len().checked_sub(i + 1)?)? {
            Slot::Var(v, Rep::Any) => Some(v.clone()),
            _ => None,
        }
    }

    /// What gives `k` the variable `v`, held as `held`, as the value `c` it
    /// is of is known to be here: one at a representation variable, bound
    /// again as what that is where a `case` says so.
    fn known_as(&mut self, env: &Env, c: &Rc<Core>, held: &Rep, k: Consumer) -> Consumer {
        let r = self.typer.rep_of(&env.scope, c);
        match self.settled(env, r) {
            Some(rep) if rep == *held => k,
            Some(rep) if same_as_any(&rep) && same_as_any(held) => self.plainly(&rep, k),
            Some(rep) if *held != Rep::Any => match &k {
                Consumer::MuTilde(x, _) if x.rep == rep => k,
                _ => rebound(self.name("v"), rep, k),
            },
            _ => k,
        }
    }

    /// `k`, given something held as `any` that is known to be a pointer or a
    /// string, as `rep` says: bound as that first, where `k` takes what is as
    /// a representation variable is, which this is here.
    fn plainly(&mut self, rep: &Rep, k: Consumer) -> Consumer {
        let varies = match &k {
            Consumer::Var(j) => !self.as_any.contains(j),
            Consumer::MuTilde(x, _) => matches!(x.rep, Rep::Var(_)),
            _ => false,
        };
        if varies && *rep != Rep::Any { rebound(self.name("v"), rep.clone(), k) } else { k }
    }

    /// `s`, with `x` bound to what `held`, which is `any`, is.
    fn taken_out(&mut self, env: &Env, held: String, x: Binder, s: Statement) -> Statement {
        let rep = x.rep.clone();
        let then = self.from_any(env, &rep, Consumer::MuTilde(x, Box::new(s)));
        Statement::Cut(Producer::Var(held), then)
    }

    /// Several terms' values, in order, each as `any` that says so.
    fn gathered(
        &mut self,
        env: &Env,
        cs: &[(Rc<Core>, bool)],
        mut done: Vec<Producer>,
        rest: Then<'_, Self, Vec<Producer>>,
    ) -> Statement {
        let Some(((first, as_any), others)) = cs.split_first() else { return rest(self, done) };
        let next: Then<'_, Self, Producer> = Box::new(move |this, p| {
            done.push(p);
            this.gathered(env, others, done, rest)
        });
        if *as_any {
            self.atom_as_any(env, first, next)
        } else {
            self.atom(env, first, next)
        }
    }

    /// Several terms' values, in order.
    fn atoms(&mut self, env: &Env, cs: &[Rc<Core>], rest: Then<'_, Self, Vec<Producer>>) -> Statement {
        let cs: Vec<(Rc<Core>, bool)> = cs.iter().map(|c| (c.clone(), false)).collect();
        self.gathered(env, &cs, Vec::new(), rest)
    }

    /// A term that is a value without computing anything, as a producer.
    fn value(&mut self, env: &Env, c: &Rc<Core>) -> Option<Producer> {
        // (a value is no step: where it was written is nothing to it)
        let c = c.unplaced();
        Some(match &**c {
            Core::Var(i, _) => match env.slots.get(env.slots.len().checked_sub(i + 1)?)? {
                // one held as a value of its type is known to be here, or,
                // as a pointer or a string is, the same either way
                Slot::Var(v, held) => {
                    let r = self.typer.rep_of(&env.scope, c);
                    match self.settled(env, r) {
                        Some(rep) if rep == *held || same_as_any(&rep) && same_as_any(held) => Producer::Var(v.clone()),
                        None if *held != Rep::Any => Producer::Var(v.clone()),
                        _ => return None,
                    }
                }
                Slot::Resume(v) => Producer::Var(v.clone()),
                Slot::Missing(owner) => {
                    let (owner, lvl) = (owner.clone(), env.slots.len() - i - 1);
                    self.want(&owner, lvl);
                    Producer::Unit
                }
                Slot::Val(s) => Producer::Val(s.clone()),
                Slot::Erased | Slot::TypeVar(..) | Slot::Family(..) => Producer::Unit,
                Slot::Def(..) | Slot::Prim(_) => return None,
            },
            Core::Lit(Lit::Int(n)) => Producer::Int(*n),
            Core::Lit(Lit::Float(x)) => Producer::Float(f64::from_bits(*x)),
            Core::Lit(Lit::Str(s)) => Producer::Str(s.clone()),
            Core::Lit(Lit::Char(c)) => Producer::Char(*c),
            Core::Lit(Lit::Bool(b)) => Producer::Bool(*b),
            Core::Lit(Lit::Unit) => Producer::Unit,
            Core::Runtime(Note::Erased, _) => Producer::Unit,
            // (one whose argument is of a type to be worked out is made where
            // that is)
            _ if lambda(c).is_some() && self.needs(env, c, false).is_none() => self.closure(env, c),
            Core::Cocase(ms) => self.cocase(env, ms),
            Core::Runtime(Note::Has(_), inner) if matches!(**inner, Core::Cocase(_)) => return self.value(env, inner),
            _ => return None,
        })
    }

    /// A value of a codata type (docs/CODATA.md): an object with a method
    /// for each destructor, in the order they are declared and named as
    /// they are, which gives what the destructor observes: the method's
    /// body, run when it is called. One that takes arguments gives a
    /// function of them, a closure as any lambda is (and one that takes a
    /// type first, `Walk : Tree -> {a : Type} -> ..`, a closure generic in
    /// it, which passes its descriptor on to a `def` of its own).
    fn cocase(&mut self, env: &Env, ms: &[idyllic_typecheck::core::CoMethod]) -> Producer {
        let mut ms: Vec<&idyllic_typecheck::core::CoMethod> = ms.iter().collect();
        ms.sort_by_key(|m| self.dtors.get(&m.dtor).map_or(usize::MAX, |d| d.index));
        let mut methods = Vec::new();
        for m in ms {
            let k = self.name("k");
            self.answered(env, &m.body, &k);
            let row = self.row(env, &m.body);
            let body = match lambda(&m.body) {
                Some(_) => self.term(env, &m.body, Consumer::Var(k.clone())),
                // what it does, a `def` of its own that it calls, as a
                // closure's body is
                None => self.opened(env, &m.body, None, Consumer::Var(k.clone())),
            };
            methods.push(Method { name: m.name.clone(), params: Vec::new(), conts: vec![k], row, body });
        }
        Producer::Cocase(methods)
    }

    /// A destructor applied to anything but what the elaborator makes a
    /// projection of, its type's parameters and the value it observes: given
    /// those and more, the projection applied to the rest; given only the
    /// parameters, a function of the value, `\s -> s.D` (as `map
    /// Stream.Head` is given it).
    fn destructor_applied(&self, c: &Rc<Core>) -> Option<Rc<Core>> {
        let (head, args) = applied_to(c);
        let Core::Opaque(u, name) = &*head else { return None };
        let info = self.dtors.get(u)?;
        if args.len() > info.params {
            let observed = Rc::new(Core::Proj(args[info.params].clone(), *u, name.clone()));
            return Some(args[info.params + 1..].iter().fold(observed, |f, a| Rc::new(Core::App(f, a.clone()))));
        }
        if args.len() < info.params {
            return None;
        }
        // (its type, `T a`, as the parameters given say)
        let ty = args.iter().fold(Rc::new(Core::Opaque(info.data, info.data_name.clone())), |t, a| {
            let a = match &**a {
                Core::Runtime(Note::Erased, a) => a.clone(),
                _ => a.clone(),
            };
            Rc::new(Core::App(t, a))
        });
        let body = Rc::new(Core::Proj(Rc::new(Core::Var(0, "self".into())), *u, name.clone()));
        let droppable = Grade::range(Grade::ZERO, Grade::ONE);
        Some(Rc::new(Core::Runtime(Note::Binds { grade: droppable, ty: Some(ty) }, Rc::new(Core::Lam("self".into(), body)))))
    }

    /// `e.D`: the method for `D` of the object `e` is, called; what it gives,
    /// given to `k`. (What `D` is then applied to is applied to that.)
    fn projection(&mut self, env: &Env, c: &Rc<Core>, e: &Rc<Core>, d: usize, k: Consumer) -> Statement {
        let name = self.dtors.get(&d).map_or_else(|| "?".to_string(), |d| d.name.clone());
        let k = match (self.is_any(env, c), self.takes_any(&k)) {
            (true, false) => {
                let rep = self.rep_of(env, c);
                self.from_any(env, &rep, k)
            }
            (false, true) => self.given_any(env, c, k),
            _ => k,
        };
        self.atom(env, e, Box::new(move |_, p| Statement::Cut(p, Consumer::Method(name, Vec::new(), vec![k]))))
    }

    /// A lambda as codata: an object whose `apply` takes its argument.  A
    /// type parameter's is a descriptor, and one erased otherwise is `()`:
    /// there is nothing to pass, but the body is not to run before it is
    /// applied.  It may do something, or fail where what is erased is a
    /// proof that it will not (`\(ok : [0] So (y != 0)) -> x / y`).  Its
    /// variable is held as a value of it is, as whoever calls it may take it
    /// for a function that uses one, and give it one.
    fn closure(&mut self, env: &Env, c: &Rc<Core>) -> Producer {
        let Some((x, grade, ty, body)) = lambda(c) else { unreachable!("a closure is a lambda") };
        // (the last of several binders, `\x y -> body`: a closure that a
        // closure makes, each time that one is applied)
        let last = self.curried.take() == Some(Rc::as_ptr(c));
        if let Some(t) = ty.as_ref().filter(|t| self.typer.type_binder(&env.scope, t).is_some()) {
            return self.generic_closure(env, c, &x, grade, t, &body);
        }
        let named = match self.naming.take() {
            Some((at, name)) if at == Rc::as_ptr(c) => Some(name),
            _ => None,
        };
        let mut inner = env.clone();
        let params = vec![self.bind_method_param(&mut inner, &x, grade, ty.as_ref(), false)];
        let row = self.row(&inner, &body);
        let k = self.name("k");
        if let Some(name) = &named {
            self.names.methods.insert(k.clone(), name.clone());
        }
        self.answered(&inner, &body, &k);
        let s = match lambda(&body) {
            Some(_) => {
                self.curried = Some(Rc::as_ptr(&body));
                // (the closures it makes are the same function's)
                self.naming = named.map(|name| (Rc::as_ptr(&body), name));
                let s = self.term(&inner, &body, Consumer::Var(k.clone()));
                self.curried = None;
                s
            }
            // what it does, a `def` of its own that it calls: what is
            // bound there, and taken apart, is so in no method, where
            // the Cut back end's inliner moves nothing that it binds
            None if last => self.opened(&inner, &body, None, Consumer::Var(k.clone())),
            None => self.term(&inner, &body, Consumer::Var(k.clone())),
        };
        Producer::Cocase(vec![Method { name: "apply".into(), params, conts: vec![k], row, body: s }])
    }

    /// A closure generic in a type, `\a -> body` with `a : Type`: a method
    /// binds no representation variable (`docs/CUT.md`: only a `def`'s
    /// signature does), so what comes after `a` is a `def` of its own,
    /// generic in `a`'s, and given what it uses of where the closure is;
    /// the closure's method calls it with the descriptor it is given. So
    /// `(\a x -> x) : (a : Type) -> a -> a` takes its `x` at `'a`, which a
    /// caller's `Int` makes `i64`, as the caller has it, and not at `any`.
    fn generic_closure(&mut self, env: &Env, c: &Rc<Core>, x: &str, grade: Option<Grade>, ty: &Rc<Core>, body: &Rc<Core>) -> Producer {
        let symbol = self.generic_symbol();
        let uses = self.used_here(env, c, &symbol);
        let mut inside = self.enclosed(env, uses, &symbol, None);
        // its type parameter, last
        let before = inside.params.len();
        self.bind_param(&mut inside.env, x, grade, Some(ty), &mut inside.params, &mut inside.rep_vars);
        let reps: Vec<Rep> = inside.params[before..].iter().map(|b| b.rep.clone()).collect();
        let def = self.finished(&symbol, &inside.env, body, inside.params, inside.rep_vars);
        let row = def.row.clone();
        self.defs.push(def);
        // the closure: its one method passes on what it is given
        let mut given = inside.given;
        let mut binders = Vec::new();
        for rep in reps {
            let d = self.name(&format!("d_{x}"));
            given.push(Producer::Var(d.clone()));
            binders.push(Binder { name: d, rep });
        }
        let k = self.name("k");
        let call = binding(inside.bound, Statement::Call(symbol, given, vec![Consumer::Var(k.clone())]));
        Producer::Cocase(vec![Method { name: "apply".into(), params: binders, conts: vec![k], row, body: call }])
    }

    /// The name of a `def` made of part of the one being lowered, or of the
    /// program's expression.
    fn generic_symbol(&mut self) -> Symbol {
        // (one made of part of another is a part of what that is of: a name
        // as long as they are deep would be written at each call of it)
        let mut at = self.frames.last().cloned();
        while let Some(symbol) = at.as_mut().filter(|s| s.path.len() > 1 && s.path.last().is_some_and(|p| p.starts_with("#generic"))) {
            symbol.path.pop();
        }
        let n = self.generics.entry(at.clone()).or_insert(0);
        *n += 1;
        let name = format!("#generic{n}");
        match at {
            Some(symbol) => symbol.child(&name),
            None => Symbol::idyll(&self.package, &name),
        }
    }

    /// What `c` uses of `env`: and what a recursive definition it calls
    /// does, which a call passes on, and what the `def` `symbol` made of it
    /// was found to want.
    fn used_here(&mut self, env: &Env, c: &Rc<Core>, symbol: &Symbol) -> Uses {
        let (mut uses, mut opaques) = (Uses::default(), BTreeSet::new());
        used(c, env.slots.len(), 0, false, &mut uses, &mut opaques);
        for u in &opaques {
            if let Some((_, theirs)) = self.local.get(u) {
                uses.values.extend(&theirs.values);
            }
        }
        uses.values.extend(self.learned.wants.get(&Owner::Part(Rc::new(symbol.clone()))).into_iter().flatten());
        uses
    }

    /// `c`, which needs how a value of `r` is held, given to `k`: after what
    /// `c` computes before anything else, as that may not come back, or print
    /// something, and what tells `r` may stop (`Of (10 / n == 5)`).
    fn opened_after(&mut self, env: &Env, c: &Rc<Core>, r: typer::Rep, k: Consumer) -> Statement {
        match self.step(env, c, true) {
            Some((first, rest)) => self.term(env, &Rc::new(Core::Let("given".into(), first, rest)), k),
            None => self.opened(env, c, Some(r), k),
        }
    }

    /// What `c` computes first, apart from itself, and `c` where that is a
    /// variable, the last bound. (`whole`: `c` is no part of another, and so
    /// the first of a `let` is in its place already.)
    fn step(&mut self, env: &Env, c: &Rc<Core>, whole: bool) -> Option<(Rc<Core>, Rc<Core>)> {
        match &**c {
            Core::Runtime(Note::Erased | Note::Goal(_) | Note::Forced, _) => None,
            Core::Runtime(note, inner) if lambda(c).is_none() => {
                let note = match note {
                    Note::Binds { grade, ty } => Note::Binds { grade: *grade, ty: ty.as_ref().map(|t| shifted(t, 1)) },
                    Note::Has(t) => Note::Has(shifted(t, 1)),
                    other => other.clone(),
                };
                let (first, rest) = self.step(env, inner, whole)?;
                Some((first, Rc::new(Core::Runtime(note, rest))))
            }
            Core::App(..) => {
                let (head, args) = applied_to(c);
                let mut parts: Vec<Rc<Core>> = std::iter::once(head).chain(args).collect();
                for i in 0..parts.len() {
                    if let Some((first, here)) = self.step_of(env, &parts[i]) {
                        // (and not the one it is from, which is this again for
                        // each call round it)
                        for (j, p) in parts.iter_mut().enumerate() {
                            if j != i {
                                *p = self.moved(env, p, 1, 0);
                            }
                        }
                        parts[i] = here;
                        let rest = parts.into_iter().reduce(|f, a| Rc::new(Core::App(f, a))).expect("a head");
                        return Some((first, rest));
                    }
                }
                None
            }
            Core::Let(x, rhs, body) => match self.step(env, rhs, false) {
                Some((first, rest)) => Some((first, Rc::new(Core::Let(x.clone(), rest, self.moved(env, body, 1, 1))))),
                None if whole => None,
                None => Some((rhs.clone(), body.clone())),
            },
            Core::Case(scrutinee, alts) => {
                let (first, here) = self.step_of(env, scrutinee)?;
                let alts = alts.iter().map(|a| idyllic_typecheck::core::CaseAlt { body: self.moved(env, &a.body, 1, a.vars.len()), ..a.clone() });
                let alts = alts.collect();
                Some((first, Rc::new(Core::Case(here, Rc::new(alts)))))
            }
            Core::BoxIntro(e) => self.step_of(env, e).map(|(first, here)| (first, Rc::new(Core::BoxIntro(here)))),
            Core::Unbox(e) => self.step_of(env, e).map(|(first, here)| (first, Rc::new(Core::Unbox(here)))),
            _ => None,
        }
    }

    /// `c`, in `env` but under `own` binders, with `by` variables more before
    /// those. What it has in it that is defined inside another is defined
    /// under them too, if under anything of `c`'s: that is a definition of its
    /// own then, since where the variables one uses are is part of it.
    fn moved(&mut self, env: &Env, c: &Rc<Core>, by: usize, own: usize) -> Rc<Core> {
        self.copied(&shifted_under(c, by, own), env.slots.len(), by)
    }

    /// `c`, with a copy of each recursive definition it mentions that is
    /// defined after the level `at`, where there are `by` variables more.
    fn copied(&mut self, c: &Rc<Core>, at: usize, by: usize) -> Rc<Core> {
        let mentioned = std::cell::RefCell::new(BTreeSet::new());
        c.transform(0, &|c, _| {
            if let Core::Opaque(u, _) = &**c {
                if self.local.contains_key(u) && self.recs.get(u).is_some_and(|d| d.lvl > at) {
                    mentioned.borrow_mut().insert(*u);
                }
            }
            None
        });
        let mentioned = mentioned.into_inner();
        if mentioned.is_empty() || by == 0 {
            return c.clone();
        }
        let copies: HashMap<usize, usize> = mentioned.into_iter().map(|u| (u, self.copy(u, at, by))).collect();
        c.transform(0, &|c, _| match &**c {
            Core::Opaque(u, x) => copies.get(u).map(|v| Rc::new(Core::Opaque(*v, x.clone()))),
            _ => None,
        })
    }

    /// The copy of the recursive definition `u`.
    fn copy(&mut self, u: usize, at: usize, by: usize) -> usize {
        let next = COPIES + self.learned.copies.len();
        let copy = *self.learned.copies.entry((u, at, by)).or_insert(next);
        if self.recs.contains_key(&copy) {
            return copy;
        }
        let d = self.recs[&u].clone();
        let to = |l: usize| if l < at { l } else { l + by };
        let core = shifted_under(&d.core, by, d.lvl - at);
        // (there before what it has in it is looked at, as it may call itself)
        self.recs.insert(copy, RecDef { unique: copy, lvl: d.lvl + by, core: core.clone(), ..d.clone() });
        let (top, mut uses) = self.local[&u].clone();
        uses.values = uses.values.into_iter().map(to).collect();
        uses.all = uses.all.into_iter().map(to).collect();
        for wanted in self.learned.wants.get(&Owner::Local(copy)).into_iter().flatten() {
            uses.values.insert(*wanted);
            uses.all.insert(*wanted);
        }
        self.local.insert(copy, (top, uses));
        self.typer.declare_copy(u, copy, d.lvl, to);
        let core = self.copied(&core, at, by);
        self.recs.get_mut(&copy).expect("just made").core = core;
        copy
    }

    /// `whole`, a function of what is still to come (`Typer::expanded`), whose
    /// arguments given are each computed after the ones before it, or stay
    /// where they are, after all that is computed and under what is to come:
    /// the definitions in them are under those.
    fn given_moved(&mut self, env: &Env, whole: &Rc<Core>, before: usize) -> Rc<Core> {
        match &**whole {
            Core::Let(x, first, rest) if x == "given" => {
                let first = self.copied(first, env.slots.len(), before);
                Rc::new(Core::Let(x.clone(), first, self.given_moved(env, rest, before + 1)))
            }
            _ => {
                let (mut under, mut at) = (before, whole.clone());
                while let Some(body) = lambda(&at).map(|(.., body)| body.clone()) {
                    under += 1;
                    at = body;
                }
                self.copied(whole, env.slots.len(), under)
            }
        }
    }

    /// What [`Self::step`] gives, of a part of something: itself, where
    /// nothing in it is and it has something to compute.
    fn step_of(&mut self, env: &Env, c: &Rc<Core>) -> Option<(Rc<Core>, Rc<Core>)> {
        if !self.computed(env, c) {
            return None;
        }
        // (a constructor's value is made with no more to compute, and is
        // better seen)
        let made = |c: &Rc<Core>| matches!(&*applied_to(c).0, Core::Opaque(u, _) if self.ctors.contains_key(u)) || matches!(**c, Core::BoxIntro(_));
        let made = made(c);
        match self.step(env, c, false) {
            None if made => None,
            None => Some((c.clone(), Rc::new(Core::Var(0, "given".into())))),
            found => found,
        }
    }

    /// `body`, in `env`, given to `k`, as a `def` of its own: what is under
    /// a constructor that holds a type, `MkSome a x`, or is an operation's
    /// clause that is told one. The `def` has a representation variable for
    /// the type, where what matches has only its descriptor, so an `x` of
    /// that type can be bound as it is. Or it is something that needs how a
    /// value of `of` is held, a type that computes or what a family makes of
    /// some: the `def` is given that, worked out here, as it is reached.
    fn opened(&mut self, env: &Env, body: &Rc<Core>, of: Option<typer::Rep>, k: Consumer) -> Statement {
        let symbol = self.generic_symbol();
        let mut uses = self.used_here(env, body, &symbol);
        uses.values.extend(of.into_iter().flat_map(|r| self.typer.told_by(r)));
        let inside = self.enclosed(env, uses, &symbol, of);
        // (a `k` that takes what it is given as `any`, or a descriptor, does)
        let takes = (self.takes_any(&k), matches!(&k, Consumer::Var(k) if self.as_desc.contains(k)));
        let def = self.finished_for(&symbol, &inside.env, body, inside.params, inside.rep_vars, takes);
        self.defs.push(def);
        binding(inside.bound, Statement::Call(symbol, inside.given, vec![k]))
    }

    /// What the `def` `symbol`, made of something in `env` that uses `uses`
    /// of it, is given, and the scope it has that in. Each variable is held
    /// there as it is here. With `of`, how a value of that is held is worked
    /// out here for it.
    fn enclosed(&mut self, env: &Env, uses: Uses, symbol: &Symbol, of: Option<typer::Rep>) -> Enclosed {
        let uses = self.told(&env.scope, uses, env.slots.len());
        let at = Env { slots: PVec::new(), scope: env.scope.clone(), fields: Vec::new(), effect_vars: env.effect_vars.clone(), keys: Vec::new(), made: env.made.clone(), erased: env.erased.clone() };
        let mut to = Enclosed { env: at, params: Vec::new(), rep_vars: Vec::new(), given: Vec::new(), bound: Vec::new(), rep_names: HashMap::new() };
        for (r, d, a) in &env.keys {
            let (dv, av) = self.carried(&mut to, d, a);
            to.env.keys.push((*r, dv, av));
        }
        let part = Owner::Part(Rc::new(symbol.clone()));
        for (lvl, slot) in env.slots.iter().enumerate() {
            let slot = match slot {
                // a type matched on, or that a clause is told: a type
                // parameter from here
                Slot::Var(d, Rep::Desc) => {
                    let a = hint(d);
                    let (dv, av) = self.carried(&mut to, d, &a);
                    Slot::TypeVar(Some(dv), av)
                }
                // (a type's descriptor, whether the body names it or a type
                // of what it uses does)
                Slot::TypeVar(Some(d), a) => {
                    let (dv, av) = self.carried(&mut to, d, a);
                    Slot::TypeVar(Some(dv), av)
                }
                Slot::Var(v, held) if uses.values.contains(&lvl) => {
                    // a record's descriptors for its fields that are types
                    for (_, i, d, a) in env.fields.iter().filter(|f| f.0 == lvl) {
                        let Some(d) = d else { continue };
                        let (dv, av) = self.carried(&mut to, d, a);
                        to.env.fields.push((lvl, *i, Some(dv), av));
                    }
                    let rep = self.renamed(&mut to, env, held);
                    let (binder, slot) = self.holding(&hint(v), Some(rep));
                    self.name_binder(&binder, &hint(v), &env.scope, lvl);
                    if self.converted.contains(v) {
                        self.converted.insert(binder.name.clone());
                    }
                    if let Some(takes) = self.converted_takes.get(v).cloned() {
                        self.converted_takes.insert(binder.name.clone(), takes);
                    }
                    // (a function given two values at once is one there too)
                    if self.pairs.contains(v) {
                        self.pairs.insert(binder.name.clone());
                    }
                    to.params.push(binder);
                    to.given.push(Producer::Var(v.clone()));
                    slot
                }
                Slot::Family(d, w) => {
                    let (dv, wv) = (self.name(&hint(d)), self.name("which"));
                    to.params.push(Binder { name: dv.clone(), rep: Rep::Desc });
                    to.params.push(Binder { name: wv.clone(), rep: Rep::I64 });
                    to.given.push(Producer::Var(d.clone()));
                    to.given.push(Producer::Var(w.clone()));
                    Slot::Family(dv, wv)
                }
                // (a resumption is a function like any other)
                Slot::Resume(r) if uses.values.contains(&lvl) => {
                    let p = self.name(&hint(r));
                    if self.boxed_resumes.contains(r) {
                        self.boxed_resumes.insert(p.clone());
                    }
                    to.params.push(Binder { name: p.clone(), rep: Rep::Ptr });
                    to.given.push(Producer::Var(r.clone()));
                    Slot::Resume(p)
                }
                Slot::Missing(owner) if uses.values.contains(&lvl) => {
                    let owner = owner.clone();
                    self.want(&owner, lvl);
                    Slot::Missing(owner)
                }
                Slot::Var(..) | Slot::Missing(_) => Slot::Missing(part.clone()),
                Slot::Resume(_) => Slot::Erased,
                other => other.clone(),
            };
            to.env.slots.push_back(slot);
        }
        if let Some(r) = of.filter(|r| self.settled(&to.env, *r).is_none()) {
            let d = self.descriptor_of(env, r, &mut to.bound);
            self.bind_key(&mut to.env, r, &mut to.params, &mut to.rep_vars);
            to.given.push(d);
        }
        to
    }

    /// The descriptor variable `d`, for the representation variable `a`,
    /// given to what is being made a `def` of its own: what each is there.
    fn carried(&mut self, to: &mut Enclosed, d: &str, a: &str) -> (String, String) {
        let hint = hint(a);
        let (dv, av) = (self.name(&format!("d_{hint}")), self.name(&hint));
        to.params.push(Binder { name: dv.clone(), rep: Rep::Desc });
        to.rep_vars.push((av.clone(), dv.clone()));
        to.given.push(Producer::Var(d.into()));
        to.rep_names.insert(a.into(), av.clone());
        (dv, av)
    }

    /// An application, or a head applied to nothing: a primitive, a
    /// constructor, an operation, a top-level function, or a value applied
    /// one argument at a time.
    fn application(&mut self, env: &Env, c: &Rc<Core>, k: Consumer) -> Statement {
        // Cut writes no literal of a sized integer or a `Float32`: an `Int`
        // or a `Float`, converted
        match &**c {
            Core::Lit(Lit::Word(w, b)) => {
                let k = if self.takes_any(&k) { self.given_any(env, c, k) } else { k };
                let op = NumOp::FromInt.prim(NumTy::Word(*w));
                return Statement::Prim(op, vec![Producer::Int(w.value(*b) as i64)], vec![k]);
            }
            Core::Lit(Lit::Float32(x)) => {
                let k = if self.takes_any(&k) { self.given_any(env, c, k) } else { k };
                return Statement::Prim("toFloat32".into(), vec![Producer::Float(f32::from_bits(*x).into())], vec![k]);
            }
            _ => {}
        }
        // a literal at a type of natural numbers, the number it is (see
        // [`nats`])
        if let Some(n) = self.typer.counted_literal(&env.scope, c).and_then(|n| i64::try_from(n).ok()) {
            let x = self.name("n");
            let made = Statement::Cut(Producer::Var(x.clone()), k);
            return Statement::Prim("toBig".into(), vec![Producer::Int(n)], vec![Consumer::MuTilde(Binder { name: x, rep: Rep::Ptr }, Box::new(made))]);
        }
        let (head, args) = applied_to(c);
        // (a lambda read back from a value, its binders' types from where
        // it is passed)
        let args = self.typer.annotate_args(&env.scope, &head, &args);
        let walk = self.walk(env, &head, &args);
        if walk.as_ref().is_some_and(|w| !w.wraps.is_empty()) || args.iter().any(erases) {
            for (_, name, erased) in self.typer.takes_erasing(&env.scope, &head, &args) {
                self.erasing.extend(erased.into_iter().map(|x| (env.slots.len(), x, format!("{head}"), name.clone())));
            }
        }
        // what comes back is a function where this is, and is applied here
        if let Some(i) = walk.as_ref().and_then(|w| w.applied) {
            let apply = |f: Rc<Core>, a: Rc<Core>| Rc::new(Core::App(f, a));
            let first = args[..i].iter().cloned().fold(head.clone(), apply);
            let rest = args[i..].iter().map(|a| self.moved(env, a, 1, 0)).collect::<Vec<_>>();
            let rest = rest.into_iter().fold(Rc::new(Core::Var(0, "given".into())), apply);
            return self.term(env, &Rc::new(Core::Let("given".into(), first, rest)), k);
        }
        // what is given, or comes back, is of a type to be worked out, and so
        // in a `def` that is given how it is held
        // (a variable held as `any`, given as that, is only passed on)
        // (and what a clause resumes with as `any` is made that by itself, the
        // resuming staying where the clause is)
        let resumes = matches!(&*head, Core::Var(i, _) if matches!(env.slots.get(env.slots.len().saturating_sub(i + 1)), Some(Slot::Resume(r)) if self.boxed_resumes.contains(r)));
        let on: Vec<bool> =
            args.iter().enumerate().map(|(i, a)| resumes && i == 0 || self.held(env, a).is_some() && self.takes_held(env, &head, i)).collect();
        let mut reps: Vec<typer::Rep> = walk.iter().flat_map(|w| w.args.iter().zip(&on)).filter(|(_, on)| !**on).map(|(r, _)| *r).collect();
        for (_, from, to) in walk.iter().flat_map(|w| &w.wraps) {
            reps.extend(self.typer.arrow_reps(&env.scope, from));
            reps.extend(self.typer.arrow_reps(&env.scope, to));
        }
        // (an array written out is made of what is in it, and of no list)
        if let Some(items) = self.array_literal(&head, &args) {
            reps.extend(items.iter().map(|item| self.typer.rep_of(&env.scope, item)));
        }
        // (of a variable or a method it is not known how many it takes, but
        // that what it gives for these is a function)
        let waits = match self.takes(env, &head).and_then(|n| n.checked_sub(args.len())).filter(|n| *n > 0) {
            None => walk.as_ref().filter(|w| w.waits && self.reads(&head)).map(|_| 1),
            more => more,
        };
        if let Some(n) = waits {
            let (rest, result) = self.typer.function_params(&env.scope, c, n);
            reps.extend(rest.into_iter().filter(|(_, former, ..)| former.is_none()).map(|(r, ..)| r));
            reps.push(result);
        } else if matches!(&*head, Core::Opaque(u, _) if self.natives.get(u).is_some_and(|n| reads_stored(n.native))) {
            reps.push(self.typer.rep_of(&env.scope, c));
        }
        if let Some(r) = reps.into_iter().find(|r| self.opens(env, *r)) {
            return self.opened_after(env, c, r, k);
        }
        // a record whose fields that are types the function is told of, and
        // which is computed: bound first, for those to be read off it
        if let Some(i) = self.read_first(env, &head, &args) {
            let j = args[..i].iter().position(|a| self.computed(env, a)).unwrap_or(i);
            return self.bound_first(env, &head, &args, j, j == i, k);
        }
        // a function given that takes or gives what `head` is told is `any`:
        // one of `any` that does the same, bound first, after what is
        // computed before it
        if let Some((i, from, to)) = walk.as_ref().and_then(|w| w.wraps.first().cloned()) {
            if let Some(j) = args[..i].iter().position(|a| self.computed(env, a)) {
                return self.bound_first(env, &head, &args, j, false, k);
            }
            let c2 = self.typer.with_argument(&head, &args, i);
            return self.atom(
                env,
                &args[i],
                Box::new(move |this, p| match this.converted(env, p, &from, &to) {
                    Some(q) => {
                        let v = this.name("f");
                        this.converted.insert(v.clone());
                        let takes = this.takes_of(env, &to);
                        this.converted_takes.insert(v.clone(), takes);
                        let mut inner = env.clone();
                        inner.scope = this.typer.bind_value(&env.scope, "given", &from);
                        inner.slots.push_back(Slot::Var(v.clone(), Rep::Ptr));
                        let s = this.application(&inner, &c2, k);
                        Statement::Cut(q, Consumer::MuTilde(Binder { name: v, rep: Rep::Ptr }, Box::new(s)))
                    }
                    None => Statement::Error("not lowered".into()),
                }),
            );
        }
        if self.gives_any(env, &head, &args, walk.as_ref()) != self.takes_any(&k) {
            let r = self.typer.rep_of(&env.scope, c);
            if self.opens(env, r) {
                return self.opened_after(env, c, r, k);
            }
        }
        // given only some of its arguments, where what comes after a type
        // still to come is of it, or what it gives is of one it was told is
        // `any`: a function of the program's own that is given the rest
        if let Some(n) = waits {
            let (rest, result) = self.typer.function_params(&env.scope, c, n);
            let unknown = rest.iter().any(|(r, former, ..)| former.is_none() && r.is_unknown());
            let gives = matches!(&*head, Core::Opaque(u, _) if self.ops.contains_key(u) || self.natives.contains_key(u)) && result.is_unknown();
            if unknown || gives || walk.as_ref().is_some_and(|w| w.waits) {
                if let Some(whole) = self.typer.expanded(&env.scope, c, &head, &args) {
                    let whole = self.given_moved(env, &whole, 0);
                    return self.term(env, &whole, k);
                }
            }
        }
        if let Some((ty, by)) = walk.as_ref().and_then(|w| Some((w.spoiled.as_ref()?, w.by.as_ref()))) {
            self.not_lowered(&match matches!(&*head, Core::Opaque(u, _) if self.ctors.contains_key(u)) {
                true => holds(&head.to_string(), ty, by),
                false => format!("{head} is given the type {ty}, which computes, and takes or gives a value of what it makes inside another, where how it is represented is not told (one that takes a type, `{{a : Type}} ->`, in place of the family is told, given what `{ty}` makes; so is one written for `{ty}` itself)"),
            });
        }
        if walk.as_ref().is_some_and(|w| w.waits) {
            self.not_lowered("a function that is given a type that computes is given only some of its arguments");
        }
        let k = match (self.gives_any(env, &head, &args, walk.as_ref()), self.takes_any(&k)) {
            (true, false) => {
                let rep = self.rep_of(env, c);
                self.from_any(env, &rep, k)
            }
            (false, true) => self.given_any(env, c, k),
            _ => k,
        };
        let wants: Vec<bool> = walk.map(|w| w.args.iter().map(|r| *r == typer::Rep::Any).collect()).unwrap_or_default();
        self.applied(env, c, &head, &args, &wants, k)
    }

    /// How many arguments `head` takes at once, if it is no value that takes
    /// them one at a time.
    fn takes(&mut self, env: &Env, head: &Rc<Core>) -> Option<usize> {
        match &**head {
            Core::Prim(_) => Some(2),
            Core::Var(i, _) => match env.slots.get(env.slots.len().checked_sub(i + 1)?)? {
                Slot::Def(_, params) => Some(params.len()),
                Slot::Prim(_) => Some(2),
                _ => None,
            },
            Core::Opaque(u, _) => {
                if let Some(c) = self.ctors.get(u) {
                    return Some(c.params + c.fields);
                }
                if let Some(o) = self.ops.get(u) {
                    return Some(o.erased + o.arity);
                }
                if let Some(n) = self.natives.get(u) {
                    return Some(n.params + n.native.arity() + n.native.proofs());
                }
                let mut c = self.recs.get(u)?.core.clone();
                let mut n = 0;
                while let Some((_, _, _, body)) = lambda(&c) {
                    (c, n) = (body, n + 1);
                }
                Some(n)
            }
            _ => None,
        }
    }

    /// Whether a function is there, or is read off a record and nothing is
    /// done for it: a variable, `d.un`.
    fn reads(&self, head: &Rc<Core>) -> bool {
        let Core::Opaque(u, _) = &**head else { return typer::is_read(head) };
        let Some(mut c) = self.recs.get(u).map(|r| r.core.clone()) else { return false };
        while let Some((_, _, _, body)) = lambda(&c) {
            c = body;
        }
        matches!(&*c, Core::Case(..) | Core::Runtime(..)) && typer::is_read(&c)
    }

    /// Whether `head` takes its argument at `i` as `any` whatever it is of.
    fn takes_held(&mut self, env: &Env, head: &Rc<Core>, i: usize) -> bool {
        let held = |params: &[Param]| params.get(i) == Some(&Param::Held);
        match &**head {
            Core::Var(v, _) => matches!(env.slots.get(env.slots.len().saturating_sub(v + 1)), Some(Slot::Def(_, params)) if held(params)),
            Core::Opaque(u, _) => {
                if let Some(c) = self.ctors.get(u) {
                    let params = c.params;
                    return i.checked_sub(params).is_some_and(|f| self.unknown_fields(*u).get(f) == Some(&true));
                }
                if let Some(o) = self.ops.get(u) {
                    let erased = o.erased;
                    return i.checked_sub(erased).is_some_and(|f| self.op_boxes(*u).0.get(f) == Some(&true));
                }
                if self.local.contains_key(u) {
                    return self.lifted.get(u).is_some_and(|(_, params, captured)| params.get(captured.len() + i) == Some(&Param::Held));
                }
                self.rec_params(*u).is_some_and(|params| held(&params))
            }
            _ => false,
        }
    }

    /// Whether an argument has something to compute.
    fn computed(&mut self, env: &Env, a: &Rc<Core>) -> bool {
        !typer::is_there(a) && self.typer.type_args(&env.scope, a).is_none()
    }

    /// The first argument that is a record `head` is to be told the types in,
    /// where they are in what computes it and nothing else: what an unknown
    /// function gives.
    fn read_first(&mut self, env: &Env, head: &Rc<Core>, args: &[Rc<Core>]) -> Option<usize> {
        if matches!(&**head, Core::Opaque(u, _) if self.ctors.contains_key(u)) {
            return None;
        }
        (0..args.len()).find(|i| {
            let a = &args[*i];
            if !self.computed(env, a) {
                return false;
            }
            let Some((ctor, fields)) = self.typer.type_of(&env.scope, a).and_then(|t| self.typer.record_type_fields(&t)) else { return false };
            fields.iter().any(|(f, _)| self.typer.field_rep(&env.scope, a, ctor, *f).is_unknown())
        })
    }

    /// `head` applied to `args`, the one at `j` computed first into a
    /// variable, which types know nothing of but its own (`plain`), or know
    /// as what it is.
    fn bound_first(&mut self, env: &Env, head: &Rc<Core>, args: &[Rc<Core>], j: usize, plain: bool, k: Consumer) -> Statement {
        let c = self.typer.with_argument(head, args, j);
        let r = self.typer.rep_of(&env.scope, &args[j]);
        let told = self.settled(env, r);
        let as_any = told.is_none();
        let (binder, slot) = self.holding("v", told);
        let mut inner = env.clone();
        inner.scope = match self.typer.type_of(&env.scope, &args[j]).filter(|_| plain) {
            Some(ty) => self.typer.bind_value(&env.scope, "given", &ty),
            None => self.typer.define(&env.scope, "given", &args[j]),
        };
        inner.slots.push_back(slot);
        let rest = self.application(&inner, &c, k);
        self.bound_to(env, &args[j], binder, as_any, rest)
    }

    /// What `head` is given and gives back (see [`Typer::walk`]).
    fn walk(&mut self, env: &Env, head: &Rc<Core>, args: &[Rc<Core>]) -> Option<typer::Walk> {
        let converted: Vec<bool> = args.iter().map(|a| matches!(value_var(env, a), Some(v) if self.converted.contains(&v))).collect();
        self.typer.walk(&env.scope, &|l| there(env, l), &converted, head, args)
    }

    /// The function `p`, of type `from` (in `env`), as one of type `to`,
    /// which is the same but that some of what it takes or gives is `any` in
    /// one and not in the other (see [`Typer::walk`]): an object that takes
    /// what `to` does, gives `p` what that is, and the same of what comes
    /// back. What one is of may be told by another before it, `Of b` by the
    /// `b`, so what it does with all of them is a `def`, which is asked how
    /// each is represented as any is. `None`, with the program refused,
    /// where that is not told.
    /// How a function of type `ty` takes its first two values, as
    /// [`Self::converted`] binds them.
    fn takes_of(&mut self, env: &Env, ty: &Rc<Value>) -> Vec<Rep> {
        let (mut scope, mut t, mut out) = (env.scope.clone(), ty.clone(), Vec::new());
        while out.len() < 2 {
            let Some((name, _, dom, cod)) = self.typer.arrow(&scope, &t) else { break };
            let r = self.typer.rep(&scope, &dom);
            out.push(self.settled(env, r).unwrap_or(Rep::Any));
            scope = self.typer.bind_value(&scope, &name, &dom);
            t = cod;
        }
        out
    }

    fn converted(&mut self, env: &Env, p: Producer, from: &Rc<Value>, to: &Rc<Value>) -> Option<Producer> {
        let symbol = self.generic_symbol();
        let mut uses = Uses::default();
        for ty in [from, to] {
            uses.values.extend(self.typer.variables_in(ty).into_iter().filter(|l| there(env, *l)));
        }
        uses.values.extend(self.learned.wants.get(&Owner::Part(Rc::new(symbol.clone()))).into_iter().flatten());
        let mut inside = self.enclosed(env, uses, &symbol, None);
        let f = self.name("f");
        // each argument: its variable, what it is of as `p` takes it, and as
        // this does; and what binds it, in the `def` and in the object
        let (mut from, mut to) = (from.clone(), to.clone());
        let mut taken: Vec<Option<(String, Rc<Value>, Rc<Value>)>> = Vec::new();
        let (mut inner, mut binders) = (Vec::new(), Vec::new());
        let mut out = env.clone();
        while let (Some((name, erased, dom, cod)), Some((_, _, dom2, cod2))) = (self.typer.arrow(&out.scope, &from), self.typer.arrow(&out.scope, &to)) {
            let x = self.name(&name);
            let r = self.typer.rep(&out.scope, &dom2);
            let Some(given) = self.settled(&out, r) else {
                let text = self.typer.value_text(&out.scope, &dom2);
                self.refuse(&out, &text, r);
                return None;
            };
            let slot = if erased {
                // (`()`, or one given by what takes this for a function
                // that uses it: `()` is passed on)
                taken.push(None);
                binders.push(Binder { name: x, rep: erased_as(given) });
                inside.env.erased.push(inside.env.slots.len());
                Slot::Erased
            } else {
                let rep = self.renamed(&mut inside, env, &given);
                inner.push(Binder { name: x.clone(), rep: rep.clone() });
                binders.push(Binder { name: x.clone(), rep: given });
                taken.push(Some((x.clone(), dom.clone(), dom2)));
                Slot::Var(x, rep)
            };
            out.scope = self.typer.bind_value(&out.scope, &name, &dom);
            out.slots.push_back(Slot::Erased);
            inside.env.scope = out.scope.clone();
            inside.env.slots.push_back(slot);
            (from, to) = (cod, cod2);
        }
        let (at, mut params, rep_vars) = (inside.env, inside.params, inside.rep_vars);
        params.push(Binder { name: f.clone(), rep: Rep::Ptr });
        params.extend(inner);
        // what is to be worked out of what it is given, each in turn
        let mut reps: Vec<typer::Rep> = Vec::new();
        for (_, dom, dom2) in taken.iter().flatten() {
            if self.typer.arrow(&at.scope, dom).is_none() {
                reps.extend([self.typer.rep(&at.scope, dom), self.typer.rep(&at.scope, dom2)]);
            }
        }
        reps.extend([self.typer.rep(&at.scope, &from), self.typer.rep(&at.scope, &to)]);
        let mut keys: Vec<typer::Rep> = Vec::new();
        for r in reps {
            if !keys.contains(&r) && self.opens(&at, r) {
                keys.push(r);
            }
        }
        let mut fine = true;
        let mut body = |this: &mut Self, at2: &Env, k: Consumer| {
            let mut given = Vec::new();
            let mut out_of = Vec::new();
            let mut bound = Vec::new();
            for taken in &taken {
                let Some((x, dom, dom2)) = taken else {
                    given.push(Producer::Unit);
                    continue;
                };
                let (here, there) = (this.typer.rep(&at2.scope, dom), this.typer.rep(&at2.scope, dom2));
                let (takes_any, is_any) = (here == typer::Rep::Any, there == typer::Rep::Any);
                let x = x.clone();
                given.push(if this.typer.arrow(&at2.scope, dom).is_some() {
                    match this.typer.same(dom, dom2) {
                        true => Producer::Var(x),
                        false => match this.converted(at2, Producer::Var(x), dom2, dom) {
                            Some(p @ Producer::Mu(..)) => {
                                let g = this.name("g");
                                bound.push((g.clone(), Rep::Ptr, p));
                                Producer::Var(g)
                            }
                            Some(p) => p,
                            None => {
                                fine = false;
                                Producer::Unit
                            }
                        },
                    }
                } else if takes_any == is_any {
                    Producer::Var(x)
                } else if is_any {
                    let rep = this.rep_told(at2, here, dom);
                    let y = this.name("v");
                    out_of.push((x, Binder { name: y.clone(), rep }));
                    Producer::Var(y)
                } else {
                    let rep = this.rep_told(at2, there, dom2);
                    this.to_any(at2, Producer::Var(x), &rep, &mut bound)
                });
            }
            let mut after = this.returned(at2, &from, &to, k);
            let mut heads: Vec<String> = (1..given.len()).map(|_| this.name("g")).collect();
            while let Some(y) = given.pop() {
                let head = heads.pop().unwrap_or_else(|| f.clone());
                let s = Statement::Cut(Producer::Var(head.clone()), Consumer::Method("apply".into(), vec![y], vec![after]));
                after = Consumer::MuTilde(Binder { name: head, rep: Rep::Ptr }, Box::new(s));
            }
            let Consumer::MuTilde(_, s) = after else { unreachable!("a function takes something") };
            let mut s = binding(bound, *s);
            for (x, y) in out_of.into_iter().rev() {
                s = this.taken_out(at2, x, y, s);
            }
            s
        };
        let def = if keys.is_empty() {
            self.finished_with(&symbol, &at, params, rep_vars, None, (false, false), &mut |this, k| body(this, &at, k))
        } else {
            // (a `def` binds how they are held: this one works that out, and
            // calls one that is told)
            let told = symbol.child("#of");
            let (mut at2, mut params2, mut rep_vars2) = (at.clone(), params.clone(), rep_vars.clone());
            for r in &keys {
                self.bind_key(&mut at2, *r, &mut params2, &mut rep_vars2);
            }
            let def = self.finished_with(&told, &at2, params2, rep_vars2, None, (false, false), &mut |this, k| body(this, &at2, k));
            self.defs.push(def);
            let passed: Vec<Producer> = params.iter().map(|b| Producer::Var(b.name.clone())).collect();
            self.finished_with(&symbol, &at, params, rep_vars, None, (false, false), &mut |this, k| {
                let mut bound = Vec::new();
                let mut all = passed.clone();
                for r in &keys {
                    all.push(this.descriptor_of(&at, *r, &mut bound));
                }
                binding(bound, Statement::Call(told.clone(), all, vec![k]))
            })
        };
        self.defs.push(def);
        if !fine {
            return None;
        }
        // the object: one `apply` for each, the last calling it
        let mut all = inside.given;
        all.push(p);
        all.extend(taken.iter().flatten().map(|(x, ..)| Producer::Var(x.clone())));
        let k = self.name("k");
        let (mut body, mut cont, mut row) = (Statement::Call(symbol, all, vec![Consumer::Var(k.clone())]), k, None);
        let mut object = None;
        for b in binders.into_iter().rev() {
            if let Some(inner) = object.take() {
                cont = self.name("k");
                body = Statement::Cut(inner, Consumer::Var(cont.clone()));
                row = Some(EffectRow::default());
            }
            object = Some(Producer::Cocase(vec![Method { name: "apply".into(), params: vec![b], conts: vec![cont.clone()], row: row.clone(), body: body.clone() }]));
        }
        object
    }

    /// `rep`, of a variable of `env`'s, as what is being made a `def` of its
    /// own has it.
    fn renamed(&mut self, to: &mut Enclosed, env: &Env, rep: &Rep) -> Rep {
        let Rep::Var(a) = rep else { return rep.clone() };
        if let Some(a) = to.rep_names.get(a) {
            return Rep::Var(a.clone());
        }
        match self.descriptor_named(env, a) {
            Some(Producer::Var(d)) => Rep::Var(self.carried(to, &d, a).1),
            _ => unreachable!("what binds a representation variable binds its descriptor"),
        }
    }

    /// What gives `k` a value as one of type `to`, given it as one of type
    /// `from`: what a function made another gives back (see
    /// [`Self::converted`]).
    fn returned(&mut self, env: &Env, from: &Rc<Value>, to: &Rc<Value>, k: Consumer) -> Consumer {
        let (here, there) = (self.typer.rep(&env.scope, from), self.typer.rep(&env.scope, to));
        match (here == typer::Rep::Any, there == typer::Rep::Any) {
            (false, true) => {
                let rep = self.rep_told(env, here, from);
                if rep == Rep::Any {
                    return k;
                }
                let v = self.name("v");
                let mut bound = Vec::new();
                let p = self.to_any(env, Producer::Var(v.clone()), &rep, &mut bound);
                Consumer::MuTilde(Binder { name: v, rep }, Box::new(binding(bound, Statement::Cut(p, k))))
            }
            (true, false) => {
                let rep = self.rep_told(env, there, to);
                self.from_any(env, &rep, k)
            }
            _ => k,
        }
    }

    /// The representation `r` of a value of type `ty`, which has to be
    /// known.
    fn rep_told(&mut self, env: &Env, r: typer::Rep, ty: &Rc<Value>) -> Rep {
        self.settled(env, r).unwrap_or_else(|| {
            let ty = self.typer.value_text(&env.scope, ty);
            self.refuse(env, &ty, r);
            Rep::Any
        })
    }

    /// A function that only types use, and so is not kept, which working a
    /// type out when the program runs calls: a `def` of what it does.
    fn only_in_types(&mut self, u: usize) -> Option<(Symbol, Rc<Vec<Param>>)> {
        if let Some(known) = self.in_types.get(&u) {
            return known.clone();
        }
        let made = self.typer.family(u).zip(self.symbol(u)).map(|(c, symbol)| {
            let env = self.levels[0].clone();
            (c.clone(), env.clone(), symbol.child("#told"), Rc::new(self.params_of(&env, &c, None)))
        });
        self.in_types.insert(u, made.as_ref().map(|(_, _, symbol, params)| (symbol.clone(), params.clone())));
        let (c, env, symbol, params) = made?;
        let outer = std::mem::take(&mut self.frames);
        let def = self.def(&symbol, &env, &c, None);
        self.frames = outer;
        self.defs.push(def);
        Some((symbol, params))
    }

    /// Whether what `head` applied to `args` gives is `any`: what a
    /// variable that holds it so has, what an operation gives that is
    /// declared to, and what is of a type `head` is told is (`walk`).
    fn gives_any(&mut self, env: &Env, head: &Rc<Core>, args: &[Rc<Core>], walk: Option<&typer::Walk>) -> bool {
        match &**head {
            Core::Var(..) if args.is_empty() => self.held(env, head).is_some(),
            Core::Opaque(u, _) if self.ops.get(u).is_some_and(|o| args.len() == o.erased + o.arity) => self.op_boxes(*u).1,
            _ => walk.is_some_and(|w| w.result == typer::Rep::Any),
        }
    }

    /// The rest of [`Self::application`]: `head` applied to `args`, each
    /// that `wants` says is wanted as `any` given as that.
    fn applied(&mut self, env: &Env, c: &Rc<Core>, head: &Rc<Core>, args: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        match &**head {
            Core::Prim(p) => return self.prim(env, c, *p, args, k),
            Core::Var(i, _) => {
                let slot = env.slots.get(env.slots.len().saturating_sub(i + 1)).cloned();
                match slot {
                    Some(Slot::Prim(p)) => return self.prim(env, c, p, args, k),
                    Some(Slot::Def(s, _)) if args.len() == 2 && int_comparison(&s).is_some() => {
                        return self.compared(env, int_comparison(&s).unwrap_or("eq"), args, k);
                    }
                    Some(Slot::Def(s, params)) => return self.call(env, c, s, &params, args, wants, k),
                    // (resumed and applied to more, `k s s` in a handler
                    // giving back a function: what it is resumed with is
                    // boxed all the same)
                    Some(Slot::Resume(r)) if args.len() > 1 && self.boxed_resumes.contains(&r) => {
                        let rest = args[1..].to_vec();
                        return self.atom_as_any(
                            env,
                            &args[0],
                            Box::new(move |this, v| {
                                let g = this.name("g");
                                let then = this.apply_args(env, Producer::Var(g.clone()), &rest, &[], k);
                                let after = Consumer::MuTilde(Binder { name: g, rep: Rep::Ptr }, Box::new(then));
                                Statement::Cut(Producer::Var(r), Consumer::Method("apply".into(), vec![v], vec![after]))
                            }),
                        );
                    }
                    Some(Slot::Resume(r)) if args.len() == 1 => {
                        let boxed = self.boxed_resumes.contains(&r);
                        return self.gathered(
                            env,
                            &[(args[0].clone(), boxed)],
                            Vec::new(),
                            Box::new(move |_, vs| Statement::Cut(Producer::Var(r), Consumer::Method("resume".into(), vs, vec![k]))),
                        );
                    }
                    _ => {}
                }
            }
            Core::Opaque(u, name) => {
                if let Some(info) = self.ctors.get(u).cloned() {
                    return self.construct(env, *u, &info, (c, args, wants), k);
                }
                if let Some(info) = self.ops.get(u).cloned() {
                    return self.perform(env, c, *u, &info, (args, wants), k);
                }
                if let Some(info) = self.natives.get(u).copied() {
                    return self.native(env, c, info, args, wants, k);
                }
                if self.local.contains_key(u) {
                    let Some((s, params, captured)) = self.lift(*u, env) else {
                        return Statement::Error(name.to_string());
                    };
                    // what it captured, from where it is used, first
                    let mut all: Vec<Rc<Core>> =
                        captured.iter().map(|&lvl| Rc::new(Core::Var(env.slots.len() - 1 - lvl, "captured".into()))).collect();
                    all.extend(args.iter().cloned());
                    let wants: Vec<bool> = captured.iter().map(|_| false).chain(wants.iter().copied()).collect();
                    return self.call(env, c, s, &params, &all, &wants, k);
                }
                if let Some(op) = self.symbol(*u).as_ref().and_then(int_comparison).filter(|_| args.len() == 2) {
                    return self.compared(env, op, args, k);
                }
                if let Some(params) = self.rec_params(*u) {
                    let s = self.symbol(*u).unwrap_or_else(|| Symbol::idyll("", name));
                    return self.call(env, c, s, &params, args, wants, k);
                }
                if let Some((s, params)) = self.only_in_types(*u) {
                    return self.call(env, c, s, &params, args, wants, k);
                }
                // (nothing here defines it: a type former, or a definition
                // of a package the program was not linked with)
                self.not_lowered(&format!("{name}, a type or a definition not linked, is used as a value"));
                return Statement::Error(name.to_string());
            }
            _ => {}
        }
        // a variable alone: as it is held where that is `any`, as `k` takes
        // it so, or as it is known to be here
        if let (Core::Var(i, _), true) = (&**head, args.is_empty()) {
            if let Some(Slot::Var(v, held)) = env.slots.get(env.slots.len().saturating_sub(i + 1)).cloned() {
                let k = self.known_as(env, head, &held, k);
                return Statement::Cut(Producer::Var(v), k);
            }
        }
        // a function of the `def`'s given two values at once, `f x y`
        if let Some(v) = self.paired(env, head) {
            return self.apply_pair(env, Producer::Var(v), args, wants, k);
        }
        // a value applied one argument at a time
        let Some(f) = self.value(env, head) else {
            let fv = self.name("f");
            let rep = Rep::Ptr;
            let rest = self.apply_args(env, Producer::Var(fv.clone()), args, wants, k);
            return self.term(env, head, Consumer::MuTilde(Binder { name: fv, rep }, Box::new(rest)));
        };
        self.apply_args(env, f, args, wants, k)
    }

    /// `p`, of representation `rep`, as `any` holds it: a pointer or a
    /// string as it is, and a word in a box, which Cut's `any` has none of
    /// its own for (`docs/CUT.md`, open question 2).  What a representation
    /// variable is, its descriptor says when the program runs: what it makes
    /// of it is `bound` to a name, for what uses it to come after.
    fn to_any(&mut self, env: &Env, p: Producer, rep: &Rep, bound: &mut Bound) -> Producer {
        match rep {
            Rep::Any | Rep::Ptr | Rep::Str => self.kept(p, rep, bound),
            Rep::Var(a) => {
                let Some(d) = self.descriptor_named(env, a) else { return p };
                let (k, b, u, v) = (self.name("k"), self.name("b"), self.name("u"), self.name("u"));
                let boxed = Producer::Con(self.box_ctor(), vec![p.clone()]);
                let to = |p: Producer| Statement::Cut(p, Consumer::Var(k.clone()));
                // (one that is a pointer, bound again as `any`, which it is)
                let w = self.name("v");
                let as_it_is = Consumer::MuTilde(Binder { name: w.clone(), rep: Rep::Any }, Box::new(to(Producer::Var(w))));
                let body = is_pointer(d, b, (u, to(boxed)), (v, Statement::Cut(p, as_it_is)));
                let made = self.name("v");
                bound.push((made.clone(), Rep::Any, Producer::Mu(k.clone(), Box::new(body))));
                Producer::Var(made)
            }
            _ => Producer::Con(self.box_ctor(), vec![p]),
        }
    }

    /// What gives `k` a value of representation `rep`, given it as `any`
    /// holds it: see [`Self::to_any`].
    fn from_any(&mut self, env: &Env, rep: &Rep, k: Consumer) -> Consumer {
        match rep {
            Rep::Any | Rep::Ptr | Rep::Str => self.plainly(rep, k),
            Rep::Var(a) => {
                let Some(d) = self.descriptor_named(env, a) else { return k };
                let (x, j, b, u, v) = (self.name("x"), self.name("j"), self.name("b"), self.name("u"), self.name("u"));
                let (held, whole) = (self.name("v"), self.name("v"));
                let arm = Arm {
                    ctor: Some(self.box_ctor()),
                    fields: vec![Binder { name: held.clone(), rep: rep.clone() }],
                    body: Statement::Cut(Producer::Var(held), Consumer::Var(j.clone())),
                };
                let boxed = Statement::Cut(Producer::Var(x.clone()), Consumer::Case(vec![arm]));
                let as_it_is = Statement::Cut(
                    Producer::Var(x.clone()),
                    Consumer::MuTilde(Binder { name: whole.clone(), rep: rep.clone() }, Box::new(Statement::Cut(Producer::Var(whole), Consumer::Var(j.clone())))),
                );
                let body = is_pointer(d, b, (u, boxed), (v, as_it_is));
                Consumer::MuTilde(Binder { name: x, rep: Rep::Any }, Box::new(Statement::Cut(Producer::Mu(j, Box::new(body)), k)))
            }
            // (there is one, in a box or not: see `Typer::rep`)
            Rep::Unit => {
                let u = self.name("u");
                Consumer::MuTilde(Binder { name: u, rep: Rep::Any }, Box::new(Statement::Cut(Producer::Unit, k)))
            }
            _ => self.unboxing(rep.clone(), k),
        }
    }

    /// The descriptor of a representation as `env` has it.
    fn descriptor_shown(&self, env: &Env, rep: &Rep) -> Producer {
        match rep {
            Rep::Var(a) => self.descriptor_named(env, a).expect("what binds one binds its descriptor"),
            rep => Producer::Desc(rep.clone()),
        }
    }

    /// The descriptor of the representation variable `a`, where it has one.
    fn descriptor_named(&self, env: &Env, a: &str) -> Option<Producer> {
        let of_slot = env.slots.iter().find_map(|s| match s {
            Slot::TypeVar(Some(d), b) if b == a => Some(d.clone()),
            _ => None,
        });
        let of_key = || {
            env.keys.iter().find(|k| k.2 == a).map(|k| k.1.clone())
        };
        of_slot.or_else(|| env.fields.iter().find(|f| f.3 == a).and_then(|f| f.2.clone())).or_else(of_key).map(Producer::Var)
    }

    /// `f a b ..`, `f` a value: `<f | apply(a; μ̃ g. <g | apply(b; k)>)>`.
    /// An argument that is a type is its descriptor, whatever its grade, as
    /// a method for a type parameter takes one; another that is erased is
    /// `()`: a function of one is an object too (see [`Self::closure`]).
    fn apply_args(&mut self, env: &Env, f: Producer, args: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        let Some((first, rest)) = args.split_first() else { return Statement::Cut(f, k) };
        let (as_any, wants) = wants.split_first().map_or((false, &[][..]), |(w, ws)| (*w, ws));
        let (a, erased) = match &**first {
            Core::Runtime(Note::Erased, a) => (a, true),
            _ => (first, false),
        };
        if let Some(n) = self.typer.type_args(&env.scope, a) {
            let mut bound = Vec::new();
            let ds = match (as_any, n) {
                (true, 0) => vec![Producer::Desc(Rep::Any)],
                (true, _) => vec![Producer::Desc(Rep::Any), Producer::Int(-1)],
                _ => self.descriptors(env, a, n, &mut bound),
            };
            let s = self.apply_one(env, f, ds, rest, wants, k);
            return binding(bound, s);
        }
        if erased {
            return self.apply_one(env, f, vec![Producer::Unit], rest, wants, k);
        }
        let then: Then<'_, Self, Producer> = Box::new(move |this, a| this.apply_one(env, f, vec![a], rest, wants, k));
        if as_any {
            return self.atom_as_any(env, first, then);
        }
        self.atom(env, first, then)
    }

    fn apply_one(&mut self, env: &Env, f: Producer, given: Vec<Producer>, rest: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        if rest.is_empty() {
            return Statement::Cut(f, Consumer::Method("apply".into(), given, vec![k]));
        }
        let g = self.name("g");
        let then = self.apply_args(env, Producer::Var(g.clone()), rest, wants, k);
        Statement::Cut(f, Consumer::Method("apply".into(), given, vec![Consumer::MuTilde(Binder { name: g, rep: Rep::Ptr }, Box::new(then))]))
    }

    /// What is passed for the type or type family `ty`, which takes `n`
    /// types: its descriptor, and for one that takes any, which of them what
    /// it makes is represented as (see [`Param::Family`]); with what has to
    /// be worked out first `bound`.
    fn descriptors(&mut self, env: &Env, ty: &Rc<Core>, n: usize, bound: &mut Bound) -> Vec<Producer> {
        let outer = self.telling.replace(self.typer.text(&env.scope, ty));
        let out = self.descriptors_of(env, ty, n, bound);
        self.telling = outer;
        out
    }

    fn descriptors_of(&mut self, env: &Env, ty: &Rc<Core>, n: usize, bound: &mut Bound) -> Vec<Producer> {
        if n == 0 {
            let (r, _) = self.typer.rep_of_former(&env.scope, ty);
            return vec![self.descriptor_of(env, r, bound)];
        }
        if let Some(l) = self.typer.bare_variable(&env.scope, ty) {
            if let Some(Slot::Family(d, w)) = env.slots.get(l) {
                return vec![Producer::Var(d.clone()), Producer::Var(w.clone())];
            }
        }
        let (r, own) = self.typer.rep_of_former(&env.scope, ty);
        let (d, w) = self.which(env, r, &own, bound);
        vec![d, w]
    }

    /// How something represented as `r` is, where each of `own` is a type
    /// not given yet: a descriptor, and -1; or the place of the one it is
    /// as.
    fn which(&mut self, env: &Env, r: typer::Rep, own: &[usize], bound: &mut Bound) -> (Producer, Producer) {
        if let typer::Rep::Var(l) = r {
            if let Some(i) = own.iter().position(|o| *o == l) {
                return (Producer::Desc(Rep::Ptr), Producer::Int(i as i64));
            }
        }
        if let typer::Rep::Of(of) = r {
            let (l, args) = self.typer.applied(of);
            if self.typer.told_by(r).iter().any(|l| own.contains(l)) {
                let Some(Slot::Family(d, w)) = env.slots.get(l).cloned() else {
                    return (self.untold(), Producer::Int(-1));
                };
                // `\a -> f (g a)`: as `g a` is, if what `f` makes is as what
                // it is given
                let each: Vec<(Producer, Producer)> = args.iter().map(|a| self.which(env, *a, own, bound)).collect();
                let (ds, ws) = each.into_iter().unzip();
                let d = self.chosen(Producer::Var(w.clone()), Producer::Var(d), ds, Rep::Desc, bound);
                let w = self.chosen(Producer::Var(w), Producer::Int(-1), ws, Rep::I64, bound);
                return (d, w);
            }
        }
        (self.descriptor_of(env, r, bound), Producer::Int(-1))
    }

    /// The one of `each` whose place `which` is, and `other` if it is none's,
    /// `bound` to a name of representation `rep`.
    fn chosen(&mut self, which: Producer, other: Producer, each: Vec<Producer>, rep: Rep, bound: &mut Bound) -> Producer {
        let k = self.name("k");
        let mut s = Statement::Cut(other, Consumer::Var(k.clone()));
        for (i, p) in each.into_iter().enumerate().rev() {
            let (b, u, v) = (self.name("b"), self.name("u"), self.name("u"));
            let branch = |u: String, s: Statement| Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(s));
            let found = Statement::Cut(p, Consumer::Var(k.clone()));
            let test = Statement::Prim("if".into(), vec![Producer::Var(b.clone())], vec![branch(u, s), branch(v, found)]);
            let is = Consumer::MuTilde(Binder { name: b, rep: Rep::Bool }, Box::new(test));
            s = Statement::Prim("eq".into(), vec![which.clone(), Producer::Int(i as i64)], vec![is]);
        }
        let x = self.name("d");
        bound.push((x.clone(), rep, Producer::Mu(k, Box::new(s))));
        Producer::Var(x)
    }

    /// The descriptor of what a family makes of some types, worked out from
    /// its own and theirs.
    fn made_of(&mut self, env: &Env, of: typer::Rep, bound: &mut Bound) -> Producer {
        let typer::Rep::Of(of) = of else { return self.untold() };
        let (l, args) = self.typer.applied(of);
        match env.slots.get(l).cloned() {
            Some(Slot::Family(d, w)) => {
                let each = args.iter().map(|a| self.descriptor_of(env, *a, bound)).collect();
                self.chosen(Producer::Var(w), Producer::Var(d), each, Rep::Desc, bound)
            }
            _ => self.untold(),
        }
    }

    /// The descriptor of `r`, how something of type `ty` is represented.
    fn descriptor_for(&mut self, env: &Env, ty: &str, r: typer::Rep, bound: &mut Bound) -> Producer {
        let outer = self.telling.replace(ty.into());
        let d = self.descriptor_of(env, r, bound);
        self.telling = outer;
        d
    }

    /// A descriptor that nothing tells: the program is refused.
    fn untold(&mut self) -> Producer {
        let ty = self.telling.clone().unwrap_or_else(|| "?".into());
        self.not_lowered(&format!("how a value of the type {ty} is represented is not told (given as a type, for an `{{a : Type}} ->`, and not by a family, it is)"));
        Producer::Desc(Rep::Any)
    }

    /// The descriptor of the type that the record at `lvl` holds as its field
    /// `i`, read off the record: one that came with no descriptor for it.
    fn read_off(&mut self, env: &Env, lvl: usize, i: usize, bound: &mut Bound) -> Producer {
        let record = Rc::new(Core::Var(env.slots.len() - 1 - lvl, self.typer.name_of(&env.scope, lvl)));
        let ty = self.typer.var_type(&env.scope, lvl);
        let read = self.typer.record_type_fields(&ty).and_then(|(ctor, _)| self.typer.field_of_record(&record, ctor, i));
        let Some(read) = read else { return self.untold() };
        let j = self.name("j");
        self.as_desc.insert(j.clone());
        let s = self.described(env, &read, Consumer::Var(j.clone()));
        let d = self.name("d");
        bound.push((d.clone(), Rep::Desc, Producer::Mu(j, Box::new(s))));
        Producer::Var(d)
    }

    /// The descriptor of a representation the typer gave, with what has to
    /// be worked out first `bound`.
    fn descriptor_of(&mut self, env: &Env, r: typer::Rep, bound: &mut Bound) -> Producer {
        match r {
            typer::Rep::Var(lvl) => match env.slots.get(lvl) {
                // (a record's field that is a type holds its descriptor)
                Some(Slot::TypeVar(Some(d), _) | Slot::Var(d, Rep::Desc)) => Producer::Var(d.clone()),
                _ => self.no_descriptor(env, r, lvl),
            },
            r if self.key(env, r).is_some() => Producer::Var(self.key(env, r).expect("just asked").0),
            typer::Rep::Field(lvl, i) => match env.fields.iter().find(|f| f.0 == lvl && f.1 == i) {
                Some((_, _, Some(d), _)) => Producer::Var(d.clone()),
                _ if self.tellable(env, r) => self.read_off(env, lvl, i, bound),
                _ => self.no_descriptor(env, r, lvl),
            },
            typer::Rep::Of(_) => self.made_of(env, r, bound),
            typer::Rep::Stuck(at) => match self.tellable(env, r) {
                true => self.describe(env, at, bound),
                false => self.untold(),
            },
            r => match self.settled(env, r) {
                Some(rep) => Producer::Desc(rep),
                None => self.untold(),
            },
        }
    }

    /// The descriptor of a type that the variable at `lvl` says, where
    /// nothing has it: the program is refused.
    fn no_descriptor(&mut self, env: &Env, r: typer::Rep, lvl: usize) -> Producer {
        // (there after all, where this was made a `def` of its own?)
        self.tellable(env, r);
        if self.telling.is_none() {
            self.telling = Some(self.typer.name_of(&env.scope, lvl));
            let d = self.untold();
            self.telling = None;
            return d;
        }
        self.untold()
    }

    /// A known function's arguments, as its parameters take them: each as
    /// `any` that `wants` says is wanted as that.
    fn arguments(&mut self, env: &Env, params: &[Param], args: &[Rc<Core>], wants: &[bool], rest: Then<'_, Self, Vec<Producer>>) -> Statement {
        let mut values: Vec<(usize, (Rc<Core>, bool))> = Vec::new();
        let mut bound = Vec::new();
        let mut descs: HashMap<usize, Vec<Producer>> = HashMap::new();
        // the descriptors that come after a record, for its fields that are types
        let mut after: HashMap<usize, Vec<Producer>> = HashMap::new();
        // the functions given two values at once that are made of others
        // here, with how those two are represented
        let mut paired: HashMap<usize, (Rep, Rep)> = HashMap::new();
        for (i, (p, a)) in params.iter().zip(args).enumerate() {
            match p {
                Param::Skip => {}
                // one of the caller's own, passed on as it is; a lambda of two
                // values, an object that takes both; anything else, one that
                // gives it one and then the other
                Param::Pair => {
                    if let Some(v) = self.paired(env, a) {
                        descs.insert(i, vec![Producer::Var(v)]);
                    } else if let Some(obj) = self.pair_closure(env, a) {
                        descs.insert(i, vec![obj]);
                    } else {
                        // (one made a function of `any`, as that takes them:
                        // see `Self::converted`)
                        let held: Vec<Rep> = match value_var(env, a).and_then(|v| self.converted_takes.get(&v).cloned()) {
                            Some(takes) => takes,
                            None => {
                                let (reps, _) = self.typer.function_params(&env.scope, a, 2);
                                reps.iter().map(|(r, ..)| self.settled(env, *r).unwrap_or(Rep::Any)).collect()
                            }
                        };
                        let mut held = held.into_iter();
                        let (x, y) = (held.next().unwrap_or(Rep::Any), held.next().unwrap_or(Rep::Any));
                        paired.insert(i, (x, y));
                        values.push((i, (a.clone(), false)));
                    }
                }
                Param::Desc | Param::Family => {
                    let ty = match &**a {
                        Core::Runtime(Note::Erased, t) => t.clone(),
                        _ => a.clone(),
                    };
                    let n = usize::from(*p == Param::Family);
                    // (one that computes, and is told to be `any`: what is of
                    // it is given so, see `Typer::walk`)
                    descs.insert(i, match (wants.get(i) == Some(&true), n) {
                        (true, 0) => vec![Producer::Desc(Rep::Any)],
                        (true, _) => vec![Producer::Desc(Rep::Any), Producer::Int(-1)],
                        _ => self.descriptors(env, &ty, n, &mut bound),
                    });
                }
                // (one that is `any` is an element of an array or a cell that a
                // native takes, held as it is there, and in no box)
                Param::Value(_) => values.push((i, (a.clone(), wants.get(i) == Some(&true)))),
                // (an operation has a place for an erased one all the same)
                Param::Held if matches!(**a, Core::Runtime(Note::Erased, _)) => {
                    let unit = self.to_any(env, Producer::Unit, &Rep::Unit, &mut bound);
                    descs.insert(i, vec![unit]);
                }
                Param::Held => values.push((i, (a.clone(), true))),
                // (its descriptor is of what is given, which the caller knows)
                Param::Keyed => {
                    let as_any = wants.get(i) == Some(&true);
                    let r = if as_any { typer::Rep::Any } else { self.typer.rep_of(&env.scope, a) };
                    let text = self.typer.type_text(&env.scope, a);
                    descs.insert(i, vec![self.descriptor_for(env, &text, r, &mut bound)]);
                    values.push((i, (a.clone(), as_any)));
                }
                Param::Dict(_, ctor, fields) => {
                    values.push((i, (a.clone(), false)));
                    let mut ds = Vec::new();
                    for f in fields {
                        let r = self.typer.field_rep(&env.scope, a, *ctor, *f);
                        let text = self.typer.type_text(&env.scope, a);
                        ds.push(self.descriptor_for(env, &text, r, &mut bound));
                    }
                    after.insert(i, ds);
                }
            }
        }
        let cores: Vec<(Rc<Core>, bool)> = values.iter().map(|(_, a)| a.clone()).collect();
        let positions: Vec<usize> = values.iter().map(|(i, _)| *i).collect();
        let n = params.len().min(args.len());
        // (the descriptors last: what a type is told by may stop, and the
        // arguments may do something first)
        self.gathered(
            env,
            &cores,
            Vec::new(),
            Box::new(move |this, ps| {
                let mut by_position: HashMap<usize, Producer> = positions.iter().copied().zip(ps).collect();
                let mut ordered = Vec::new();
                for i in 0..n {
                    ordered.extend(descs.remove(&i).unwrap_or_default());
                    ordered.extend(by_position.remove(&i).map(|p| match paired.remove(&i) {
                        Some((x, y)) => this.pair_of(p, x, y),
                        None => p,
                    }));
                    ordered.extend(after.remove(&i).unwrap_or_default());
                }
                let s = rest(this, ordered);
                binding(bound, s)
            }),
        )
    }

    /// The variable `c` is, if it is one of the `def`'s functions given two
    /// values at once ([`Param::Pair`]).
    fn paired(&self, env: &Env, c: &Rc<Core>) -> Option<String> {
        let Core::Var(i, _) = &**c else { return None };
        match env.slots.get(env.slots.len().checked_sub(i + 1)?)? {
            Slot::Var(v, _) if self.pairs.contains(v) => Some(v.clone()),
            _ => None,
        }
    }

    /// `f x y`, `f` a function given two values at once: both computed,
    /// then `<f | apply2(x, y; k)>`.
    fn apply_pair(&mut self, env: &Env, f: Producer, args: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        if args.len() != 2 {
            self.not_lowered("a function given two values at once is given another number");
            return Statement::Error("apply2".into());
        }
        let cores: Vec<(Rc<Core>, bool)> = args.iter().enumerate().map(|(i, a)| (a.clone(), wants.get(i) == Some(&true))).collect();
        self.gathered(env, &cores, Vec::new(), Box::new(move |_, ps| Statement::Cut(f, Consumer::Method("apply2".into(), ps, vec![k]))))
    }

    /// A lambda of two values, `\x y -> body`, as an object whose one
    /// method, `apply2`, takes both: `None` for one of a type, or of
    /// something erased.
    fn pair_closure(&mut self, env: &Env, c: &Rc<Core>) -> Option<Producer> {
        let (x, gx, tx, inner_lambda) = lambda(c)?;
        let (y, gy, ty, body) = lambda(&inner_lambda)?;
        // (each a value, the second's type as it is once the first is bound)
        let erased = |g: Option<Grade>| g.is_some_and(|g| g.is_zero());
        let first = match &tx {
            Some(t) => self.typer.bind(&env.scope, &x, t),
            None => self.typer.bind_unknown(&env.scope, &x),
        };
        let typed = |this: &mut Self, s: &Scope, t: &Option<Rc<Core>>| t.as_ref().is_some_and(|t| this.typer.type_binder(s, t).is_some());
        if erased(gx) || erased(gy) || typed(self, &env.scope, &tx) || typed(self, &first, &ty) {
            return None;
        }
        let mut inner = env.clone();
        let px = self.bind_method_param(&mut inner, &x, gx, tx.as_ref(), false);
        let py = self.bind_method_param(&mut inner, &y, gy, ty.as_ref(), false);
        let row = self.row(&inner, &body);
        let k = self.name("k");
        self.answered(&inner, &body, &k);
        let s = match lambda(&body) {
            Some(_) => {
                self.curried = Some(Rc::as_ptr(&body));
                let s = self.term(&inner, &body, Consumer::Var(k.clone()));
                self.curried = None;
                s
            }
            None => self.opened(&inner, &body, None, Consumer::Var(k.clone())),
        };
        Some(Producer::Cocase(vec![Method { name: "apply2".into(), params: vec![px, py], conts: vec![k], row, body: s }]))
    }

    /// A function `f`, given one value at a time, as one given two at once:
    /// `apply2(x, y; k) => <f | apply(x; μ̃ g. <g | apply(y; k)>)>`.
    fn pair_of(&mut self, f: Producer, x: Rep, y: Rep) -> Producer {
        let (xv, yv, k, g) = (self.name("x"), self.name("y"), self.name("k"), self.name("g"));
        let then = Statement::Cut(Producer::Var(g.clone()), Consumer::Method("apply".into(), vec![Producer::Var(yv.clone())], vec![Consumer::Var(k.clone())]));
        let body = Statement::Cut(
            f,
            Consumer::Method("apply".into(), vec![Producer::Var(xv.clone())], vec![Consumer::MuTilde(Binder { name: g, rep: Rep::Ptr }, Box::new(then))]),
        );
        let params = vec![Binder { name: xv, rep: x }, Binder { name: yv, rep: y }];
        Producer::Cocase(vec![Method { name: "apply2".into(), params, conts: vec![k], row: None, body }])
    }

    /// A top-level function called: with all its arguments, a call; with
    /// more, a call whose result is applied to the rest; with fewer, an
    /// object waiting for the rest.
    #[allow(clippy::too_many_arguments)]
    fn call(&mut self, env: &Env, whole: &Rc<Core>, s: Symbol, params: &Rc<Vec<Param>>, args: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        // (given only some, one that takes a function given two values at
        // once: a lambda that calls it with all, which gives it that)
        if args.len() < params.len() && params.contains(&Param::Pair) {
            let (head, all) = applied_to(whole);
            if let Some(expanded) = self.typer.expanded(&env.scope, whole, &head, &all) {
                let expanded = self.given_moved(env, &expanded, 0);
                return self.term(env, &expanded, k);
            }
            self.not_lowered("a function that takes one given two values at once, given only some of its arguments");
            return Statement::Error(s.to_string());
        }
        if args.len() < params.len() {
            return self.partial(env, whole, Head2::Call(s), params, (args, wants), k);
        }
        let (now, later) = args.split_at(params.len());
        let later = later.to_vec();
        let after: Vec<bool> = wants.iter().copied().skip(params.len()).collect();
        let params = params.clone();
        self.arguments(
            env,
            &params,
            now,
            wants,
            Box::new(move |this, ps| {
                if later.is_empty() {
                    Statement::Call(s, ps, vec![k])
                } else {
                    let r = this.name("r");
                    let then = this.apply_args(env, Producer::Var(r.clone()), &later, &after, k);
                    Statement::Call(s, ps, vec![Consumer::MuTilde(Binder { name: r, rep: Rep::Ptr }, Box::new(then))])
                }
            }),
        )
    }

    /// A partial application: its arguments computed, then an object that
    /// takes the rest one `apply` at a time, and then does it.  How each of
    /// those is represented, the partial application's type says; which of
    /// them `head` takes, its own `params` do.
    fn partial(&mut self, env: &Env, whole: &Rc<Core>, head: Head2, params: &[Param], (args, wants): (&[Rc<Core>], &[bool]), k: Consumer) -> Statement {
        let (given, rest) = params.split_at(args.len());
        let (remaining, result) = self.typer.function_params(&env.scope, whole, rest.len());
        self.arguments(
            env,
            given,
            args,
            wants,
            Box::new(move |this, given| {
                let obj = this.waiting(env, &head, given, rest, &remaining, result);
                Statement::Cut(obj, k)
            }),
        )
    }

    /// The object a partial application is: one `apply` for each parameter
    /// still to come (a descriptor for a type, `()` for one erased), the
    /// last doing what `head` does with all of them.  It waits for an erased
    /// one too: `arrayAt xs i` is a function of a proof, and reads nothing
    /// until it is given one.
    fn waiting(
        &mut self,
        env: &Env,
        head: &Head2,
        given: Vec<Producer>,
        params: &[Param],
        remaining: &[(typer::Rep, Option<usize>, bool, bool)],
        result: typer::Rep,
    ) -> Producer {
        if remaining.iter().any(|p| p.3) {
            self.errors.push("a partial application that waits for a record with fields that are types is not lowered yet".into());
        }
        // each `apply` still to come: what it binds
        let mut steps: Vec<Vec<(Rep, String)>> = Vec::new();
        for (r, former, erased, _) in remaining {
            match former {
                Some(0) => steps.push(vec![(Rep::Desc, self.name("a"))]),
                Some(_) => steps.push(vec![(Rep::Desc, self.name("a")), (Rep::I64, self.name("a"))]),
                None => {
                    let rep = self.settled(env, *r).unwrap_or_else(|| {
                        self.not_lowered("what is given only some of its arguments waits for one of a type that computes");
                        Rep::Any
                    });
                    steps.push(vec![(if *erased { erased_as(rep) } else { rep }, self.name("a"))]);
                }
            }
        }
        let k = self.name("k");
        // What `head` takes is what it was declared to, not what this use of
        // it is at: an erased `x : k` is not passed to it, though at `k =
        // Type` what is applied to is a descriptor. An operation has a place
        // for an erased argument all the same.
        let mut all = given;
        let mut bound = Vec::new();
        for ((param, step), (_, _, erased, _)) in params.iter().zip(&steps).zip(remaining) {
            match (param, step.as_slice()) {
                (Param::Skip, _) => {}
                (Param::Value(_), _) if *erased => all.push(Producer::Unit),
                (Param::Held, _) if *erased => all.push(self.to_any(env, Producer::Unit, &Rep::Unit, &mut bound)),
                // (a value of what a family makes goes after its descriptor)
                (Param::Keyed, [(rep, n)]) => {
                    all.push(self.descriptor_shown(env, rep));
                    all.push(Producer::Var(n.clone()));
                }
                (Param::Held, [(rep, n)]) => all.push(self.to_any(env, Producer::Var(n.clone()), rep, &mut bound)),
                _ => all.extend(step.iter().map(|(_, n)| Producer::Var(n.clone()))),
            }
        }
        let done = match head {
            Head2::Call(s) => Statement::Call(s.clone(), all, vec![Consumer::Var(k.clone())]),
            Head2::Con(s) => Statement::Cut(Producer::Con(s.clone(), all), Consumer::Var(k.clone())),
            Head2::Perform(s, any) => {
                let mut k = Consumer::Var(k.clone());
                if *any {
                    let rep = self.given_back(env, result);
                    k = self.from_any(env, &rep, k);
                }
                let k = self.untupled(s, k);
                Statement::Perform(s.clone(), all, k)
            }
            // (what was stored, bound as it is represented: see `native_prim`)
            Head2::Prim(op, true) => {
                let x = self.name("x");
                let rep = self.given_back(env, result);
                let give = Statement::Cut(Producer::Var(x.clone()), Consumer::Var(k.clone()));
                self.read_stored(op, all, Consumer::MuTilde(Binder { name: x, rep }, Box::new(give)))
            }
            Head2::Prim(op, false) => Statement::Prim(op.clone(), prim_args(op, all), vec![Consumer::Var(k.clone())]),
        };
        let done = binding(bound, done);
        // innermost first: the last parameter's object does it
        let (mut body, mut cont, mut obj) = (done, k, None);
        for step in steps.iter().rev() {
            let makes = obj.is_some() || matches!(head, Head2::Con(_));
            if let Some(inner) = obj.take() {
                let outer = self.name("k");
                body = Statement::Cut(inner, Consumer::Var(outer.clone()));
                cont = outer;
            }
            let params = step.iter().map(|(rep, n)| Binder { name: n.clone(), rep: rep.clone() }).collect();
            // each but the last only makes the next object, as a constructor
            // does; what the last calls is not known here
            let row = makes.then(EffectRow::default);
            obj = Some(Producer::Cocase(vec![Method { name: "apply".into(), params, conts: vec![cont.clone()], row, body: body.clone() }]));
        }
        obj.unwrap_or(Producer::Mu(cont, Box::new(body)))
    }

    /// How what is given only some of its arguments gives back is
    /// represented, which has to be known.
    fn given_back(&mut self, env: &Env, r: typer::Rep) -> Rep {
        self.settled(env, r).unwrap_or_else(|| {
            self.not_lowered("what gives a value of a type that computes is given only some of its arguments");
            Rep::Any
        })
    }

    /// One of the prelude's comparisons of `Int`s that is no primitive of
    /// Idyll's (`intGe x y`, written `if intLt x y then False else True`),
    /// given both its arguments: the runtime's primitive of the same test.
    /// Called as itself, it left a join point that the Cut back end's inliner
    /// does not fold, and every loop that tested so ran twice the calls.
    fn compared(&mut self, env: &Env, op: &str, args: &[Rc<Core>], k: Consumer) -> Statement {
        let op = op.to_string();
        self.atoms(env, args, Box::new(move |_, ps| Statement::Prim(op, ps, vec![k])))
    }

    fn prim(&mut self, env: &Env, whole: &Rc<Core>, p: Prim, args: &[Rc<Core>], k: Consumer) -> Statement {
        let op = match p {
            Prim::IntAdd => "add",
            Prim::IntMul => "mul",
            Prim::IntSub => "sub",
            Prim::IntDiv => "div",
            Prim::IntMod => "mod",
            Prim::IntLt => "lt",
            Prim::IntEq => "eq",
            // the runtime joins an array of strings
            Prim::StrAppend => CONCAT,
        };
        let rep = if p == Prim::StrAppend { Rep::Str } else { Rep::I64 };
        let params = [Param::Value(rep.clone()), Param::Value(rep)];
        if args.len() < 2 {
            return self.partial(env, whole, Head2::Prim(op.into(), false), &params, (args, &[]), k);
        }
        self.atoms(env, &args[..2], Box::new(move |_, ps| Statement::Prim(op.into(), prim_args(op, ps), vec![k])))
    }

    /// A native: an array's operation is the runtime's primitive of the
    /// same name (`arrayAt`'s is `arrayGet`, its proof erased), and a
    /// literal, `#[a; b]`, an array.
    fn native(&mut self, env: &Env, whole: &Rc<Core>, info: NativeInfo, args: &[Rc<Core>], wants: &[bool], k: Consumer) -> Statement {
        let n = info.native;
        if let Some(items) = self.array_written(info, args) {
            return self.atoms(env, &items, Box::new(move |_, ps| Statement::Cut(Producer::Array(ps), k)));
        }
        // one the runtime has no primitive for: a `def` of the program's
        // own (see [`natives`]), generic in the element as its type is
        if let Some((symbol, params)) = self.native_helper(n) {
            return self.call(env, whole, symbol, &params, args, wants, k);
        }
        let reps: Vec<Rep> = match n {
            Native::Num(op, ty) => op.takes_each(ty).into_iter().map(Rep::number).collect(),
            _ => self.native_reps(n).to_vec(),
        };
        if reps.is_empty() && n.arity() > 0 {
            self.errors.push(format!("{} is not lowered yet", n.name()));
            return Statement::Error(n.name().to_string());
        }
        // (its proofs, after what it takes, are erased as its type
        // arguments are)
        let params: Vec<Param> = (0..info.params)
            .map(|_| Param::Skip)
            .chain(reps.iter().cloned().map(Param::Value))
            .chain((0..n.proofs()).map(|_| Param::Skip))
            .collect();
        // what a transaction reads is answered as the runtime's optional
        // value, the prelude's `Maybe`, which is so declared
        if n == Native::StmRead {
            self.prelude_ctor("Just");
        }
        let op = match n {
            Native::Num(op, ty) => op.prim(ty),
            Native::StringHash | Native::CharHash | Native::BoolHash => "hash".to_string(),
            _ => n.prim_name().to_string(),
        };
        self.native_prim(env, whole, info, args, k, params, op)
    }

    /// What a native that is the runtime's primitive of its name takes.
    fn native_reps(&self, n: Native) -> &'static [Rep] {
        match n {
            Native::ArrayLen | Native::ArrayPop => &[Rep::Ptr],
            Native::ArrayAt => &[Rep::Ptr, Rep::I64],
            Native::ArrayGetOr => &[Rep::Any, Rep::Ptr, Rep::I64],
            Native::ArraySet => &[Rep::Ptr, Rep::I64, Rep::Any],
            Native::ArrayPush => &[Rep::Ptr, Rep::Any],
            Native::ArraySlice => &[Rep::Ptr, Rep::I64, Rep::I64],
            Native::ArrayConcat => &[Rep::Ptr, Rep::Ptr],
            Native::StringByteLength => &[Rep::Str],
            Native::StringSlice => &[Rep::Str, Rep::I64, Rep::I64],
            Native::StringCompare => &[Rep::Str, Rep::Str],
            Native::StringIndexOf => &[Rep::Str, Rep::Str, Rep::I64],
            Native::StringToChars => &[Rep::Str],
            Native::CharsToString => &[Rep::Ptr],
            Native::CharCode => &[Rep::Char],
            Native::CharFromCode => &[Rep::I64],
            Native::StringHash => &[Rep::Str],
            Native::CharHash => &[Rep::Char],
            Native::BoolHash => &[Rep::Bool],
            Native::StringToBytes | Native::BytesFromHex => &[Rep::Str],
            Native::BytesToString | Native::BytesToHex => &[Rep::Ptr],
            Native::NewRef => &[Rep::Any],
            Native::GetRef => &[Rep::Ptr],
            Native::SetRef => &[Rep::Ptr, Rep::Any],
            // a compact region's: what goes in is held as it is stored, as
            // what a cell holds is
            Native::CompactMake => &[Rep::Any],
            Native::CompactGet | Native::CompactSize => &[Rep::Ptr],
            Native::CompactAdd => &[Rep::Ptr, Rep::Any],
            // a thread's, a channel's and a transaction's (`threadSpawn` is
            // a `def`, which says how the thread's answer is held)
            Native::ThreadAwait | Native::ThreadCancel | Native::ChannelReceive | Native::StmRead | Native::ThreadDefer => &[Rep::Ptr],
            Native::ThreadTake => &[Rep::I64, Rep::Bool],
            Native::ThreadFail => &[Rep::Str],
            Native::ThreadYield
            | Native::ThreadCancelled
            | Native::ChannelNew
            | Native::StmBegin
            | Native::StmCommit
            | Native::StmWait
            | Native::StmNest
            | Native::StmMerge
            | Native::StmRollback => &[Rep::Unit],
            Native::ChannelSend | Native::StmWrite => &[Rep::Ptr, Rep::Any],
            Native::StmNew | Native::StmNewNow => &[Rep::Any],
            _ => &[],
        }
    }

    /// The rest of [`Self::native`]: a native that is the runtime's
    /// primitive `op`, taking values of `reps`.
    #[allow(clippy::too_many_arguments)]
    fn native_prim(&mut self, env: &Env, whole: &Rc<Core>, info: NativeInfo, args: &[Rc<Core>], k: Consumer, params: Vec<Param>, op: String) -> Statement {
        let n = info.native;
        let all = info.params + n.arity() + n.proofs();
        if args.len() < all {
            return self.partial(env, whole, Head2::Prim(op, reads_stored(n)), &params, (args, &[]), k);
        }
        let values = args[info.params..info.params + n.arity()].to_vec();
        let later = args[all..].to_vec();
        // What an array or a cell holds comes out as whatever was stored,
        // which only a binder can say how it is represented: given straight
        // to a continuation, it would be taken for a pointer (`docs/CUT.md`).
        let stored = reads_stored(n) && later.is_empty() && !matches!(k, Consumer::MuTilde(..));
        let stored = if stored { Some(self.rep_of(env, whole)).filter(|r| *r != Rep::Ptr) } else { None };
        self.atoms(
            env,
            &values,
            Box::new(move |this, ps| {
                if let Some(rep) = stored {
                    let x = this.name("x");
                    let give = Statement::Cut(Producer::Var(x.clone()), k);
                    return this.read_stored(&op, ps, Consumer::MuTilde(Binder { name: x, rep }, Box::new(give)));
                }
                if later.is_empty() {
                    return this.read_stored(&op, ps, k);
                }
                let r = this.name("r");
                let then = this.apply_args(env, Producer::Var(r.clone()), &later, &[], k);
                // (a function, as it is applied)
                this.read_stored(&op, ps, Consumer::MuTilde(Binder { name: r, rep: Rep::Ptr }, Box::new(then)))
            }),
        )
    }

    /// The runtime's primitive `op` of `ps`, given to `k`.  Its `arrayGetOr`
    /// gives the default past the end of an array, but Glade's and Silo's
    /// stop at an index below `0`, where Idyll's gives the default too: such
    /// an index is made the greatest there is, which is past the end of
    /// anything.
    fn read_stored(&mut self, op: &str, mut ps: Vec<Producer>, k: Consumer) -> Statement {
        let in_place = |p: &Producer| matches!(p, Producer::Int(n) if *n >= 0);
        if op != "arrayGetOr" || ps.len() != 3 || in_place(&ps[2]) {
            return Statement::Prim(op.into(), ps, vec![k]);
        }
        let (j, not, below, i) = (self.name("j"), self.name("u"), self.name("u"), self.name("i"));
        let given = std::mem::replace(&mut ps[2], Producer::Var(i.clone()));
        let to_j = |name: String, p: Producer| {
            Consumer::MuTilde(Binder { name, rep: Rep::Unit }, Box::new(Statement::Cut(p, Consumer::Var(j.clone()))))
        };
        // (a test's continuations: where it is false, then where it is true)
        let test = Statement::Prim(
            "lt".into(),
            vec![given.clone(), Producer::Int(0)],
            vec![to_j(not, given), to_j(below, Producer::Int(i64::MAX))],
        );
        let read = Statement::Prim(op.into(), ps, vec![k]);
        Statement::Cut(Producer::Mu(j, Box::new(test)), Consumer::MuTilde(Binder { name: i, rep: Rep::I64 }, Box::new(read)))
    }

    /// The elements of an array written out, `#[x; y]`, if `head` given
    /// `args` is one.
    fn array_literal(&self, head: &Rc<Core>, args: &[Rc<Core>]) -> Option<Vec<Rc<Core>>> {
        let Core::Opaque(u, _) = &**head else { return None };
        self.array_written(*self.natives.get(u)?, args)
    }

    /// The same, of the native `info`.
    fn array_written(&self, info: NativeInfo, args: &[Rc<Core>]) -> Option<Vec<Rc<Core>>> {
        let whole = info.native == Native::ArrayFromList && args.len() == info.params + info.native.arity();
        if whole { self.list_literal(&args[info.params]) } else { None }
    }

    /// The elements of a list written out, `x :: y :: Nil` (as an array
    /// literal's are), if `c` is one.
    fn list_literal(&self, c: &Rc<Core>) -> Option<Vec<Rc<Core>>> {
        let mut items = Vec::new();
        let mut at = c.clone();
        loop {
            let mut args = Vec::new();
            let mut head = at.clone();
            while let Core::App(f, a) = &*head {
                args.push(a.clone());
                head = f.clone();
            }
            args.reverse();
            let Core::Opaque(u, _) = &*head else { return None };
            let info = self.ctors.get(u)?;
            match (info.name.as_str(), args.len()) {
                ("Nil", 1) => return Some(items),
                ("::", 3) => {
                    items.push(args[1].clone());
                    at = args[2].clone();
                }
                _ => return None,
            }
        }
    }

    fn construct(
        &mut self,
        env: &Env,
        u: usize,
        info: &idyllic_typecheck::CtorInfo,
        (whole, args, wants): (&Rc<Core>, &[Rc<Core>], &[bool]),
        k: Consumer,
    ) -> Statement {
        self.datas.insert(info.data);
        let s = self.symbol(u).unwrap_or_else(|| Symbol::idyll("", &info.name));
        // what each field is declared, as what it holds is given
        let (kinds, fields) = self.typer.ctor_shape(u).unwrap_or_default();
        let erased = self.typer.erased_fields(u);
        // what is a type is held as its descriptor, an argument its type does
        // not tell too, and what is erased is not there
        let held = self.typer.held_types(u);
        let ty = |i: usize| held.get(i).copied().flatten().map(|n| if n > 0 { Param::Family } else { Param::Desc });
        let params: Vec<Param> = (0..info.params)
            .map(|i| ty(i).unwrap_or(Param::Skip))
            .chain(fields.iter().enumerate().map(|(i, r)| match field_rep(i, r, &kinds) {
                _ if erased.get(i) == Some(&true) => Param::Skip,
                Rep::Desc => ty(info.params + i).unwrap_or(Param::Desc),
                Rep::Any => Param::Held,
                rep => Param::Value(rep),
            }))
            .collect();
        // (and one that is a type that computes has none, but for a family
        // that does so whatever is given it: what is of that is `any`)
        for (i, (p, a)) in params.iter().zip(args).enumerate() {
            let a = match &**a {
                Core::Runtime(Note::Erased, t) => t,
                _ => a,
            };
            if *p == Param::Desc && wants.get(i) != Some(&true) && self.typer.computes(&env.scope, a, &|l| there(env, l)) {
                let ty = self.typer.text(&env.scope, a);
                self.not_lowered(&holds(&info.name, &ty, None));
            }
        }
        if args.len() < params.len() {
            return self.partial(env, whole, Head2::Con(s), &params, (args, wants), k);
        }
        self.arguments(env, &params, &args[..params.len()], wants, Box::new(move |_, ps| Statement::Cut(Producer::Con(s, ps), k)))
    }

    /// Which of constructor `u`'s fields are declared `any`: those of a type
    /// nothing about the data type tells, such as a field before it being
    /// that type, `MkSome : (a : Type) -> a -> Some`.
    fn unknown_fields(&mut self, u: usize) -> Vec<bool> {
        let (kinds, fields) = self.typer.ctor_shape(u).unwrap_or_default();
        fields.iter().enumerate().map(|(i, r)| field_rep(i, r, &kinds) == Rep::Any).collect()
    }

    fn perform(&mut self, env: &Env, whole: &Rc<Core>, u: usize, info: &idyllic_typecheck::handlers::OpInfo, (args, wants): (&[Rc<Core>], &[bool]), k: Consumer) -> Statement {
        self.effects.insert(info.effect);
        self.performed.insert(u);
        let s = self.symbol(u).unwrap_or_else(|| Symbol::idyll("", &info.name));
        let n = info.erased + info.arity;
        // a type of its own that what it is given is of: its descriptor
        let told = self.typer.op_types(u);
        let (slots, result) = self.op_boxes(u);
        let shape = self.typer.op_shape(u).map(|(ps, _)| ps).unwrap_or_default();
        let params: Vec<Param> = (0..info.erased)
            .map(|i| match told.iter().find(|t| t.0 == i) {
                Some((_, 0)) => Param::Desc,
                Some(_) => Param::Family,
                None => Param::Skip,
            })
            .chain(shape.into_iter().zip(&slots).map(|(r, any)| if *any { Param::Held } else { Param::Value(declared_rep(&r)) }))
            .collect();
        if args.len() < n {
            return self.partial(env, whole, Head2::Perform(s, result), &params, (args, wants), k);
        }
        let later = args[n..].to_vec();
        self.arguments(
            env,
            &params,
            &args[..n],
            wants,
            Box::new(move |this, ps| {
                let k = if later.is_empty() {
                    k
                } else {
                    let r = this.name("r");
                    let then = this.apply_args(env, Producer::Var(r.clone()), &later, &[], k);
                    Consumer::MuTilde(Binder { name: r, rep: Rep::Ptr }, Box::new(then))
                };
                let k = this.untupled(&s, k);
                Statement::Perform(s, ps, k)
            }),
        )
    }

    /// `k`, given what a runtime operation answers with the IR's own tuple
    /// (`docs/CUT.md`) as the prelude's type says it is: `Net.tcpAccept`'s
    /// `(i64, str)`, inside its `Ok`, as a `Pair`; `Terminal.terminalSize`'s
    /// `(i64, i64)` as a `Pair`; `Terminal.readKey`'s `(i64, str, i64)` as a
    /// `TerminalEvent`. What a handler of the program's own answers is that
    /// already, and goes to `k` as it is. Any other operation's `k` is as it
    /// was.
    fn untupled(&mut self, op: &Symbol, k: Consumer) -> Consumer {
        if op.package != "Prelude" {
            return k;
        }
        let (ctor, reps, in_ok) = match op.path.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["Net", "tcpAccept"] => ("Pair", vec![Rep::I64, Rep::Str], true),
            ["Terminal", "terminalSize"] => ("Pair", vec![Rep::I64, Rep::I64], false),
            ["Terminal", "readKey"] => ("TerminalEvent", vec![Rep::I64, Rep::Str, Rep::I64], false),
            _ => return k,
        };
        let Some(con) = self.prelude_ctor(ctor) else { return k };
        let fields: Vec<Binder> = reps.iter().map(|rep| Binder { name: self.name("f"), rep: rep.clone() }).collect();
        let kept: Vec<Binder> = reps.into_iter().map(|rep| Binder { name: self.name("g"), rep }).collect();
        let made = Producer::Con(con.clone(), fields.iter().map(|b| Producer::Var(b.name.clone())).collect());
        // `whole`, matched: the runtime's tuple made `con`, or `con` given on
        // (`gives` is what `k` is given either way, `made` in place of the
        // tuple)
        let either = |whole: &str, gives: &dyn Fn(Producer) -> Producer, as_is: Producer, k: Consumer| {
            Statement::Cut(
                Producer::Var(whole.to_string()),
                Consumer::Case(vec![
                    Arm { ctor: None, fields: fields.clone(), body: Statement::Cut(gives(made.clone()), k.clone()) },
                    Arm { ctor: Some(con.clone()), fields: kept.clone(), body: Statement::Cut(as_is, k) },
                ]),
            )
        };
        let r = self.name("r");
        if !in_ok {
            let body = either(&r, &|p| p, Producer::Var(r.clone()), k);
            return Consumer::MuTilde(Binder { name: r, rep: Rep::Ptr }, Box::new(body));
        }
        let (Some(ok), Some(err)) = (self.prelude_ctor("Ok"), self.prelude_ctor("Err")) else { return k };
        let (t, e) = (self.name("t"), self.name("e"));
        let ok2 = ok.clone();
        let inner = either(&t, &move |p| Producer::Con(ok2.clone(), vec![p]), Producer::Var(r.clone()), k.clone());
        let arms = vec![
            Arm { ctor: Some(err), fields: vec![Binder { name: e, rep: Rep::Str }], body: Statement::Cut(Producer::Var(r.clone()), k) },
            Arm { ctor: Some(ok), fields: vec![Binder { name: t, rep: Rep::Ptr }], body: inner },
        ];
        Consumer::MuTilde(Binder { name: r.clone(), rep: Rep::Ptr }, Box::new(Statement::Cut(Producer::Var(r), Consumer::Case(arms))))
    }

    /// Which of operation `u`'s arguments go in a box, and whether what it
    /// gives back comes in one: those its declaration says are `any`, a
    /// type its effect or itself is generic in. Cut's `any` holds a box
    /// (`docs/CUT.md`, open question 2), and a box is a constructor's field.
    fn op_boxes(&mut self, u: usize) -> (Vec<bool>, bool) {
        let (params, result) = self.typer.op_shape(u).unwrap_or((Vec::new(), typer::Rep::Any));
        (params.iter().map(|r| declared_rep(r) == Rep::Any).collect(), declared_rep(&result) == Rep::Any)
    }

    /// The box a value goes in where `any` is wanted: `#Box`, a data type of
    /// one field of any representation.
    fn box_ctor(&mut self) -> Symbol {
        self.boxes_used = true;
        Symbol::idyll("Prelude", "#Box").child("Box")
    }

    /// `k`, given what a box holds, at `rep`.
    fn unboxing(&mut self, rep: Rep, k: Consumer) -> Consumer {
        let (b, v) = (self.name("b"), self.name("v"));
        let arm = Arm { ctor: Some(self.box_ctor()), fields: vec![Binder { name: v.clone(), rep }], body: Statement::Cut(Producer::Var(v), k) };
        Consumer::MuTilde(Binder { name: b.clone(), rep: Rep::Ptr }, Box::new(Statement::Cut(Producer::Var(b), Consumer::Case(vec![arm]))))
    }

    /// A `case`: on data, a `case` consumer; on a `Bool`, `prim if`.  The
    /// consumer it goes to is named first if it is not a variable already,
    /// so that the arms share it.
    fn case(&mut self, env: &Env, whole: &Rc<Core>, scrutinee: &Rc<Core>, alts: &[idyllic_typecheck::core::CaseAlt], k: Consumer) -> Statement {
        // (no alternative can be: what is matched on is worked out, and that
        // is as far as it goes)
        if alts.is_empty() {
            let (r, none) = (self.typer.rep_of(&env.scope, scrutinee), Statement::Error("no alternative for this".into()));
            let told = self.settled(env, r);
            let as_any = told.is_none();
            let (binder, _) = self.holding("v", told);
            return self.bound_to(env, scrutinee, binder, as_any, none);
        }
        if !matches!(k, Consumer::Var(_) | Consumer::Halt) {
            let j = self.name("j");
            self.answered(env, whole, &j);
            let inner = self.case(env, whole, scrutinee, alts, Consumer::Var(j.clone()));
            return Statement::Cut(Producer::Mu(j, Box::new(inner)), k);
        }
        if alts.iter().all(|a| matches!(a.head, Head::Bool(_))) {
            let arm = |this: &mut Self, b: bool| match alts.iter().find(|a| a.head == Head::Bool(b)) {
                Some(a) => {
                    let inner = this.knowing(env, this.typer.bool_scope(&env.scope, scrutinee, b));
                    this.term(&inner, &a.body, k.clone())
                }
                None => Statement::Error("no alternative for this".into()),
            };
            let (f, t) = (arm(self, false), arm(self, true));
            let (xf, xt) = (self.name("u"), self.name("u"));
            return self.atom(
                env,
                scrutinee,
                Box::new(move |_, b| {
                    Statement::Prim(
                        "if".into(),
                        vec![b],
                        vec![Consumer::MuTilde(Binder { name: xf, rep: Rep::Unit }, Box::new(f)), Consumer::MuTilde(Binder { name: xt, rep: Rep::Unit }, Box::new(t))],
                    )
                }),
            );
        }
        let mut arms = Vec::new();
        // each alternative's scope, and how its variables are represented
        let mut scopes = Vec::new();
        for alt in alts {
            let scope = self.typer.alt_scope(&env.scope, scrutinee, alt);
            let types: Vec<_> = (env.scope.len()..scope.len()).map(|l| self.typer.var_type(&scope, l)).collect();
            let reps: Vec<typer::Rep> = types.iter().map(|t| self.typer.rep(&scope, t)).collect();
            if let Some(r) = reps.iter().find(|r| self.opens(env, **r)) {
                return self.opened_after(env, whole, *r, k);
            }
            scopes.push((scope, types, reps));
        }
        for (alt, (inner_scope, types, logical)) in alts.iter().zip(scopes) {
            let Head::Con(u) = alt.head else { continue };
            let info = self.ctors.get(&u).cloned();
            if let Some(i) = &info {
                self.datas.insert(i.data);
            }
            let params = info.as_ref().map_or(0, |i| i.params);
            let mut inner = self.knowing(env, inner_scope);
            let mut fields = Vec::new();
            let held = self.typer.held_types(u);
            let declared = self.unknown_fields(u);
            let reps = self.typer.alt_reps(&env.scope, scrutinee, alt);
            // the fields that are `any`, each with what it is taken out into
            let mut out_of = Vec::new();
            // a constructor that holds a type: what is under it is a `def`
            // of its own (see `Self::opened`), but for what only reads off a
            // field that is as it is, a trait's method
            let reads = {
                let mut body = &alt.body;
                while let (Core::Runtime(_, inner), None) = (&**body, lambda(body)) {
                    body = inner;
                }
                match &**body {
                    Core::Var(i, _) => alt.vars.len().checked_sub(i + 1 + params).is_some_and(|f| declared.get(f) != Some(&true)),
                    _ => false,
                }
            };
            let opens = held.iter().skip(params).any(Option::is_some) && !reads;
            let erased = self.typer.erased_fields(u);
            for (i, x) in alt.vars.iter().enumerate() {
                match held.get(i).copied().flatten() {
                    // a type is held as its descriptor
                    Some(0) => {
                        let v = self.name(x);
                        fields.push(Binder { name: v.clone(), rep: Rep::Desc });
                        inner.slots.push_back(Slot::Var(v, Rep::Desc));
                        continue;
                    }
                    Some(_) => {
                        let (d, w) = (self.name(x), self.name("which"));
                        fields.push(Binder { name: d.clone(), rep: Rep::Desc });
                        fields.push(Binder { name: w.clone(), rep: Rep::I64 });
                        inner.slots.push_back(Slot::Family(d, w));
                        continue;
                    }
                    None => {}
                }
                if i < params || erased.get(i - params) == Some(&true) {
                    inner.made.push((inner.slots.len(), alt.name.clone()));
                    inner.slots.push_back(Slot::Erased);
                    continue;
                }
                let v = self.name(x);
                let r = logical.get(i).copied().unwrap_or(typer::Rep::Computed);
                let rep = self.settled(&inner, r);
                let any = declared.get(i - params) == Some(&true) || reps.get(i) == Some(&typer::Rep::Any);
                match rep {
                    Some(rep) if any && !same_as_any(&rep) => {
                        let b = self.name("b");
                        fields.push(Binder { name: b.clone(), rep: Rep::Any });
                        let bound = Binder { name: v.clone(), rep: rep.clone() };
                        self.name_binder(&bound, x, &inner.scope, inner.slots.len());
                        out_of.push((b, bound));
                        inner.slots.push_back(Slot::Var(v, rep));
                    }
                    told => {
                        // (as it was put there, if that is as `any`, which is
                        // all that is known here)
                        if told.is_none() && !any {
                            let ty = types.get(i).map_or("?".into(), |t| self.typer.value_text(&inner.scope, t));
                            self.refuse(&inner, &ty, r);
                        }
                        let (binder, slot) = self.holding(x, told);
                        self.name_binder(&binder, x, &inner.scope, inner.slots.len());
                        fields.push(binder);
                        inner.slots.push_back(slot);
                    }
                }
            }
            let mut body = match opens {
                true => self.opened(&inner, &alt.body, None, k.clone()),
                false => self.term(&inner, &alt.body, k.clone()),
            };
            for (b, x) in out_of.into_iter().rev() {
                body = self.taken_out(&inner, b, x, body);
            }
            arms.push(Arm { ctor: self.symbol(u), fields, body });
        }
        self.term(env, scrutinee, Consumer::Case(arms))
    }

    /// `handle body with clauses`.
    fn handle(&mut self, env: &Env, body: &Rc<Core>, ret: &Rc<Core>, clauses: &[idyllic_typecheck::core::OpClause], k: Consumer) -> Statement {
        let mut cut_clauses = Vec::new();
        for c in clauses {
            if let Some(info) = self.ops.get(&c.op) {
                self.effects.insert(info.effect);
            }
            let arity = self.ops.get(&c.op).map_or(1, |i| i.arity);
            let (slots, result) = self.op_boxes(c.op);
            let told = self.typer.op_types(c.op);
            let theirs = self.ops.get(&c.op).map_or(0, |i| i.erased.saturating_sub(c.erased));
            let mut inner = env.clone();
            let mut lam = c.body.clone();
            // the operation's erased arguments, then its arguments, then the
            // resumption
            let mut params = Vec::new();
            for i in 0..c.erased {
                let Some((x, _, ty, body)) = lambda(&lam) else { break };
                inner.scope = match &ty {
                    Some(t) => self.typer.bind(&inner.scope, &x, t),
                    None => self.typer.bind_unknown(&inner.scope, &x),
                };
                // (a type of its own that what it is given is of)
                inner.slots.push_back(match told.iter().find(|t| t.0 == theirs + i) {
                    Some((_, n)) => {
                        let d = self.name(&x);
                        params.push(Binder { name: d.clone(), rep: Rep::Desc });
                        if *n == 0 {
                            Slot::Var(d, Rep::Desc)
                        } else {
                            let w = self.name("which");
                            params.push(Binder { name: w.clone(), rep: Rep::I64 });
                            Slot::Family(d, w)
                        }
                    }
                    None => Slot::TypeVar(None, x.clone()),
                });
                lam = body;
            }
            // (an argument in a box is taken out of it first)
            let mut unboxed = Vec::new();
            for i in 0..arity {
                let Some((x, grade, ty, body)) = lambda(&lam) else { break };
                let any = slots.get(i) == Some(&true);
                let x = self.bind_method_param(&mut inner, &x, grade, ty.as_ref(), any);
                params.push(if any && !same_as_any(&x.rep) {
                    let b = self.name("b");
                    unboxed.push((b.clone(), x));
                    Binder { name: b, rep: Rep::Any }
                } else {
                    x
                });
                lam = body;
            }
            let Some((x, _, ty, body)) = lambda(&lam) else {
                self.errors.push(format!("{}'s clause has no resumption", c.name));
                continue;
            };
            let r = self.name("r");
            inner.scope = match &ty {
                Some(t) => self.typer.bind(&inner.scope, &x, t),
                None => self.typer.bind_unknown(&inner.scope, &x),
            };
            inner.slots.push_back(Slot::Resume(r.clone()));
            if result {
                self.boxed_resumes.insert(r.clone());
            }
            let kc = self.name("k");
            // (what needs how a value of a type it is told is held is made a
            // `def` of its own, and no more: the runtimes know a clause that
            // only resumes by its resuming here, and keep nothing for it. So
            // one that does so whichever way it goes, `case xs of { Nil -> k
            // d; x :: r -> k x }`, resumes here with what each way gives)
            let body = match &ty {
                Some(t) if result || !told.is_empty() => self.resuming(&inner, t, &body),
                _ => body,
            };
            self.answered(&inner, &body, &kc);
            let mut s = self.term(&inner, &body, Consumer::Var(kc.clone()));
            for (b, held) in unboxed.into_iter().rev() {
                s = self.taken_out(&inner, b, held, s);
            }
            let op = self.symbol(c.op).unwrap_or_else(|| Symbol::idyll("", &c.name));
            cut_clauses.push(Clause { op, params, resumption: r, cont: kc, body: s });
        }
        // `return x -> ..`
        let Some((x, grade, ty, ret)) = lambda(ret) else { unreachable!("what a handler returns is a function") };
        let mut inner = env.clone();
        let x = self.bind_method_param(&mut inner, &x, grade, ty.as_ref(), false);
        let kc = self.name("k");
        self.answered(&inner, &ret, &kc);
        let s = self.term(&inner, &ret, Consumer::Var(kc.clone()));
        let ret_clause = (x, kc, s);
        let b = self.name("b");
        self.answered(env, body, &b);
        let body = self.term(env, body, Consumer::Var(b.clone()));
        Statement::Handle(Box::new(Handle { clauses: cut_clauses, ret: ret_clause, body_cont: b, body, cont: k }))
    }

    /// The body of a clause of an operation with types of its own, whose
    /// resumption, of type `ty`, is the last variable of `env`: with that
    /// applied wherever it is, and once, to all that is computed, if each way
    /// through the body ends in resuming.
    fn resuming(&mut self, env: &Env, ty: &Rc<Core>, body: &Rc<Core>) -> Rc<Core> {
        let mut ty = ty;
        while let Core::Runtime(_, t) | Core::BoxTy(_, t) | Core::Once(t) = &**ty {
            ty = t;
        }
        let Core::Pi { dom, .. } = &**ty else { return body.clone() };
        // (a name for it, `let j = k in j x`, is it: unless that is among
        // what a definition after it uses by where it is)
        let (mut uses, mut mentioned) = (Uses::default(), BTreeSet::new());
        used(body, env.slots.len(), 0, false, &mut uses, &mut mentioned);
        let alone = !mentioned.iter().any(|u| self.local.contains_key(u) && self.recs.get(u).is_some_and(|d| d.lvl > env.slots.len()));
        let body = if alone { without_names_for(body, 0) } else { body.clone() };
        let body = applied_where_used(&body, 0, dom);
        if matches!(&*applied_to(&body).0, Core::Var(0, _)) {
            return body;
        }
        match resumed_with(&body, 0, dom) {
            Some(given) => Rc::new(Core::App(Rc::new(Core::Var(0, self.typer.name_of(&env.scope, env.slots.len() - 1))), given)),
            None => body,
        }
    }

    /// The table: data types, roles, effects and native operations.
    fn declarations(&mut self, entry: Option<Symbol>, answer: Answer) -> Program {
        let mut datas = Vec::new();
        for d in self.datas.clone() {
            let Some(symbol) = self.symbol(d) else { continue };
            let mut ctors: Vec<(usize, idyllic_typecheck::CtorInfo)> =
                self.ctors.iter().filter(|(_, c)| c.data == d).map(|(u, c)| (*u, c.clone())).collect();
            ctors.sort_by_key(|(_, c)| c.tag);
            let mut rep_vars: Vec<String> = Vec::new();
            let mut out = Vec::new();
            for (u, c) in ctors {
                let (kinds, fields) = self.typer.ctor_shape(u).unwrap_or_default();
                let erased = self.typer.erased_fields(u);
                let held = self.typer.held_types(u);
                let types = |n: Option<usize>| match n {
                    None => Vec::new(),
                    Some(0) => vec![Rep::Desc],
                    Some(_) => vec![Rep::Desc, Rep::I64],
                };
                let fields = fields.iter().enumerate().filter(|(i, _)| erased.get(*i) != Some(&true));
                let fields = fields.flat_map(|(i, r)| match field_rep(i, r, &kinds) {
                    Rep::Desc => types(held.get(c.params + i).copied().flatten()),
                    rep => vec![rep],
                });
                let fields: Vec<Rep> = held.iter().take(c.params).flat_map(|n| types(*n)).chain(fields).collect();
                for r in &fields {
                    if let Rep::Var(a) = r {
                        if !rep_vars.contains(a) {
                            rep_vars.push(a.clone());
                        }
                    }
                }
                out.push((c.name.clone(), fields));
            }
            rep_vars.sort();
            datas.push(DataDecl { symbol, rep_vars, ctors: out });
        }
        // the box of what goes where an operation takes or gives `any`
        if self.boxes_used {
            datas.push(DataDecl {
                symbol: Symbol::idyll("Prelude", "#Box"),
                rep_vars: vec!["a0".into()],
                ctors: vec![("Box".into(), vec![Rep::Var("a0".into())])],
            });
        }
        // the roles, for the prelude's types the program uses
        let mut roles = Vec::new();
        let declared: BTreeSet<Symbol> = datas.iter().map(|d| d.symbol.clone()).collect();
        for (role, path) in ROLES {
            let s = Symbol::idyll("Prelude", path);
            let ty = Symbol { path: s.path[..s.path.len() - 1].to_vec(), ..s.clone() };
            if declared.contains(&ty) {
                roles.push((role.to_string(), s));
            }
        }
        // the effects, and the world's operations left to the runtime
        let mut effects = Vec::new();
        for e in self.effects.clone() {
            let Some(symbol) = self.symbol(e) else { continue };
            let mut ops: Vec<(usize, idyllic_typecheck::handlers::OpInfo)> =
                self.ops.iter().filter(|(_, o)| o.effect == e).map(|(u, o)| (*u, o.clone())).collect();
            ops.sort_by_key(|(_, o)| o.index);
            let mut out = Vec::new();
            for (u, o) in ops {
                let (params, result) = self.typer.op_shape(u).unwrap_or((Vec::new(), typer::Rep::Any));
                let told = self.typer.op_types(u).into_iter().flat_map(|(_, n)| if n == 0 { vec![Rep::Desc] } else { vec![Rep::Desc, Rep::I64] });
                let params = told.chain(params.iter().map(declared_rep)).collect();
                out.push(OpDecl { name: o.name.clone(), many: o.many, params, result: declared_rep(&result) });
            }
            effects.push(EffectDecl { symbol, ops: out });
        }
        let mut natives = Vec::new();
        for u in self.performed.clone() {
            if self.handled_by_entry == Some(u) {
                continue;
            }
            let Some((package, _)) = self.symbols.get(&u) else { continue };
            if package != "Prelude" {
                continue;
            }
            let name = &self.ops[&u].name;
            // a transaction's control, which `Std.Stm` always handles (`Stm`
            // is no effect of the world's, so nothing else could perform it)
            if STM_SIGNALS.contains(&name.as_str()) {
                continue;
            }
            match NATIVE.iter().find(|(n, _)| n == name) {
                Some((_, runtime)) => natives.push((self.symbol(u).expect("a symbol"), runtime.to_string())),
                None => self.errors.push(format!(
                    "{name} has no runtime operation of its shape yet: on the shared back end the prelude will define it over the runtime's"
                )),
            }
        }
        natives.sort();
        // what C may call, each a `def` (a function the checker took as one
        // with parameters, which an `@export` with a signature is)
        let mut exports = Vec::new();
        for (u, name, result) in self.c_exports.clone() {
            let Some(symbol) = self.symbol(u) else { continue };
            if !self.defs.iter().chain(&self.keepers).any(|d| d.symbol == symbol) {
                self.errors.push(format!("{name} is not lowered as a function, and C cannot call it"));
                continue;
            }
            exports.push(Export { name, symbol, result });
        }
        let mut program = Program {
            entry,
            answer,
            datas,
            roles,
            natives,
            effects,
            exports,
            vals: std::mem::take(&mut self.vals),
            defs: {
                self.keepers.sort_by_key(|d| d.symbol.to_string());
                self.defs.append(&mut self.keepers);
                std::mem::take(&mut self.defs)
            },
            sources: std::mem::take(&mut self.sources),
            names: std::mem::take(&mut self.names),
        };
        // what each declaration is called, `double`, `Std.Collections.List.map`
        if self.debug {
            let package = self.own.clone().unwrap_or_else(|| self.package.clone());
            let symbols: Vec<Symbol> = program.defs.iter().map(|d| d.symbol.clone()).chain(program.vals.iter().map(|v| v.symbol.clone())).collect();
            for s in symbols {
                if let Some(shown) = decl_name(&s, &package) {
                    program.names.decls.insert(s, shown);
                }
            }
        }
        program
    }
}

/// Each function C may call, `@export`ed and checked to be one, with the
/// name C calls it by and how what it answers is held: what its type ends in,
/// after its arrows, a type C has.
fn c_exports(tc: &TypeCheckResult) -> Vec<(usize, String, Rep)> {
    tc.exports
        .iter()
        .filter_map(|(u, name, ty)| {
            let mut ty = ty.clone();
            loop {
                ty = match &*ty {
                    Core::Pi { cod, .. } => cod.clone(),
                    Core::Comp(t, _) => t.clone(),
                    Core::BoxTy(_, t) => t.clone(),
                    Core::Once(t) => t.clone(),
                    _ => break,
                };
            }
            let rep = match &*ty {
                Core::LitTy(idyllic_builtins::Builtin::Unit) => Rep::Unit,
                Core::LitTy(idyllic_builtins::Builtin::Bool) => Rep::Bool,
                Core::LitTy(idyllic_builtins::Builtin::Char) => Rep::Char,
                Core::LitTy(b) => Rep::number(b.number()?),
                _ => return None,
            };
            Some((*u, name.clone(), rep))
        })
        .collect()
}

/// The runtime's primitive that a comparison of `Int`s of the prelude's is,
/// where it is no primitive of Idyll's: `intGe` is `ge`.
fn int_comparison(s: &Symbol) -> Option<&'static str> {
    let shown = s.to_string();
    let name = shown.strip_prefix("idyll:Prelude/")?;
    match name {
        "intGe" => Some("ge"),
        "intLe" => Some("le"),
        "intNe" => Some("ne"),
        _ => None,
    }
}

/// How a constructor's field of representation `r` is declared, `kinds`
/// saying which of its data type's parameters are types: a field of a type
/// parameter is that parameter's variable, and one of a type not known when
/// it is declared (one that depends on a field before it) is `any` (see
/// `Lower::to_any`).
fn field_rep(i: usize, r: &typer::Rep, kinds: &[bool]) -> Rep {
    match r {
        // what a family among them makes of some types: a variable of this
        // field's own, which what is put there tells
        typer::Rep::Of(_) => Rep::Var(format!("f{i}")),
        typer::Rep::Var(i) if kinds.get(*i) == Some(&true) => Rep::Var(format!("a{i}")),
        typer::Rep::Desc => Rep::Desc,
        typer::Rep::Var(_) => Rep::Any,
        other => declared_rep(other),
    }
}

/// What an operation's slot of representation `r` is declared to take or
/// give: `any` for anything not known when it is declared, which a value
/// goes to in a box (see `Lower::op_boxes`).
fn declared_rep(r: &typer::Rep) -> Rep {
    match r {
        typer::Rep::I64 => Rep::I64,
        typer::Rep::Word(w) => Rep::Word(*w),
        typer::Rep::F64 => Rep::F64,
        typer::Rep::F32 => Rep::F32,
        typer::Rep::Bool => Rep::Bool,
        typer::Rep::Unit | typer::Rep::Erased => Rep::Unit,
        typer::Rep::Str => Rep::Str,
        typer::Rep::Char => Rep::Char,
        typer::Rep::Ptr => Rep::Ptr,
        typer::Rep::Desc => Rep::Desc,
        typer::Rep::Any | typer::Rep::Computed | typer::Rep::Stuck(_) | typer::Rep::Var(_) | typer::Rep::Of(_) | typer::Rep::Field(..) => Rep::Any,
    }
}

/// The runtime's primitive that joins strings: `concatStrings`, given an
/// array of them.
const CONCAT: &str = "concatStrings";

/// A primitive's arguments as the runtime takes them: `concatStrings` takes
/// its strings as one array.
fn prim_args(op: &str, args: Vec<Producer>) -> Vec<Producer> {
    if op == CONCAT {
        vec![Producer::Array(args)]
    } else {
        args
    }
}

/// `c`, made where `by` binders fewer are, put under them.
fn shifted(c: &Rc<Core>, by: usize) -> Rc<Core> {
    shifted_under(c, by, 0)
}

/// The same, of what is under `own` binders of its own.
fn shifted_under(c: &Rc<Core>, by: usize, own: usize) -> Rc<Core> {
    c.transform(own, &|c, d| match &**c {
        Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + by, x.clone()))),
        _ => None,
    })
}

/// How an erased argument whose type is held as `rep` is bound by a function
/// that is a value: so too, for what gives it one, but as a pointer where
/// that is `any`, which Cut does not let `()` be.
fn erased_as(rep: Rep) -> Rep {
    match rep {
        Rep::Any => Rep::Ptr,
        rep => rep,
    }
}

/// Whether `env`'s variable at `lvl` is there when the program runs: one not
/// passed to what is being lowered is, once that asks for it.
fn there(env: &Env, lvl: usize) -> bool {
    env.slots.get(lvl).is_some_and(|s| !matches!(s, Slot::Erased | Slot::TypeVar(None, _) | Slot::Resume(_)))
}

/// A variable's name without its number: what another like it is named for.
fn hint(v: &str) -> String {
    v.rsplit_once('_').map_or(v, |(h, _)| h).to_string()
}

/// The variable `c` is, if it is one that holds a value.
fn value_var(env: &Env, c: &Core) -> Option<String> {
    let Core::Var(i, _) = c else { return None };
    match env.slots.get(env.slots.len().checked_sub(i + 1)?)? {
        Slot::Var(v, _) => Some(v.clone()),
        _ => None,
    }
}

/// The head of an application, and what it is applied to.
/// How many lambdas `c` starts with.
fn lambda_count(c: &Rc<Core>) -> usize {
    let (mut n, mut c) = (0, c.clone());
    while let Some((_, _, _, body)) = lambda(&c) {
        n += 1;
        c = body;
    }
    n
}

fn applied_to(c: &Rc<Core>) -> (Rc<Core>, Vec<Rc<Core>>) {
    let mut args = Vec::new();
    // (through where it was written: see `Note::At`)
    let mut head = c.unplaced().clone();
    while let Core::App(f, a) = &*head {
        args.push(a.clone());
        head = f.unplaced().clone();
    }
    args.reverse();
    (head, args)
}

/// `k`, given something in the variable `y`, bound again as `rep`.
fn rebound(y: String, rep: Rep, k: Consumer) -> Consumer {
    Consumer::MuTilde(Binder { name: y.clone(), rep }, Box::new(Statement::Cut(Producer::Var(y), k)))
}

/// Whether a value represented as `rep` is so as `any` too.
fn same_as_any(rep: &Rep) -> bool {
    matches!(rep, Rep::Any | Rep::Ptr | Rep::Str)
}

/// What is computed before what uses it, each with its name and how it is
/// represented.
type Bound = Vec<(String, Rep, Producer)>;

/// `s`, with what it uses bound before it.
fn binding(bound: Bound, s: Statement) -> Statement {
    bound.into_iter().rev().fold(s, |s, (name, rep, p)| Statement::Cut(p, Consumer::MuTilde(Binder { name, rep }, Box::new(s))))
}

/// `boxed` if the descriptor `d` is of a word, and `as_it_is` if it is of a
/// pointer or a string, which are represented alike: each with the name its
/// branch binds nothing to.
fn is_pointer(d: Producer, b: String, boxed: (String, Statement), as_it_is: (String, Statement)) -> Statement {
    let branch = |(u, s): (String, Statement)| Consumer::MuTilde(Binder { name: u, rep: Rep::Unit }, Box::new(s));
    let test = Statement::Prim("if".into(), vec![Producer::Var(b.clone())], vec![branch(boxed), branch(as_it_is)]);
    Statement::Prim("eq".into(), vec![d, Producer::Desc(Rep::Ptr)], vec![Consumer::MuTilde(Binder { name: b, rep: Rep::Bool }, Box::new(test))])
}

/// What a partial application is of.
enum Head2 {
    Call(Symbol),
    Con(Symbol),
    /// and whether its result is `any`
    Perform(Symbol, bool),
    /// and whether what it gives is whatever was stored (see [`reads_stored`])
    Prim(String, bool),
}

/// Whether a native gives back whatever an array or a cell holds, which only
/// a binder can say how it is represented.
fn reads_stored(n: Native) -> bool {
    matches!(n, Native::ArrayAt | Native::ArrayGetOr | Native::GetRef | Native::ThreadAwait | Native::ChannelReceive | Native::CompactGet)
}

/// A lambda's variable, the variable's grade if a constant, its type if
/// noted, and the lambda's body.
type Lambda = (String, Option<Grade>, Option<Rc<Core>>, Rc<Core>);

/// Whether a term has positions in it: whether the program it is of was
/// built to be debugged.
fn placed(c: &Rc<Core>) -> bool {
    let mut found = false;
    let mut todo = vec![c.clone()];
    while let Some(c) = todo.pop() {
        if let Core::Runtime(Note::At(_), _) = &*c {
            found = true;
            break;
        }
        c.each_child(&mut |k| todo.push(k.clone()));
    }
    found
}

/// What a debugger shows a declaration of the symbol `s` as: its Idyll
/// name, `double` in the program's own package (`package`) and the
/// prelude, and with its package's elsewhere, `Std.Collections.List.map`.
/// None for one the compiler made (`#entry`, a copy, a `#show`).
fn decl_name(s: &Symbol, package: &str) -> Option<String> {
    if s.path.iter().any(|seg| seg.starts_with('#')) {
        return None;
    }
    let path = s.path.join(".");
    let unversioned = |p: &str| p.split('@').next().unwrap_or(p).to_string();
    Some(match unversioned(&s.package) {
        p if p == unversioned(package) || p == "Prelude" => path,
        p => format!("{p}.{path}"),
    })
}

/// Whether `x` is a name the source gave a variable, to show it by: not one
/// the compiler made.
fn shown_name(x: &str) -> bool {
    x.starts_with(|c: char| c.is_alphabetic() || c == '_') && x != "_" && !x.contains('#')
}

/// A lambda, through the note on it.
fn lambda(c: &Rc<Core>) -> Option<Lambda> {
    match &**c {
        Core::Lam(x, body) => Some((x.clone(), None, None, body.clone())),
        Core::Runtime(Note::Binds { grade, ty }, inner) => match &**inner {
            Core::Lam(x, body) => Some((x.clone(), *grade, ty.clone(), body.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// Whether something given is a function that takes something erased, and no
/// type it is told of.
fn erases(a: &Rc<Core>) -> bool {
    let mut c = a.clone();
    while let Some((_, grade, _, body)) = lambda(&c) {
        if grade.is_some_and(|g| g.is_zero()) {
            return true;
        }
        c = body;
    }
    false
}

/// What is said of the constructor `name` given the type `ty`, which computes,
/// and which matching on `by` would tell of.
fn holds(name: &str, ty: &str, by: Option<&String>) -> String {
    let instead = match by {
        Some(a) => format!("made in each alternative of a `case` on `{a}`, where what `{ty}` makes is known, it is"),
        None => format!("one that takes a type, `{{a : Type}} ->`, in place of the family is told, given what `{ty}` makes; so is one written for `{ty}` itself"),
    };
    format!("{name} holds the type {ty}, which computes, and how a value of it is represented is not told ({instead})")
}

/// Where each recursive definition inside another is: the level of the
/// top-level scope it is in, which is that of the top-level definition (or
/// the expression) that uses it, since nothing outside one can.  `program`
/// has `lets` top-level `let`s, and starts in a context of `base`
/// variables.
fn owners(program: &Rc<Core>, lets: usize, base: usize, recs: &HashMap<usize, RecDef>) -> HashMap<usize, usize> {
    let mut out: HashMap<usize, usize> = HashMap::new();
    let mut work: Vec<(usize, Rc<Core>)> = Vec::new();
    let mut c = program.clone();
    for i in 0..lets {
        let Core::Let(_, rhs, rest) = &*c else { break };
        work.push((base + i, rhs.clone()));
        c = rest.clone();
    }
    work.push((base + lets, c));
    // a top-level recursive definition's scope is its own level
    work.extend(recs.values().filter(|d| !d.local).map(|d| (d.lvl, d.core.clone())));
    while let Some((top, c)) = work.pop() {
        let (mut uses, mut opaques) = (Uses::default(), BTreeSet::new());
        used(&c, 0, 0, false, &mut uses, &mut opaques);
        for u in opaques {
            if let Some(d) = recs.get(&u).filter(|d| d.local) {
                if !out.contains_key(&u) {
                    out.insert(u, top);
                    // and what it uses inside it is in the same scope
                    work.push((top, d.core.clone()));
                }
            }
        }
    }
    out
}

/// The levels a term uses: as values, which have to be there when it runs,
/// and at all, which a type's descriptor may be wanted for.  An erased
/// argument is never computed, so what it mentions it uses only as a type;
/// so do types and a binder's note.
#[derive(Clone, Default)]
struct Uses {
    values: BTreeSet<usize>,
    all: BTreeSet<usize>,
}

/// For each recursive definition inside another, with the level of the
/// top-level scope it is in (see [`owners`]): that level, and the levels
/// between it and its own that it uses -- or that a recursive definition
/// it calls does, since a call passes them on.
fn local_free_levels(recs: &HashMap<usize, RecDef>, owners: &HashMap<usize, usize>) -> HashMap<usize, (usize, Uses)> {
    let mut out: HashMap<usize, (usize, Uses)> = HashMap::new();
    let mut calls: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    for (u, d) in recs {
        let Some(&top) = owners.get(u) else { continue };
        let (mut uses, mut opaques) = (Uses::default(), BTreeSet::new());
        used(&d.core, d.lvl, 0, false, &mut uses, &mut opaques);
        uses.values.retain(|l| (top..d.lvl).contains(l));
        uses.all.retain(|l| (top..d.lvl).contains(l));
        out.insert(*u, (top, uses));
        calls.insert(*u, opaques);
    }
    loop {
        let mut changed = false;
        for (u, callees) in &calls {
            let (top, lvl) = (out[u].0, recs[u].lvl);
            let within = |l: &usize| (top..lvl).contains(l);
            let (mut values, mut all) = (Vec::new(), Vec::new());
            for (_, theirs) in callees.iter().filter_map(|e| out.get(e)) {
                values.extend(theirs.values.iter().copied().filter(|l| within(l) && !out[u].1.values.contains(l)));
                all.extend(theirs.all.iter().copied().filter(|l| within(l) && !out[u].1.all.contains(l)));
            }
            if !values.is_empty() || !all.is_empty() {
                let mine = &mut out.get_mut(u).expect("listed").1;
                mine.values.extend(values);
                mine.all.extend(all);
                changed = true;
            }
        }
        if !changed {
            return out;
        }
    }
}

/// What a term uses (in a context of `at` variables, `depth` binders in;
/// `erased` if it is never computed), and the constants it mentions.
fn used(c: &Core, at: usize, depth: usize, erased: bool, uses: &mut Uses, opaques: &mut BTreeSet<usize>) {
    let mut go = |c: &Core, d: usize, e: bool| used(c, at, d, erased || e, uses, opaques);
    match c {
        Core::Var(i, _) => {
            if *i >= depth {
                if let Some(l) = at.checked_sub(i - depth + 1) {
                    uses.all.insert(l);
                    if !erased {
                        uses.values.insert(l);
                    }
                }
            }
        }
        Core::Opaque(u, _) => {
            opaques.insert(*u);
        }
        Core::Pi { grade, in_type, dom, cod, .. } => {
            go(grade, depth, true);
            go(in_type, depth, true);
            go(dom, depth, true);
            go(cod, depth + 1, true);
        }
        Core::Lam(_, b) => go(b, depth + 1, false),
        Core::Let(_, e, b) => {
            go(e, depth, false);
            go(b, depth + 1, false);
        }
        Core::App(a, b) => {
            go(a, depth, false);
            go(b, depth, false);
        }
        Core::BoxTy(a, b) | Core::GradeAdd(a, b) | Core::GradeMul(a, b) | Core::GradeRange(a, b) | Core::Comp(a, b) => {
            go(a, depth, true);
            go(b, depth, true);
        }
        Core::Once(a) => go(a, depth, true),
        Core::Runtime(Note::Erased, a) => go(a, depth, true),
        Core::Runtime(note, a) => {
            if let Note::Binds { ty: Some(t), .. } | Note::Has(t) = note {
                go(t, depth, true);
            }
            go(a, depth, false);
        }
        Core::BoxIntro(a) | Core::Unbox(a) | Core::Proj(a, ..) => go(a, depth, false),
        Core::Cocase(ms) => {
            for m in ms.iter() {
                go(&m.body, depth, false);
            }
        }
        Core::Case(scrutinee, alts) => {
            go(scrutinee, depth, false);
            for alt in alts.iter() {
                go(&alt.body, depth + alt.vars.len(), false);
            }
        }
        Core::Handle(b, r, ops) => {
            go(b, depth, false);
            go(r, depth, false);
            for op in ops.iter() {
                go(&op.body, depth, false);
            }
        }
        Core::Row(labels, tails) => {
            for x in labels.iter().chain(tails) {
                go(x, depth, true);
            }
        }
        Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::Meta(_) | Core::GradeLit(_) | Core::Error => {}
    }
}

/// `c`, with the variable `d` for each that a `let` in it says is that.
fn without_names_for(c: &Rc<Core>, d: usize) -> Rc<Core> {
    c.transform(d, &|c, d| {
        let Core::Let(_, rhs, body) = &**c else { return None };
        if !matches!(&**rhs, Core::Var(i, _) if *i == d) {
            return None;
        }
        let body = body.transform(0, &|c, k| match &**c {
            Core::Var(i, x) if *i == k => Some(Rc::new(Core::Var(d + k, x.clone()))),
            Core::Var(i, x) if *i > k => Some(Rc::new(Core::Var(i - 1, x.clone()))),
            _ => None,
        });
        Some(without_names_for(&body, d))
    })
}

/// `c`, where the variable `d` is a resumption that takes a `dom` (of the
/// context before it), with that applied everywhere: used as a value, `let j =
/// k in j x`, it is the function that resumes, which takes what its type says,
/// and not what the runtimes resume with, which may be a box of that.
fn applied_where_used(c: &Rc<Core>, d: usize, dom: &Rc<Core>) -> Rc<Core> {
    c.transform(d, &|c, d| match &**c {
        Core::Var(i, x) if *i == d => {
            let call = Rc::new(Core::App(Rc::new(Core::Var(d + 1, x.clone())), Rc::new(Core::Var(0, "v".into()))));
            Some(Rc::new(Core::Runtime(Note::Binds { grade: None, ty: Some(shifted(dom, d + 1)) }, Rc::new(Core::Lam("v".into(), call)))))
        }
        Core::App(f, a) if matches!(&**resumption(f), Core::Var(i, _) if *i == d) => Some(Rc::new(Core::App(f.clone(), applied_where_used(a, d, dom)))),
        _ => None,
    })
}

/// `c`, a resumption there as often as wanted taken out of its box.
fn resumption(c: &Rc<Core>) -> &Rc<Core> {
    match &**c {
        Core::Unbox(e) => resumption(e),
        Core::Runtime(_, e) => resumption(e),
        _ => c,
    }
}

/// What the resumption `d`, which takes a `dom`, is given by `c`, if each way
/// through that ends in giving it something, and does nothing else with it.
fn resumed_with(c: &Rc<Core>, d: usize, dom: &Rc<Core>) -> Option<Rc<Core>> {
    let uses = |c: &Rc<Core>| {
        let found = std::cell::Cell::new(false);
        c.transform(d, &|c, d| {
            if matches!(&**c, Core::Var(i, _) if *i == d) {
                found.set(true);
            }
            None
        });
        found.get()
    };
    match &**c {
        Core::Runtime(Note::Has(_), e) => resumed_with(e, d, dom),
        Core::Runtime(Note::At(place), e) => resumed_with(e, d, dom).map(|given| Rc::new(Core::Runtime(Note::At(place.clone()), given))),
        // (one whose constructor its type forces has one way through)
        Core::Runtime(Note::Forced, e) => match &**e {
            Core::Case(scrutinee, alts) => {
                let [a] = &alts[..] else { return None };
                let a = idyllic_typecheck::core::CaseAlt { body: resumed_with(&a.body, d + a.vars.len(), dom)?, ..a.clone() };
                Some(Rc::new(Core::Runtime(Note::Forced, Rc::new(Core::Case(scrutinee.clone(), Rc::new(vec![a]))))))
            }
            _ => None,
        },
        Core::App(f, given) if matches!(&**f, Core::Var(i, _) if *i == d) => (!uses(given)).then(|| given.clone()),
        Core::Let(x, rhs, body) if !uses(rhs) => Some(Rc::new(Core::Let(x.clone(), rhs.clone(), resumed_with(body, d + 1, dom)?))),
        Core::Case(scrutinee, alts) if !alts.is_empty() && !uses(scrutinee) => {
            let alts: Option<Vec<_>> = alts
                .iter()
                .map(|a| Some(idyllic_typecheck::core::CaseAlt { body: resumed_with(&a.body, d + a.vars.len(), dom)?, ..a.clone() }))
                .collect();
            let whole = Rc::new(Core::Case(scrutinee.clone(), Rc::new(alts?)));
            Some(Rc::new(Core::Runtime(Note::Has(shifted(dom, d + 1)), whole)))
        }
        _ => None,
    }
}

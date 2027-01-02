//! The reference interpreter for Idyll: a CEK machine for elaborated Core.
//!
//! This is the specification of what an Idyll program *computes*.  It is
//! meant to be read, and to be obviously right, rather than to be fast: the
//! compiler lowers the same Core to Cut, which Idyll's runtimes run --
//! Glade, its bytecode, and Silo, native code -- and what they compute has
//! to agree with what happens here.  `tests/spec.rs` holds Glade to that.
//!
//! # The machine
//!
//! A state is a **C**ontrol — a term to evaluate in an environment, or a
//! value being returned — an **E**nvironment, and a **K**ontinuation: an
//! explicit stack of [`Frame`]s saying what to do with the value once there
//! is one.  One step either takes a term apart, pushing a frame for what is
//! left to do, or hands a value to the frame on top.  So the interpreter
//! never recurses, and a deep computation needs a big `Vec`, not a big Rust
//! stack.
//!
//! ```text
//! eval  x          E  K        →  ret E(x)                K
//! eval  \x -> b    E  K        →  ret ⟨\x -> b, E⟩         K
//! eval  f a        E  K        →  eval f  E               arg(a, E) : K
//! ret   v             arg(a, E) : K  →  eval a  E        call(v) : K
//! ret   w             call(⟨\x -> b, E⟩) : K  →  eval b  E, x ↦ w   K
//! eval  let x = e in b   E  K  →  eval e  E               let(b, E) : K
//! ret   v             let(b, E) : K  →  eval b  E, x ↦ v   K
//! eval  case e of alts   E  K  →  eval e  E               case(alts, E) : K
//! ret   C v..         case(alts, E) : K  →  eval body  E, x.. ↦ v..   K
//! ```
//!
//! # What it means to run Core
//!
//! Core is a dependently typed lambda calculus, and most of what is in a
//! term is there for the type checker.  Running it means deciding, rule by
//! rule, what is *computation*:
//!
//! * **Call by value, left to right.**  A function is evaluated before its
//!   argument, an argument before the call, a `let`'s right-hand side before
//!   its body, a scrutinee before its alternatives.
//! * **Types and grades are erased.**  `Type`, `Int`, function types, boxes'
//!   types and grade arithmetic evaluate to [`Value::Erased`], as do the
//!   declared data types.
//! * **What is never used is never computed.**  A term the elaborator marked
//!   [`Note::Erased`] — an argument to a grade-`0` parameter, which includes
//!   every implicit type argument, or the contents of a grade-`0` box — is
//!   [`Value::Erased`] without being looked at, so one that would loop
//!   forever does no harm.  Likewise the type parameters a constructor is
//!   applied to, and anything a type is applied to.
//! * **Recursive definitions are constants** in Core ([`Core::Opaque`]),
//!   with their bodies kept to one side ([`RecDef`]).  Referring to one
//!   evaluates its body again, in the context it was defined in.  For a
//!   function that only builds a closure; for anything else it recomputes
//!   the value, which is also what the compiled code does.
//! * **Metavariables** the checker solved stand for their solutions, which
//!   are closed terms.
//! * Integers are 64 bits and wrap, as the runtime's are.
//!
//! * **Natives** (`@native arrayGet : ..`) are what their documentation in
//!   `idyllic_builtins::Native` says.  An array is a value holding its
//!   elements; setting one makes a new array, the old one untouched.
//!
//! The answer is shown as the REPL shows it: numbers, strings, `True`,
//! `()`, boxes as `[v]`, a natural number (of a type made like Std's `Nat`)
//! as the number it counts, constructors applied to their fields, lists with
//! their `::` written infix, arrays as `#[a; b]`.  A function or a type has
//! nothing to show.

use idyllic_ast::Lit;
use idyllic_builtins::num::{self, Number};
use idyllic_builtins::{strings, Builtin, IntResult, Native, Prim};
use idyllic_typecheck::core::{CaseAlt, CoMethod, Core, Head, Note, OpClause};
use idyllic_typecheck::handlers::OpInfo;
use idyllic_typecheck::natives::NativeInfo;
use idyllic_typecheck::{CtorInfo, RecDef, TypeCheckResult};
use idyllic_world::{Answer, Arg, Stop, World};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Values and environments
// ---------------------------------------------------------------------------

/// What a term evaluates to.
#[derive(Clone, Debug)]
pub enum Value {
    Int(i64),
    /// A sized integer or a float (an `Int` is [`Value::Int`]).
    Num(Number),
    Str(Rc<str>),
    /// A character, a Unicode scalar value.
    Char(char),
    Bool(bool),
    Unit,
    /// A constructor applied to all its fields. `nat` if it is a zero or a
    /// successor of a type of natural numbers (`CtorInfo::nat`), which is
    /// shown as the number it counts; `list` if it is a list's `Nil` or `::`
    /// (`CtorInfo::list`), which is shown as a list literal is written.
    Con { name: Rc<str>, tag: usize, fields: Vec<Rc<Value>>, nat: bool, list: bool },
    /// A promoted value, `[v]`.
    Box(Rc<Value>),
    /// A lambda and the environment it was made in.
    Closure { env: Env, body: Rc<Core> },
    /// A codata value (docs/CODATA.md): what each destructor gives, each
    /// worked out when it observes the value, in the environment it was
    /// made in.
    Object { env: Env, methods: Rc<Vec<CoMethod>> },
    /// A destructor given `seen` of its type's `params`, waiting for them
    /// and then for the value it observes.
    Dtor { dtor: usize, params: usize, seen: usize },
    /// A primitive operation, waiting for the rest of its arguments.
    Prim { prim: Prim, args: Vec<Rc<Value>> },
    /// A constructor still waiting for arguments: `seen` of them have come,
    /// the first `info.params` of which are erased type parameters.
    Ctor { info: Rc<CtorInfo>, seen: usize, fields: Vec<Rc<Value>> },
    /// An operation still waiting for arguments: `seen` of them have come,
    /// the first `info.erased` of which are erased, and the rest are `args`.
    /// It is performed once it has `info.arity` of those.
    Op { op: usize, info: Rc<OpInfo>, seen: usize, args: Vec<Rc<Value>> },
    /// An array, of its elements.
    Array(Vec<Rc<Value>>),
    /// A native still waiting for arguments: `seen` of them have come, the
    /// first `info.params` of which are erased, and the rest are `args`.
    Native { info: NativeInfo, seen: usize, args: Vec<Rc<Value>> },
    /// The rest of a handled computation, from where it performed an
    /// operation up to and including its handler: frames to put back.
    Resumption(Rc<Vec<Frame>>),
    /// A mutable cell (`Ref.new`), which may be shared: every value that is
    /// it sees what is put in it.
    Ref(Rc<std::cell::RefCell<Rc<Value>>>),
    /// A thunk (`delay`), which may be shared: what is put off until it is
    /// forced, and from then on what that gave, kept.
    Thunk(Rc<std::cell::RefCell<Thunk>>),
    /// A value in a compact region, and the region (`Std.Compact`).
    /// Nothing is copied here -- a value is shared as it is -- so a region
    /// is only what makes `compactSize` agree with the runtimes'.
    Compact(Rc<Value>, Rc<std::cell::RefCell<Region>>),
    /// A type, a grade, or something never used: nothing at run time.
    Erased,
}

/// What a thunk holds.
#[derive(Clone, Debug)]
pub enum Thunk {
    /// the function of `()` it was made with, not yet run
    Put(Rc<Value>),
    /// the function of the thunk itself it was made with (`fix`), not yet
    /// run
    Tied(Rc<Value>),
    /// what that gave, the first time it was forced
    Kept(Rc<Value>),
}

/// What a compact region holds, as far as sizing it goes: every value put
/// in (which keeps each node alive, so an address counted is never reused
/// for another), the nodes already counted, and the slots of Glade's heap
/// they would take.
#[derive(Debug, Default)]
pub struct Region {
    roots: Vec<Rc<Value>>,
    seen: std::collections::HashSet<*const Value>,
    slots: usize,
}

/// Bytes one slot of Glade's heap takes.
const SLOT_BYTES: usize = 8;

/// Slots an object of `len` fields takes on Glade: a header of two words,
/// and -- unless its fields share one descriptor (`uniform`: an array) --
/// a word of descriptors for every 16 fields past the eighth; then the
/// fields.
fn object_slots(uniform: bool, len: usize) -> usize {
    let header = if uniform || len <= 8 { 2 } else { 2 + (len - 8).div_ceil(16) };
    header + len
}

/// Put `v` in `region`: check that it can go in, and count the slots it
/// adds, each node once and nothing the region holds already, as the
/// runtimes share what is in a region rather than copy it again. What
/// cannot go in is anything that changes or runs: a cell, or a function.
/// A refusal leaves the region as it was.
fn compact_into(region: &std::cell::RefCell<Region>, v: &Rc<Value>) -> Result<(), EvalError> {
    let refused = |what: &str| EvalError::Stopped(format!("compact: cannot compact {what}; a compact region holds only immutable data"));
    let mut r = region.borrow_mut();
    let mut new = std::collections::HashSet::new();
    let mut slots = 0;
    let mut stack = vec![v.clone()];
    while let Some(v) = stack.pop() {
        let mut first = |p: &Rc<Value>| !r.seen.contains(&Rc::as_ptr(p)) && new.insert(Rc::as_ptr(p));
        match &*v {
            Value::Con { fields, .. } => {
                if first(&v) {
                    let held: Vec<_> = fields.iter().filter(|f| !matches!(***f, Value::Erased)).cloned().collect();
                    slots += object_slots(false, held.len());
                    stack.extend(held);
                }
            }
            Value::Array(items) => {
                if first(&v) {
                    slots += object_slots(true, items.len());
                    stack.extend(items.iter().cloned());
                }
            }
            Value::Compact(inner, _) => {
                if first(&v) {
                    slots += object_slots(false, 1);
                    stack.push(inner.clone());
                }
            }
            Value::Box(inner) => stack.push(inner.clone()),
            Value::Ref(_) => return Err(refused("a Ref")),
            Value::Thunk(_) => return Err(refused("a thunk")),
            Value::Closure { .. } | Value::Prim { .. } | Value::Ctor { .. } | Value::Op { .. } | Value::Native { .. } | Value::Resumption(_) => {
                return Err(refused("a function"))
            }
            Value::Object { .. } | Value::Dtor { .. } => return Err(refused("a codata value")),
            Value::Int(_) | Value::Num(_) | Value::Str(_) | Value::Char(_) | Value::Bool(_) | Value::Unit | Value::Erased => {}
        }
    }
    r.seen.extend(new);
    r.slots += slots;
    r.roots.push(v.clone());
    Ok(())
}

/// An environment: a persistent list of values, innermost first, so that a
/// de Bruijn index counts along it.  Extending one shares the rest.
///
/// A program's top-level definitions are in it too, thousands of them where
/// a library is linked in, and a recursive definition's body belongs where
/// it was defined, out past them: walked a value at a time, each variable
/// and each call took as long as the program had definitions.  So each cell
/// has a way further out as well, `jump`, and a value is found in a number
/// of moves that grows as the logarithm of how many there are (Myers, *An
/// applicative random-access stack*, 1983).
#[derive(Clone, Debug, Default)]
pub struct Env(Option<Rc<Cell>>);

struct Cell {
    value: Rc<Value>,
    next: Env,
    /// the environment as it was some way further out: one that `next` has
    /// too, so that it is never the last to hold anything
    jump: Env,
    /// how many values the environment holds: its innermost one's level + 1
    len: usize,
}

/// (but for `jump`, which says again what `next` does)
impl std::fmt::Debug for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cell").field("value", &self.value).field("next", &self.next).field("len", &self.len).finish()
    }
}

impl Env {
    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |c| c.len)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// How far out its innermost cell's `jump` goes, and that cell's in turn.
    fn jump(&self) -> &Env {
        const OUTERMOST: &Env = &Env(None);
        self.0.as_ref().map_or(OUTERMOST, |c| &c.jump)
    }

    pub fn push(&self, value: Rc<Value>) -> Env {
        // (two jumps of one length in a row are made one, twice as long and
        // one more)
        let (one, two) = (self.jump(), self.jump().jump());
        let even = self.len() - one.len() == one.len() - two.len();
        let jump = if even && !self.is_empty() { two } else { self };
        Env(Some(Rc::new(Cell { value, next: self.clone(), jump: jump.clone(), len: self.len() + 1 })))
    }

    /// The value at de Bruijn index `i`.
    fn get(&self, i: usize) -> Option<Rc<Value>> {
        let at = self.out_to(self.len().checked_sub(i)?);
        at.0.as_ref().map(|c| c.value.clone())
    }

    /// The outermost `lvl` values: the environment as it was when it was
    /// that long, which is where a recursive definition's body belongs.
    fn at_level(&self, lvl: usize) -> Option<Env> {
        (lvl <= self.len()).then(|| self.out_to(lvl).clone())
    }

    /// The environment as it was when it held `len` values, if it holds as
    /// many.
    fn out_to(&self, len: usize) -> &Env {
        let mut at = self;
        while let Some(cell) = at.0.as_ref().filter(|c| c.len > len) {
            at = if cell.jump.len() >= len { &cell.jump } else { &cell.next };
        }
        at
    }
}

// Values and environments nest as deeply as the data does — a list of a
// million elements is a million nested values — and the drop glue Rust
// derives would recurse once per level and overflow the stack.  So both are
// taken apart with an explicit stack instead: whatever a value holds is
// moved out onto it, and dropped from there once nothing else shares it.

/// Something to be dropped, once its last reference is.
enum Garbage {
    Value(Rc<Value>),
    Cell(Rc<Cell>),
}

thread_local! {
    /// What a field holds once its contents have been moved out.
    static HOLLOW: Rc<Value> = Rc::new(Value::Unit);
}

fn hollow() -> Rc<Value> {
    // (a value dropped while the thread is being torn down gets a fresh one)
    HOLLOW.try_with(Rc::clone).unwrap_or_else(|_| Rc::new(Value::Unit))
}

fn dismantle(mut pending: Vec<Garbage>) {
    while let Some(g) = pending.pop() {
        // (what is dropped here has had its contents moved out, so dropping
        // it does not recurse)
        match g {
            Garbage::Value(v) => {
                if let Ok(mut v) = Rc::try_unwrap(v) {
                    v.hand_over(&mut pending);
                }
            }
            Garbage::Cell(c) => {
                if let Ok(mut c) = Rc::try_unwrap(c) {
                    c.hand_over(&mut pending);
                }
            }
        }
    }
}

impl Value {
    /// Move whatever this value holds onto `out`.
    fn hand_over(&mut self, out: &mut Vec<Garbage>) {
        match self {
            Value::Con { fields, .. }
            | Value::Prim { args: fields, .. }
            | Value::Ctor { fields, .. }
            | Value::Op { args: fields, .. }
            | Value::Array(fields)
            | Value::Native { args: fields, .. } => {
                out.extend(fields.drain(..).map(Garbage::Value));
            }
            Value::Box(inner) => out.push(Garbage::Value(std::mem::replace(inner, hollow()))),
            Value::Closure { env, .. } | Value::Object { env, .. } => out.extend(env.0.take().map(Garbage::Cell)),
            // (a resumption's frames are few, and dropped the ordinary way;
            // and a cell, which may be shared, when its last holder is: one
            // that holds itself, a knot tied through it, is never dropped)
            Value::Int(_)
            | Value::Num(_)
            | Value::Str(_)
            | Value::Char(_)
            | Value::Bool(_)
            | Value::Unit
            | Value::Erased
            | Value::Dtor { .. }
            | Value::Resumption(_)
            | Value::Ref(_)
            | Value::Thunk(_) => {}
            // (a region holds what was put in it, and is dropped with the
            // last compact of it, the ordinary way)
            Value::Compact(inner, _) => out.push(Garbage::Value(std::mem::replace(inner, hollow()))),
        }
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        self.hand_over(&mut pending);
        dismantle(pending);
    }
}

impl Cell {
    fn hand_over(&mut self, out: &mut Vec<Garbage>) {
        out.push(Garbage::Value(std::mem::replace(&mut self.value, hollow())));
        // (`next` holds what `jump` does)
        self.jump = Env(None);
        out.extend(self.next.0.take().map(Garbage::Cell));
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        self.hand_over(&mut pending);
        dismantle(pending);
    }
}

// ---------------------------------------------------------------------------
// The machine
// ---------------------------------------------------------------------------

/// What to do with a value, once there is one.
#[derive(Clone, Debug)]
pub enum Frame {
    /// A handled computation: what its value becomes, and what its
    /// operations do.  Performing one takes the frames down to here.
    Handle { ret: Rc<Core>, ops: Rc<Vec<OpClause>>, env: Env },
    /// The function of an application has been evaluated; the argument is
    /// next.
    Arg { arg: Rc<Core>, env: Env },
    /// The argument has been evaluated too; now the call.
    Call { fun: Rc<Value> },
    /// The scrutinee of a `case`; the alternatives are next.
    Case { alts: Rc<Vec<CaseAlt>>, env: Env },
    /// The right-hand side of a `let`; the body is next.
    Let { body: Rc<Core>, env: Env },
    /// The contents of a promotion `[e]`.
    BoxIntro,
    /// What `unbox` is to take apart.
    Unbox,
    /// What a destructor observes, by the unique of its name.
    Proj(usize),
    /// What a thunk's function gives, the first time it is forced: kept
    /// in the thunk, then given on.
    Memo(Rc<std::cell::RefCell<Thunk>>),
}

/// The control: a term to evaluate, or a value to return.
enum Control {
    Eval(Rc<Core>, Env),
    Return(Rc<Value>),
    /// An operation, given its argument, looking for its handler.
    Perform(usize, Vec<Rc<Value>>),
    /// A resumption, given a value: its frames go back on.
    Resume(Rc<Vec<Frame>>, Rc<Value>),
    /// A goal, `?name`, reached: the program stops, saying so.
    Goal(String),
    /// A thunk forced for the first time: its function applied to `()`, or
    /// to the thunk, with what it gives to be kept.
    Force(Rc<std::cell::RefCell<Thunk>>, Rc<Value>, Rc<Value>),
}

/// Why evaluation stopped without an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// Still going after the steps it was given.
    OutOfFuel,
    /// Nowhere to go: a term that could not have type checked.
    Stuck(String),
    /// An error of the program's own: dividing by zero, an index outside an
    /// array.
    Stopped(String),
    /// The program ended itself: `exit n`.
    Exited(i32),
    /// `fail message`: a test failed.
    TestFailed(String),
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::OutOfFuel => write!(f, "out of fuel"),
            EvalError::Stuck(why) => write!(f, "stuck: {why}"),
            EvalError::Stopped(why) => f.write_str(why),
            EvalError::Exited(code) => write!(f, "exited with {code}"),
            EvalError::TestFailed(why) => write!(f, "test failed: {why}"),
        }
    }
}

fn stuck<T>(why: impl Into<String>) -> Result<T, EvalError> {
    Err(EvalError::Stuck(why.into()))
}

/// How evaluation ended.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub value: Rc<Value>,
    /// How the REPL shows it, if it is plain data.
    pub answer: Option<String>,
    /// How many steps it took.
    pub steps: u64,
    /// What it wrote to the console.
    pub output: String,
}

/// What the machine needs to know about the program besides the term: the
/// bodies of the recursive definitions, the constructors, the data types,
/// and the solutions of the metavariables.
struct Program<'c> {
    rec_defs: HashMap<usize, &'c RecDef>,
    ctors: HashMap<usize, Rc<CtorInfo>>,
    ops: HashMap<usize, Rc<OpInfo>>,
    natives: HashMap<usize, NativeInfo>,
    type_constructors: Vec<usize>,
    meta_solutions: &'c [Option<Rc<Core>>],
    /// each destructor, by unique: how many type parameters it is given
    /// before what it observes
    dtors: HashMap<usize, usize>,
    /// whether the answer is the text to show, as it is: what its type's
    /// `Debug` instance wrote (`TypeCheckResult::answer_debug`)
    answer_text: bool,
}

/// Evaluate a checked program's trailing expression, taking at most `fuel`
/// steps.  `None` if it has no expression, only declarations.
pub fn evaluate(checked: &TypeCheckResult, fuel: u64) -> Option<Result<Outcome, EvalError>> {
    let mut world = World::captured();
    let result = evaluate_in(checked, fuel, &mut world)?;
    Some(result.map(|outcome| Outcome { output: world.into_output(), ..outcome }))
}

/// The same, in `world`, which does the operations of the world's effects
/// that the program does not handle itself (see [`idyllic_world`]).  What
/// they print is there even if the program stops early; the outcome's
/// `output` is left empty.
pub fn evaluate_in(checked: &TypeCheckResult, fuel: u64, world: &mut World) -> Option<Result<Outcome, EvalError>> {
    evaluate_watched(checked, fuel, world, &mut |_| None)
}

/// How often, in steps, [`evaluate_watched`] asks its watch whether to go on.
pub const WATCHED_EVERY: u64 = 1 << 16;

/// The same, asking `watch` every [`WATCHED_EVERY`] steps, with how many
/// were taken, whether to go on: what it answers, if anything, is why not,
/// and the run stops there with [`EvalError::Stopped`]. What runs at
/// compile time is watched so, for how long it takes and how much memory.
pub fn evaluate_watched(
    checked: &TypeCheckResult,
    fuel: u64,
    world: &mut World,
    watch: &mut dyn FnMut(u64) -> Option<String>,
) -> Option<Result<Outcome, EvalError>> {
    let term = checked.program.clone()?;
    let program = Program {
        rec_defs: checked.rec_defs.iter().map(|d| (d.unique, d)).collect(),
        ctors: checked.ctors.iter().map(|(u, info)| (*u, Rc::new(info.clone()))).collect(),
        ops: checked.ops.iter().map(|(u, info)| (*u, Rc::new(info.clone()))).collect(),
        natives: checked.natives.clone(),
        type_constructors: checked.type_constructors.clone(),
        meta_solutions: &checked.meta_solutions,
        dtors: checked.dtors.iter().map(|(u, info)| (*u, info.params)).collect(),
        answer_text: checked.answer_debug,
    };
    Some(program.run(term, initial_env(), fuel, world, watch))
}

/// The context every program is elaborated in: the builtin types, then the
/// primitive operations.
pub fn initial_env() -> Env {
    let types = Builtin::ALL.iter().map(|_| Value::Erased);
    let prims = Prim::ALL.iter().map(|&prim| Value::Prim { prim, args: Vec::new() });
    types.chain(prims).fold(Env::default(), |env, v| env.push(Rc::new(v)))
}

impl Program<'_> {
    fn run(
        &self,
        term: Rc<Core>,
        env: Env,
        fuel: u64,
        world: &mut World,
        watch: &mut dyn FnMut(u64) -> Option<String>,
    ) -> Result<Outcome, EvalError> {
        let mut control = Control::Eval(term, env);
        let mut kont: Vec<Frame> = Vec::new();
        let mut steps = 0;
        loop {
            if steps == fuel {
                return Err(EvalError::OutOfFuel);
            }
            if steps % WATCHED_EVERY == WATCHED_EVERY - 1 {
                if let Some(why) = watch(steps) {
                    return Err(EvalError::Stopped(why));
                }
            }
            steps += 1;
            control = match control {
                Control::Eval(term, env) => self.eval(&term, env, &mut kont)?,
                Control::Return(value) => match kont.pop() {
                    None => {
                        let answer = match (&*value, self.answer_text) {
                            (Value::Str(s), true) => Some(s.to_string()),
                            _ => show(&value),
                        };
                        return Ok(Outcome { value, answer, steps, output: String::new() });
                    }
                    Some(frame) => self.ret(value, frame, &mut kont)?,
                },
                Control::Perform(op, arg) => self.perform(op, arg, &mut kont, world)?,
                Control::Resume(frames, value) => {
                    kont.extend(frames.iter().cloned());
                    Control::Return(value)
                }
                Control::Force(thunk, f, arg) => {
                    kont.push(Frame::Memo(thunk));
                    apply(&f, arg)?
                }
                // as a program that gives up does: said on standard error,
                // then exit status 1
                Control::Goal(name) => {
                    let _ = world.perform("writeError", &[Arg::Str(format!("reached the goal ?{name}\n").into())]);
                    return Err(EvalError::Exited(1));
                }
            };
        }
    }

    /// Take a term apart: return what it is already, or start on its first
    /// part and push a frame for the rest.
    fn eval(&self, term: &Rc<Core>, env: Env, kont: &mut Vec<Frame>) -> Result<Control, EvalError> {
        let value = |v: Value| Ok(Control::Return(Rc::new(v)));
        match &**term {
            // types and grades are not there at run time
            Core::Type(_)
            | Core::LitTy(_)
            | Core::Pi { .. }
            | Core::BoxTy(..)
            | Core::Once(_)
            | Core::GradeLit(_)
            | Core::GradeAdd(..)
            | Core::GradeMul(..)
            | Core::GradeRange(..)
            | Core::Comp(..)
            | Core::Row(..) => value(Value::Erased),
            Core::Handle(body, ret, ops) => {
                kont.push(Frame::Handle { ret: ret.clone(), ops: ops.clone(), env: env.clone() });
                Ok(Control::Eval(body.clone(), env))
            }
            Core::Lit(lit) => value(match lit {
                Lit::Int(n) => Value::Int(*n),
                Lit::Word(w, b) => Value::Num(Number::Word(*w, *b)),
                Lit::Float(x) => Value::Num(Number::Float(f64::from_bits(*x))),
                Lit::Float32(x) => Value::Num(Number::Float32(f32::from_bits(*x))),
                Lit::Str(s) => Value::Str(s.as_str().into()),
                Lit::Char(c) => Value::Char(*c),
                Lit::Bool(b) => Value::Bool(*b),
                Lit::Unit => Value::Unit,
            }),
            Core::Prim(prim) => value(Value::Prim { prim: *prim, args: Vec::new() }),
            Core::Var(i, name) => match env.get(*i) {
                Some(v) => Ok(Control::Return(v)),
                None => stuck(format!("{name} is not in the environment")),
            },
            Core::Opaque(unique, name) => {
                if self.type_constructors.contains(unique) {
                    return value(Value::Erased);
                }
                if let Some(info) = self.ctors.get(unique) {
                    return value(saturate(info.clone(), 0, Vec::new()));
                }
                if let Some(info) = self.ops.get(unique) {
                    return value(Value::Op { op: *unique, info: info.clone(), seen: 0, args: Vec::new() });
                }
                if let Some(info) = self.natives.get(unique) {
                    return value(Value::Native { info: *info, seen: 0, args: Vec::new() });
                }
                // a destructor, as a function: given its type's parameters,
                // and then what it observes
                if let Some(&params) = self.dtors.get(unique) {
                    return value(Value::Dtor { dtor: *unique, params, seen: 0 });
                }
                // a recursive definition: its body, where it was defined
                let Some(def) = self.rec_defs.get(unique) else { return stuck(format!("no definition of {name}")) };
                match env.at_level(def.lvl) {
                    Some(outer) => Ok(Control::Eval(def.core.clone(), outer)),
                    None => stuck(format!("{name} is used outside the context it was defined in")),
                }
            }
            Core::Meta(m) => match self.meta_solutions.get(*m).cloned().flatten() {
                Some(solution) => Ok(Control::Eval(solution, env)),
                None => stuck(format!("metavariable ?{m} was never solved")),
            },
            // never looked at, so never computed
            Core::Runtime(Note::Erased, _) => value(Value::Erased),
            Core::Runtime(Note::Goal(name), _) => Ok(Control::Goal(name.clone())),
            // a match its type decides: the one alternative, all erased
            Core::Runtime(Note::Forced, inner) => match &**inner {
                Core::Case(_, alts) => match alts.first() {
                    Some(alt) => {
                        let env = alt.vars.iter().fold(env, |env, _| env.push(Rc::new(Value::Erased)));
                        Ok(Control::Eval(alt.body.clone(), env))
                    }
                    None => stuck("a case that cannot happen happened"),
                },
                _ => Ok(Control::Eval(inner.clone(), env)),
            },
            Core::Runtime(Note::Binds { .. } | Note::Has(_) | Note::At(_), inner) => Ok(Control::Eval(inner.clone(), env)),
            Core::Lam(_, body) => value(Value::Closure { env, body: body.clone() }),
            Core::App(f, a) => {
                kont.push(Frame::Arg { arg: a.clone(), env: env.clone() });
                Ok(Control::Eval(f.clone(), env))
            }
            Core::Case(scrutinee, alts) => {
                kont.push(Frame::Case { alts: alts.clone(), env: env.clone() });
                Ok(Control::Eval(scrutinee.clone(), env))
            }
            Core::Let(_, e, body) => {
                kont.push(Frame::Let { body: body.clone(), env: env.clone() });
                Ok(Control::Eval(e.clone(), env))
            }
            Core::BoxIntro(e) => {
                kont.push(Frame::BoxIntro);
                Ok(Control::Eval(e.clone(), env))
            }
            Core::Unbox(e) => {
                kont.push(Frame::Unbox);
                Ok(Control::Eval(e.clone(), env))
            }
            Core::Cocase(methods) => value(Value::Object { env, methods: methods.clone() }),
            Core::Proj(e, d, _) => {
                kont.push(Frame::Proj(*d));
                Ok(Control::Eval(e.clone(), env))
            }
            Core::Error => stuck("the program contains an error"),
        }
    }

    /// Hand a value to the frame that was waiting for it.
    /// An operation performed: the frames down to its handler become the
    /// resumption, and the handler's clause runs where the handler's value
    /// goes.
    ///
    /// With no handler in the program, it is one of the world's (the
    /// prelude's `Console`), which the runtime handles: it writes to
    /// `output`, and gives back `()`.
    fn perform(&self, op: usize, args: Vec<Rc<Value>>, kont: &mut Vec<Frame>, world: &mut World) -> Result<Control, EvalError> {
        let handles = |f: &Frame| matches!(f, Frame::Handle { ops, .. } if ops.iter().any(|c| c.op == op));
        let Some(at) = kont.iter().rposition(handles) else {
            let name = self.ops.get(&op).map_or("", |info| info.name.as_str());
            let args: Vec<Arg> = args.iter().map(|a| world_arg(a)).collect();
            return match world.perform(name, &args) {
                None => stuck("an operation with no handler for it"),
                Some(Err(Stop::Exit(code))) => Err(EvalError::Exited(code)),
                Some(Err(Stop::Failed(why))) => Err(EvalError::TestFailed(why)),
                Some(Err(Stop::Refused(why))) => Err(EvalError::Stopped(why)),
                Some(Ok(answer)) => Ok(Control::Return(Rc::new(answer_value(answer)))),
            };
        };
        let frames = kont.split_off(at);
        let Frame::Handle { ops, env, .. } = &frames[0] else { unreachable!("found above") };
        let clause = ops.iter().find(|c| c.op == op).expect("found above");
        let mut env = env.clone();
        let mut body = clause.body.clone();
        for _ in 0..clause.erased {
            body = under_lambda(&body)?;
            env = env.push(Rc::new(Value::Erased));
        }
        for arg in args {
            body = under_lambda(&body)?;
            env = env.push(arg);
        }
        body = under_lambda(&body)?;
        env = env.push(Rc::new(Value::Resumption(Rc::new(frames))));
        Ok(Control::Eval(body, env))
    }

    fn ret(&self, v: Rc<Value>, frame: Frame, kont: &mut Vec<Frame>) -> Result<Control, EvalError> {
        match frame {
            // the handled computation's value, to the `return` clause
            Frame::Handle { ret, env, .. } => Ok(Control::Eval(under_lambda(&ret)?, env.push(v))),
            Frame::Arg { arg, env } => {
                if evaluates_argument(&v) {
                    kont.push(Frame::Call { fun: v });
                    Ok(Control::Eval(arg, env))
                } else {
                    apply(&v, Rc::new(Value::Erased))
                }
            }
            Frame::Call { fun } => apply(&fun, v),
            Frame::Case { alts, env } => {
                for alt in alts.iter() {
                    let fields: &[Rc<Value>] = match (alt.head, &*v) {
                        (Head::Bool(b), Value::Bool(c)) if b == *c => &[],
                        (Head::Con(u), Value::Con { tag, fields, .. })
                            if self.ctors.get(&u).is_some_and(|info| info.tag == *tag) =>
                        {
                            fields
                        }
                        _ => continue,
                    };
                    // the alternative binds the constructor's erased
                    // arguments first, then its fields; the last field is
                    // the innermost binder
                    let erased = alt.vars.len().saturating_sub(fields.len());
                    let env = (0..erased).fold(env, |env, _| env.push(Rc::new(Value::Erased)));
                    let env = fields.iter().fold(env, |env, f| env.push(f.clone()));
                    return Ok(Control::Eval(alt.body.clone(), env));
                }
                stuck("no alternative matches")
            }
            Frame::Let { body, env } => Ok(Control::Eval(body, env.push(v))),
            Frame::BoxIntro => Ok(Control::Return(Rc::new(Value::Box(v)))),
            Frame::Unbox => match &*v {
                Value::Box(inner) => Ok(Control::Return(inner.clone())),
                _ => stuck("unboxing something that is not a box"),
            },
            Frame::Proj(d) => observe(&v, d),
            Frame::Memo(thunk) => {
                *thunk.borrow_mut() = Thunk::Kept(v.clone());
                Ok(Control::Return(v))
            }
        }
    }
}

/// Whether applying `fun` looks at its argument.  A type applied to
/// anything is still a type, and a constructor's type parameters are erased:
/// neither argument is computed.
fn evaluates_argument(fun: &Value) -> bool {
    match fun {
        Value::Erased => false,
        Value::Ctor { info, seen, .. } => *seen >= info.params,
        Value::Native { info, seen, .. } => *seen >= info.params,
        _ => true,
    }
}

/// A constructor, given `seen` arguments of which these are the `fields`:
/// the value itself once it has them all.
/// One of the world's arguments, for a value.
fn world_arg(v: &Value) -> Arg {
    match v {
        Value::Int(n) => Arg::Int(*n),
        Value::Str(s) => Arg::Str(s.clone()),
        Value::Array(items) => Arg::Seq(items.iter().map(|x| world_arg(x)).collect()),
        // a byte, of `writeBytes`'s array
        Value::Num(Number::Word(_, w)) => Arg::Int(*w as i64),
        Value::Con { name, fields, .. } if &**name == "Nothing" && fields.is_empty() => Arg::Opt(None),
        Value::Con { name, fields, .. } if &**name == "Just" && fields.len() == 1 => Arg::Opt(Some(Box::new(world_arg(&fields[0])))),
        // `()`, and whatever else carries nothing an operation reads
        _ => Arg::Int(0),
    }
}

/// A value, for one of the world's answers.
fn answer_value(answer: Answer) -> Value {
    match answer {
        Answer::Unit => Value::Unit,
        Answer::Int(n) => Value::Int(n),
        Answer::Bool(b) => Value::Bool(b),
        Answer::Str(s) => Value::Str(s),
        Answer::Con(name, tag, fields) => {
            // (the world's answers are Std's data, whose lists are `List`)
            let list = matches!((name, fields.len()), ("Nil", 0) | ("::", 2));
            Value::Con { name: name.into(), tag, fields: fields.into_iter().map(|f| Rc::new(answer_value(f))).collect(), nat: false, list }
        }
        Answer::Array(items) => Value::Array(items.into_iter().map(|x| Rc::new(answer_value(x))).collect()),
        Answer::Bytes(bytes) => Value::Array(
            bytes.into_iter().map(|b| Rc::new(Value::Num(Number::Word(idyllic_builtins::Width::U8, u64::from(b))))).collect(),
        ),
    }
}

fn saturate(info: Rc<CtorInfo>, seen: usize, fields: Vec<Rc<Value>>) -> Value {
    if seen == info.params + info.fields {
        Value::Con { name: info.name.as_str().into(), tag: info.tag, fields, nat: info.nat, list: info.list }
    } else {
        Value::Ctor { info, seen, fields }
    }
}

/// What the destructor `d` observes of `v`: its method, run where the value
/// was made.
fn observe(v: &Value, d: usize) -> Result<Control, EvalError> {
    match v {
        Value::Object { env, methods } => match methods.iter().find(|m| m.dtor == d) {
            Some(m) => Ok(Control::Eval(m.body.clone(), env.clone())),
            None => stuck("a codata value has no method for this destructor"),
        },
        _ => stuck("observing something that is not a codata value"),
    }
}

fn apply(fun: &Value, arg: Rc<Value>) -> Result<Control, EvalError> {
    let value = |v: Value| Ok(Control::Return(Rc::new(v)));
    match fun {
        Value::Closure { env, body } => Ok(Control::Eval(body.clone(), env.push(arg))),
        Value::Dtor { dtor, params, seen } if seen < params => value(Value::Dtor { dtor: *dtor, params: *params, seen: seen + 1 }),
        Value::Dtor { dtor, .. } => observe(&arg, *dtor),
        Value::Prim { prim, args } => {
            let mut args = args.clone();
            args.push(arg);
            if args.len() < prim.arity() {
                return value(Value::Prim { prim: *prim, args });
            }
            if let (Prim::StrAppend, Value::Str(a), Value::Str(b)) = (prim, &*args[0], &*args[1]) {
                return value(Value::Str(format!("{a}{b}").into()));
            }
            let (Value::Int(a), Value::Int(b)) = (&*args[0], &*args[1]) else {
                return stuck(format!("{} is applied to something that is not an integer", prim.name()));
            };
            value(match prim.on_ints(*a, *b) {
                Some(IntResult::Int(n)) => Value::Int(n),
                Some(IntResult::Bool(t)) => Value::Bool(t),
                None => return Err(EvalError::Stopped("division by zero".into())),
            })
        }
        Value::Ctor { info, seen, fields } => {
            let mut fields = fields.clone();
            if *seen >= info.params {
                fields.push(arg);
            }
            value(saturate(info.clone(), seen + 1, fields))
        }
        Value::Op { op, info, seen, args } if *seen < info.erased => {
            value(Value::Op { op: *op, info: info.clone(), seen: seen + 1, args: args.clone() })
        }
        Value::Op { op, info, seen, args } => {
            let mut args = args.clone();
            args.push(arg);
            if args.len() < info.arity {
                return value(Value::Op { op: *op, info: info.clone(), seen: seen + 1, args });
            }
            Ok(Control::Perform(*op, args))
        }
        Value::Native { info, seen, args } if *seen < info.params => {
            value(Value::Native { info: *info, seen: seen + 1, args: args.clone() })
        }
        Value::Native { info, seen, args } => {
            let mut args = args.clone();
            args.push(arg);
            // (a proof, `arrayAt`'s, comes after what it takes, and is
            // waited for, but not looked at)
            if args.len() < info.native.arity() + info.native.proofs() {
                return value(Value::Native { info: *info, seen: seen + 1, args });
            }
            // (what a compact holds is given back as itself, not a copy of
            // it: a region knows what it holds by where it is, as the
            // runtimes' do, and what is added to it again is not counted
            // again)
            if let (Native::CompactGet, [c]) = (info.native, args.as_slice()) {
                if let Value::Compact(inner, _) = &**c {
                    return Ok(Control::Return(inner.clone()));
                }
            }
            // (a thunk forced runs its function, once: what it gives is kept
            // on the way back, by a frame)
            if let (Native::ThunkForce, [t]) = (info.native, args.as_slice()) {
                return match &**t {
                    Value::Thunk(cell) => match &*cell.borrow() {
                        Thunk::Kept(v) => Ok(Control::Return(v.clone())),
                        Thunk::Put(f) => Ok(Control::Force(cell.clone(), f.clone(), Rc::new(Value::Unit))),
                        Thunk::Tied(f) => Ok(Control::Force(cell.clone(), f.clone(), t.clone())),
                    },
                    _ => stuck("force is given something that is not a thunk"),
                };
            }
            native(info.native, &args).map(|v| Control::Return(Rc::new(v)))
        }
        Value::Resumption(frames) => Ok(Control::Resume(frames.clone(), arg)),
        Value::Erased => value(Value::Erased),
        _ => stuck("applying something that is not a function"),
    }
}

/// A native, given what it takes.
fn native(n: Native, args: &[Rc<Value>]) -> Result<Value, EvalError> {
    let int = |v: &Rc<Value>| match **v {
        Value::Int(i) => Ok(i),
        _ => stuck(format!("{} is given something that is not an integer", n.name())),
    };
    let array = |v: &Rc<Value>| match &**v {
        Value::Array(items) => Ok(items.clone()),
        _ => stuck(format!("{} is given something that is not an array", n.name())),
    };
    let at = |items: &[Rc<Value>], i: i64| {
        usize::try_from(i).ok().filter(|i| *i < items.len()).ok_or_else(|| {
            EvalError::Stopped(format!("index {i} is out of bounds for an array of length {}", items.len()))
        })
    };
    let text = |v: &Rc<Value>| match &**v {
        Value::Str(s) => Ok(s.clone()),
        _ => stuck(format!("{} is given something that is not a string", n.name())),
    };
    // a byte array: an array of `UInt8`s
    let byte = |b: u8| Rc::new(Value::Num(Number::Word(idyllic_builtins::Width::U8, u64::from(b))));
    let bytes = |v: &Rc<Value>| {
        array(v)?
            .iter()
            .map(|b| match **b {
                Value::Num(Number::Word(_, w)) => Ok(w as u8),
                _ => stuck(format!("{} is given something that is not a byte", n.name())),
            })
            .collect::<Result<Vec<u8>, _>>()
    };
    // `Pair [a] b`: how a native gives back two things, the first boxed
    let pair = |a: Rc<Value>, b: Rc<Value>| Value::Con { name: "Pair".into(), tag: 0, fields: vec![Rc::new(Value::Box(a)), b], nat: false, list: false };
    Ok(match n {
        Native::Num(op, ty) => {
            let numbers = args
                .iter()
                .map(|a| match &**a {
                    Value::Int(n) => Ok(Number::Int(*n)),
                    Value::Num(n) => Ok(*n),
                    _ => stuck(format!("{} is given something that is not a number", n.name())),
                })
                .collect::<Result<Vec<_>, _>>()?;
            match num::apply(op, ty, &numbers).map_err(EvalError::Stopped)? {
                num::Answer::Num(Number::Int(n)) => Value::Int(n),
                num::Answer::Num(n) => Value::Num(n),
                num::Answer::Bool(b) => Value::Bool(b),
                num::Answer::Text(s) => Value::Str(s.into()),
            }
        }
        Native::Array | Native::MArray | Native::Ref | Native::FfiArg | Native::FfiAnswer | Native::EnvVar | Native::ProcessOutput | Native::Task | Native::Channel | Native::TVar | Native::Compact | Native::Thunk => {
            Value::Erased
        }
        // threads, channels and transactions are Glade's and Silo's alone
        Native::ThreadSpawn
        | Native::ThreadAwait
        | Native::ThreadYield
        | Native::ThreadCancel
        | Native::ThreadCancelled
        | Native::ThreadDefer
        | Native::ThreadTake
        | Native::ThreadFail
        | Native::ChannelNew
        | Native::ChannelSend
        | Native::ChannelReceive
        | Native::StmNew
        | Native::StmNewNow
        | Native::StmRead
        | Native::StmWrite
        | Native::StmBegin
        | Native::StmCommit
        | Native::StmWait
        | Native::StmNest
        | Native::StmMerge
        | Native::StmRollback => return Err(EvalError::Stopped("threads run only on Glade and Silo".into())),
        // (an argument for C is its parts; no call of C is made here, so
        // nothing ever answers one)
        Native::FfiArgOf => Value::Array(args.to_vec()),
        Native::FfiAnswerInt | Native::FfiAnswerFloat | Native::FfiAnswerText => {
            return Err(EvalError::Stopped("the reference interpreter calls no C".into()))
        }
        // (a variable for a program run is its name and value, and what one
        // answered its status, output and errors, as the world gives them)
        Native::EnvVarOf => Value::Array(args.to_vec()),
        Native::ProcessStatus | Native::ProcessStdout | Native::ProcessStderr => {
            let at = match n {
                Native::ProcessStatus => 0,
                Native::ProcessStdout => 1,
                _ => 2,
            };
            match &*args[0] {
                Value::Array(parts) if parts.len() == 3 => parts[at].as_ref().clone(),
                _ => return stuck("a program's output is given something that is not one"),
            }
        }
        // (nothing is copied: the value is checked, and the region counts
        // what Glade's would hold)
        Native::CompactMake => {
            let region = Rc::new(std::cell::RefCell::new(Region::default()));
            compact_into(&region, &args[0])?;
            Value::Compact(args[0].clone(), region)
        }
        Native::CompactGet => match &*args[0] {
            Value::Compact(inner, _) => inner.as_ref().clone(),
            _ => return stuck("getCompact is given something that is not a compact"),
        },
        Native::CompactAdd => match &*args[0] {
            Value::Compact(_, region) => {
                compact_into(region, &args[1])?;
                Value::Compact(args[1].clone(), region.clone())
            }
            _ => return stuck("compactAdd is given something that is not a compact"),
        },
        Native::CompactSize => match &*args[0] {
            Value::Compact(_, region) => Value::Int((region.borrow().slots * SLOT_BYTES) as i64),
            _ => return stuck("compactSize is given something that is not a compact"),
        },
        Native::ThunkDelay => Value::Thunk(Rc::new(std::cell::RefCell::new(Thunk::Put(args[0].clone())))),
        Native::ThunkFix => Value::Thunk(Rc::new(std::cell::RefCell::new(Thunk::Tied(args[0].clone())))),
        Native::ThunkForce => unreachable!("forced in `apply`, which can run its function"),
        Native::NewRef => Value::Ref(Rc::new(std::cell::RefCell::new(args[0].clone()))),
        Native::GetRef => match &*args[0] {
            Value::Ref(cell) => cell.borrow().as_ref().clone(),
            _ => return stuck("Ref.get is given something that is not a cell"),
        },
        Native::SetRef => match &*args[0] {
            Value::Ref(cell) => {
                *cell.borrow_mut() = args[1].clone();
                Value::Unit
            }
            _ => return stuck("Ref.set is given something that is not a cell"),
        },
        Native::ArrayLen => Value::Int(array(&args[0])?.len() as i64),
        Native::ArrayAt => {
            let items = array(&args[0])?;
            items[at(&items, int(&args[1])?)?].as_ref().clone()
        }
        Native::ArrayGetOr => {
            let items = array(&args[1])?;
            match at(&items, int(&args[2])?) {
                Ok(i) => items[i].as_ref().clone(),
                Err(_) => args[0].as_ref().clone(),
            }
        }
        Native::ArraySet | Native::MArraySet => {
            let mut items = array(&args[0])?;
            let i = at(&items, int(&args[1])?)?;
            items[i] = args[2].clone();
            Value::Array(items)
        }
        Native::ArrayPush => {
            let mut items = array(&args[0])?;
            items.push(args[1].clone());
            Value::Array(items)
        }
        Native::ArrayPop => {
            let mut items = array(&args[0])?;
            if items.pop().is_none() {
                return Err(EvalError::Stopped("popping an empty array".into()));
            }
            Value::Array(items)
        }
        Native::ArraySlice => {
            let items = array(&args[0])?;
            let len = items.len() as i64;
            let from = int(&args[1])?.clamp(0, len) as usize;
            let to = (int(&args[2])?.clamp(0, len) as usize).max(from);
            Value::Array(items[from..to].to_vec())
        }
        Native::ArrayConcat => {
            let mut items = array(&args[0])?;
            items.extend(array(&args[1])?);
            Value::Array(items)
        }
        Native::ArrayFromList => {
            let mut items = Vec::new();
            let mut list = args[0].clone();
            loop {
                let next = match &*list {
                    Value::Con { tag: 0, .. } => break,
                    Value::Con { tag: 1, fields, .. } if fields.len() == 2 => {
                        items.push(fields[0].clone());
                        fields[1].clone()
                    }
                    _ => return stuck("arrayFromList is given something that is not a list"),
                };
                list = next;
            }
            Value::Array(items)
        }
        Native::ArrayToList => array(&args[0])?.into_iter().rev().fold(
            Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: true },
            |tail, head| Value::Con { name: "::".into(), tag: 1, fields: vec![head, Rc::new(tail)], nat: false, list: true },
        ),
        // as many as asked for, if there is room for them: a count no
        // memory holds stops the program, as an error of its own, rather
        // than the interpreter
        Native::MArrayNew => {
            let count = int(&args[0])?.max(0);
            let mut items = Vec::new();
            if usize::try_from(count).map_or(true, |n| items.try_reserve_exact(n).is_err()) {
                return Err(EvalError::Stopped(format!("marrayNew: no room for {count} elements")));
            }
            items.resize(count as usize, args[1].clone());
            Value::Array(items)
        }
        Native::MArrayLen => pair(Rc::new(Value::Int(array(&args[0])?.len() as i64)), args[0].clone()),
        Native::MArrayGet => {
            let items = array(&args[0])?;
            pair(items[at(&items, int(&args[1])?)?].clone(), args[0].clone())
        }
        Native::MArrayGetOr => {
            let items = array(&args[1])?;
            match at(&items, int(&args[2])?) {
                Ok(i) => pair(items[i].clone(), args[1].clone()),
                Err(_) => pair(args[0].clone(), args[1].clone()),
            }
        }
        Native::MArrayFreeze | Native::MArrayThaw => args[0].as_ref().clone(),
        Native::StringByteLength => Value::Int(text(&args[0])?.len() as i64),
        Native::StringByteAt => {
            let (s, i) = (text(&args[0])?, int(&args[1])?);
            Value::Int(strings::byte_at(&s, i).ok_or_else(|| {
                EvalError::Stopped(format!("index {i} is out of bounds for a string of {} bytes", s.len()))
            })?)
        }
        Native::StringSlice => Value::Str(strings::slice(&text(&args[0])?, int(&args[1])?, int(&args[2])?).into()),
        Native::StringCompare => Value::Int(strings::compare(&text(&args[0])?, &text(&args[1])?)),
        Native::StringIndexOf => Value::Int(strings::index_of(&text(&args[0])?, &text(&args[1])?, int(&args[2])?)),
        Native::StringToChars => Value::Array(text(&args[0])?.chars().map(|c| Rc::new(Value::Char(c))).collect()),
        Native::CharsToString => {
            let chars = array(&args[0])?
                .iter()
                .map(|v| match **v {
                    Value::Char(c) => Ok(c),
                    _ => stuck("charsToString is given something that is not a character"),
                })
                .collect::<Result<String, _>>()?;
            Value::Str(chars.into())
        }
        Native::CharCode => match *args[0] {
            Value::Char(c) => Value::Int(i64::from(u32::from(c))),
            _ => return stuck("charCode is given something that is not a character"),
        },
        Native::CharFromCode => {
            let code = int(&args[0])?;
            Value::Char(
                strings::from_code(code)
                    .ok_or_else(|| EvalError::Stopped(format!("{code} is not a Unicode scalar value")))?,
            )
        }
        Native::StringHash => Value::Int(idyllic_builtins::hash::string(&text(&args[0])?)),
        Native::CharHash => match *args[0] {
            Value::Char(c) => Value::Int(idyllic_builtins::hash::char(c)),
            _ => return stuck("charHash is given something that is not a character"),
        },
        Native::BoolHash => match *args[0] {
            Value::Bool(b) => Value::Int(idyllic_builtins::hash::bool(b)),
            _ => return stuck("boolHash is given something that is not a truth value"),
        },
        Native::StringToBytes => Value::Array(text(&args[0])?.bytes().map(byte).collect()),
        Native::BytesToString => Value::Str(String::from_utf8_lossy(&bytes(&args[0])?).into()),
        Native::BytesToHex => Value::Str(strings::to_hex(&bytes(&args[0])?).into()),
        Native::BytesFromHex => match strings::from_hex(&text(&args[0])?) {
            Some(bs) => Value::Con {
                name: "Just".into(),
                tag: 1,
                fields: vec![Rc::new(Value::Array(bs.into_iter().map(byte).collect()))],
                nat: false,
                list: false,
            },
            None => Value::Con { name: "Nothing".into(), tag: 0, fields: Vec::new(), nat: false, list: false },
        },
    })
}

/// What is under a lambda, looking through the note on it.
fn under_lambda(c: &Rc<Core>) -> Result<Rc<Core>, EvalError> {
    match &**c {
        Core::Lam(_, body) => Ok(body.clone()),
        Core::Runtime(_, inner) => under_lambda(inner),
        _ => stuck("a handler clause that is not a function"),
    }
}

// ---------------------------------------------------------------------------
// Showing the answer
// ---------------------------------------------------------------------------

/// A value as the REPL shows it, if it is plain data: a function or a type
/// has nothing worth showing, and neither has anything that contains one.
pub fn show(v: &Value) -> Option<String> {
    // a field that is itself an application is parenthesised, but for a
    // tuple or a list: `Just (Ok 1)`, `Just #["a"]`
    let atom = |v: &Value| {
        let applied = matches!(v, Value::Con { name, fields, nat: false, list: false, .. } if !fields.is_empty() && &**name != "Pair");
        show(v).map(|s| if applied { format!("({s})") } else { s })
    };
    match v {
        Value::Int(n) => Some(n.to_string()),
        Value::Num(n) => Some(n.to_string()),
        Value::Str(s) => Some(format!("{:?}", &**s)),
        Value::Char(c) => Some(idyllic_ast::show_char(*c)),
        Value::Bool(true) => Some("True".into()),
        Value::Bool(false) => Some("False".into()),
        Value::Unit => Some("()".into()),
        Value::Box(inner) => Some(format!("[{}]", show(inner)?)),
        // a natural number, `55`: its successors counted along it, so that
        // a large one needs no deeper a stack than a small one
        Value::Con { nat: true, .. } => {
            let mut count: u64 = 0;
            let mut at = v;
            while let Value::Con { nat: true, fields, .. } = at {
                let [pred] = fields.as_slice() else { break };
                count += 1;
                at = pred;
            }
            Some(count.to_string())
        }
        // a pair is a tuple, `(1, True)`, and one nested to the right a
        // longer one, `(1, 2, 3)`
        Value::Con { name, fields, .. } if &**name == "Pair" && fields.len() == 2 => {
            let mut items = vec![show(&fields[0])?];
            let mut rest = fields[1].clone();
            loop {
                let next = match &*rest {
                    Value::Con { name, fields, .. } if &**name == "Pair" && fields.len() == 2 => {
                        items.push(show(&fields[0])?);
                        fields[1].clone()
                    }
                    _ => break,
                };
                rest = next;
            }
            items.push(show(&rest)?);
            Some(format!("({})", items.join(", ")))
        }
        // a list as its literal is written, `#[1, 2]`, as a value of a type
        // of lists (`CtorInfo::list`) and not of another with a `Nil`, as a
        // `Vec`; along the list rather than down it, so that a long one
        // needs no deeper a stack than a short one
        Value::Con { list: true, .. } => {
            let mut items = Vec::new();
            let mut at = v;
            while let Value::Con { fields, list: true, .. } = at {
                match fields.as_slice() {
                    [head, rest] => {
                        items.push(show(head)?);
                        at = rest;
                    }
                    [] => return Some(format!("#[{}]", items.join(", "))),
                    _ => break,
                }
            }
            // (a list ended by something else has no type, and nothing to show)
            None
        }
        Value::Con { name, fields, .. } => {
            let mut out = name.to_string();
            for f in fields {
                out.push(' ');
                // (what is not there at run time, as a pattern leaves it
                // out: a field at grade `0`, or a type)
                match &**f {
                    Value::Erased => out.push('_'),
                    f => out.push_str(&atom(f)?),
                }
            }
            Some(out)
        }
        // `#[1; 2]`, as one is written
        Value::Array(items) => {
            let items = items.iter().map(|x| show(x)).collect::<Option<Vec<String>>>()?;
            Some(match items.as_slice() {
                [] => "#[;]".into(),
                [one] => format!("#[{one};]"),
                _ => format!("#[{}]", items.join("; ")),
            })
        }
        Value::Closure { .. }
        | Value::Object { .. }
        | Value::Dtor { .. }
        | Value::Prim { .. }
        | Value::Ctor { .. }
        | Value::Op { .. }
        | Value::Native { .. }
        | Value::Resumption(_)
        | Value::Ref(_)
        | Value::Thunk(_)
        // (as a cell is not, a compact is not shown: what it holds is)
        | Value::Compact(..)
        | Value::Erased => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A natural number is shown as the number it counts, however large,
    /// and needs no parentheses as a field; a constructor of another type
    /// named alike is shown as it is.
    #[test]
    fn a_natural_number_is_shown_as_a_number() {
        let nat = |n: usize| {
            let mut v = Rc::new(Value::Con { name: "Z".into(), tag: 0, fields: Vec::new(), nat: true, list: false });
            for _ in 0..n {
                v = Rc::new(Value::Con { name: "S".into(), tag: 1, fields: vec![v], nat: true, list: false });
            }
            v
        };
        assert_eq!(show(&nat(0)).as_deref(), Some("0"));
        assert_eq!(show(&nat(55)).as_deref(), Some("55"));
        assert_eq!(show(&nat(1_000_000)).as_deref(), Some("1000000"));
        let just = Value::Con { name: "Just".into(), tag: 1, fields: vec![nat(3)], nat: false, list: false };
        assert_eq!(show(&just).as_deref(), Some("Just 3"));
        let zero = Rc::new(Value::Con { name: "Z".into(), tag: 0, fields: Vec::new(), nat: false, list: false });
        let other = Value::Con { name: "S".into(), tag: 1, fields: vec![zero], nat: false, list: false };
        assert_eq!(show(&other).as_deref(), Some("S Z"));
    }

    /// A value as deep as a long list, and an environment as long, are
    /// dropped without recursing (the derived drop would overflow).
    #[test]
    fn deep_values_and_environments_drop_without_recursing() {
        let mut list = Rc::new(Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: true });
        let mut env = Env::default();
        for n in 0..1_000_000 {
            let head = Rc::new(Value::Int(n));
            list = Rc::new(Value::Con { name: "::".into(), tag: 1, fields: vec![head, list], nat: false, list: true });
            env = env.push(Rc::new(Value::Box(Rc::new(Value::Unit))));
        }
        let closure = Value::Closure { env, body: Rc::new(Core::Type(0)) };
        drop(list);
        drop(closure);
    }

    /// A value is where its de Bruijn index says, and the environment a
    /// definition was made in is the one it was, however many values were
    /// put in since.
    #[test]
    fn an_environment_is_a_list_of_its_values() {
        let int = |v: Option<Rc<Value>>| match v.as_deref() {
            Some(Value::Int(n)) => Some(*n),
            None => None,
            other => panic!("{other:?}"),
        };
        let mut env = Env::default();
        assert_eq!(int(env.get(0)), None);
        for n in 0..300 {
            env = env.push(Rc::new(Value::Int(n)));
            assert_eq!(env.len() as i64, n + 1);
            for i in 0..=n + 1 {
                assert_eq!(int(env.get(i as usize)), (i <= n).then_some(n - i), "index {i} of {}", n + 1);
                let outer = env.at_level(i as usize).expect("it was that long");
                assert_eq!((outer.len() as i64, int(outer.get(0))), (i, (i > 0).then_some(i - 1)));
            }
            assert!(env.at_level(n as usize + 2).is_none());
        }
        // (two that part after a while share what came before)
        let (a, b) = (env.push(Rc::new(Value::Int(-1))), env.push(Rc::new(Value::Int(-2))));
        drop(env);
        assert_eq!((int(a.get(0)), int(b.get(0)), int(a.get(300)), int(b.get(1))), (Some(-1), Some(-2), Some(0), Some(299)));
    }

    /// And it is found in a few moves, however far out it is.
    #[test]
    fn a_value_far_out_in_an_environment_is_found_in_a_few_moves() {
        let env = (0..1_000_000).fold(Env::default(), |env: Env, n| env.push(Rc::new(Value::Int(n))));
        for len in [0, 1, 2, 1_000, 65_535, 65_536, 500_000, 999_998] {
            let (mut at, mut moves) = (&env, 0);
            while at.len() > len {
                at = if at.jump().len() >= len { at.jump() } else { &at.0.as_ref().unwrap().next };
                moves += 1;
            }
            assert_eq!(at.len(), len);
            assert!(moves <= 60, "{moves} moves to {len}");
        }
    }

    /// A long list is shown on a small stack, as a short one is: along the
    /// list, not down it.
    #[test]
    fn a_long_list_is_shown_without_recursing() {
        // (made on the small stack too: a value is no thread's to send)
        let shown = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(|| {
                let mut list = Rc::new(Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: true });
                for n in (0..1_000_000).rev() {
                    let head = Rc::new(Value::Int(n));
                    list = Rc::new(Value::Con { name: "::".into(), tag: 1, fields: vec![head, list], nat: false, list: true });
                }
                show(&list)
            })
            .unwrap()
            .join()
            .unwrap()
            .unwrap();
        assert!(shown.starts_with("#[0, 1, 2, "), "{}", &shown[..20]);
        assert!(shown.ends_with(", 999999]"));
        let nested = list(vec![list(vec![Rc::new(Value::Int(1))])]);
        assert_eq!(show(&nested).as_deref(), Some("#[#[1]]"));
    }

    /// A list made of `items`, as Std's `List` makes it.
    fn list(items: Vec<Rc<Value>>) -> Rc<Value> {
        items.into_iter().rev().fold(Rc::new(Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: true }), |rest, x| {
            Rc::new(Value::Con { name: "::".into(), tag: 1, fields: vec![x, rest], nat: false, list: true })
        })
    }

    /// A list is shown as its literal is written, `#[1, 2]`, `#[]`, never
    /// `1 :: 2 :: Nil`; and as a field it needs no parentheses.
    #[test]
    fn a_list_is_shown_as_its_literal() {
        let int = |n: i64| Rc::new(Value::Int(n));
        assert_eq!(show(&list(Vec::new())).as_deref(), Some("#[]"));
        assert_eq!(show(&list(vec![int(1), int(2)])).as_deref(), Some("#[1, 2]"));
        let just = |v: Rc<Value>| Value::Con { name: "Just".into(), tag: 1, fields: vec![v], nat: false, list: false };
        assert_eq!(show(&just(list(vec![int(1)]))).as_deref(), Some("Just #[1]"));
        assert_eq!(show(&just(list(Vec::new()))).as_deref(), Some("Just #[]"));
        // (but an application in it is)
        assert_eq!(show(&list(vec![Rc::new(just(int(1)))])).as_deref(), Some("#[Just 1]"));
    }

    /// Another type's `Nil` and `::` are no list's: a `Vec`'s `Nil` is shown
    /// as the constructor it is.
    #[test]
    fn another_types_nil_is_shown_as_a_constructor() {
        let nil = Rc::new(Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: false });
        assert_eq!(show(&nil).as_deref(), Some("Nil"));
        let cons = Value::Con { name: "Cons".into(), tag: 1, fields: vec![Rc::new(Value::Int(1)), nil], nat: false, list: false };
        assert_eq!(show(&cons).as_deref(), Some("Cons 1 Nil"));
    }

    /// An answer whose type has a `Debug` instance is the text that wrote,
    /// as it is and unquoted (`TypeCheckResult::answer_debug`); one of a
    /// type with none is shown by its constructors.
    #[test]
    fn an_answer_written_by_its_debug_is_given_as_it_is() {
        let answer = |src: &str| {
            let out = idyllic::pipeline::compile(src, &idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false });
            let checked = out.checked.as_ref().expect("checked");
            let mut world = World::captured();
            let outcome = evaluate_in(checked, 100_000_000, &mut world).expect("an expression").expect("it runs");
            (checked.answer_debug, outcome.answer)
        };
        assert_eq!(answer("@derive(Debug)\nrecord P = { x : Int, y : Int }\n\nP { x = 1, y = 2 }\n"), (true, Some("P { x = 1, y = 2 }".into())));
        assert_eq!(answer("\"a\\nb\"\n"), (false, Some("\"a\\nb\"".into())));
        assert_eq!(answer("Just #[\"x\"]\n"), (true, Some("Just #[\"x\"]".into())));
        assert_eq!(answer("data Bag = Bag (List Int)\n\nBag #[1]\n"), (false, Some("Bag #[1]".into())));
    }

    /// An array too large for any memory stops the program; it does not
    /// bring the interpreter down.
    #[test]
    fn an_array_no_memory_holds_stops_the_program() {
        for count in [i64::MAX, 1 << 62, 1 << 50] {
            match native(Native::MArrayNew, &[Rc::new(Value::Int(count)), Rc::new(Value::Int(0))]) {
                Err(EvalError::Stopped(why)) => assert!(why.contains("no room"), "{why}"),
                other => panic!("marrayNew {count}: {:?}", other.map(|v| show(&v))),
            }
        }
        match native(Native::MArrayNew, &[Rc::new(Value::Int(3)), Rc::new(Value::Int(7))]) {
            Ok(v) => assert_eq!(show(&v).as_deref(), Some("#[7; 7; 7]")),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn a_shared_tail_survives_its_first_owner() {
        let tail = Rc::new(Value::Con { name: "Nil".into(), tag: 0, fields: Vec::new(), nat: false, list: true });
        let one = Rc::new(Value::Int(1));
        let list = Value::Con { name: "::".into(), tag: 1, fields: vec![one, tail.clone()], nat: false, list: true };
        drop(list);
        assert_eq!(show(&tail).as_deref(), Some("#[]"));
    }
}

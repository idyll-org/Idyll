//! How much the checker works out.
//!
//! A type may mention any term, so checking a program runs some of it, and
//! what it runs may take longer than anyone has (`fib 90`, called twice at
//! each step) though it ends. So each declaration, a top-level group of
//! definitions, a data type, an effect, a native or the program's
//! expression, may take so many steps ([`STEPS`]) and so much stack
//! ([`STACK`]), and one that takes more is an error that names it
//! ([`TypeErrorKind::TooMuchWork`](super::TypeErrorKind)).
//!
//! A step is a term evaluated, a value's head unfolded, a value read back or
//! renamed, or two compared: whatever a term can make more of than it has
//! parts. Finding what a metavariable is solved with is none. Once they are
//! spent, each of those gives an error value at once, which everything takes,
//! so that whatever asked for it soon ends; and what is then said to be wrong
//! is not, as it is said of those ([`Checker::finish_work`]).
//!
//! What a program is lowered from was checked within its steps, and the
//! [`Typer`](super::typer::Typer) is stopped by nothing: a representation
//! read off an error value would be a wrong one.

use super::{Checker, TypeErrorKind};
use idyllic_ast::Lit;
use idyllic_hir::NodeId;
use std::cell::{Cell, RefCell};

/// How many steps a declaration may take: eighteen times what the largest in
/// Std, the examples, the benchmarks and the published packages does
/// (1,611,345, Lingua's `jsonDatum`), nine times the largest in
/// `IdyllBoot/` (3,110,096, `checkType`), and some five seconds and a gigabyte
/// and a half of memory.
pub const STEPS: u64 = 30_000_000;

/// How much stack, in bytes, checking may take: what the commands run on
/// (`STACK` in `idyllic`'s and the driver's `main.rs`, 256 MiB) but for some
/// to spare. Those declarations take 4 MiB at most, but a program nested as
/// deep as one may be (`idyllic_parser::depth::LIMIT`) takes most of it.
const STACK: usize = 240 << 20;

/// How long a string, in bytes, appending two makes one: a string appended
/// to itself forty times is 2^41 bytes long.
pub(super) const STRING: usize = 1 << 20;

thread_local!(static MOST: Cell<u64> = const { Cell::new(STEPS) });

/// `go`, with `steps` for each declaration it checks on this thread in place
/// of [`STEPS`]: for a test that spends them all, and would otherwise take
/// as long as that does each time.
pub fn given<T>(steps: u64, go: impl FnOnce() -> T) -> T {
    let most = MOST.replace(steps);
    let out = go();
    MOST.set(most);
    out
}

/// No limit.
const ANY: u64 = u64::MAX;

/// What the declaration being checked has taken: one for a checker and
/// every copy of it, as what a copy tries and takes back was work too.
#[derive(Debug)]
pub(super) struct Work {
    steps: Cell<u64>,
    /// how many it may take: [`ANY`], where nothing stops it
    most: Cell<u64>,
    /// where the stack was when checking began
    stack: Cell<usize>,
    /// how many errors there were when it was spent, if it has been
    errors: Cell<Option<usize>>,
    /// whether a declaration has been refused
    refused: Cell<bool>,
    /// what is being checked: where, and what it is called
    on: RefCell<Option<(NodeId, String)>>,
}

/// Where the stack is.
#[inline(never)]
fn stack() -> usize {
    let here = 0u8;
    std::hint::black_box(&here) as *const u8 as usize
}

impl Default for Work {
    fn default() -> Work {
        Work { steps: Cell::new(0), most: Cell::new(ANY), stack: Cell::new(0), errors: Cell::new(None), refused: Cell::new(false), on: RefCell::new(None) }
    }
}

impl Work {
    /// Count from here on.
    pub(super) fn begin(&self) {
        self.steps.set(0);
        self.most.set(MOST.get());
        self.stack.set(stack());
    }

    /// Count no more.
    pub(super) fn stop(&self) {
        self.most.set(ANY);
        self.steps.set(0);
    }

    fn spent(&self) -> bool {
        self.steps.get() > self.most.get()
    }

    /// One more step, or `n`, and whether it may be taken.
    #[inline]
    fn step(&self, n: u64) -> bool {
        let steps = self.steps.get() + n;
        self.steps.set(steps);
        if steps & 63 < n {
            self.look();
        }
        !self.spent()
    }

    /// Each time a few have been taken: too much stack is too many of them.
    #[cold]
    fn look(&self) {
        if self.most.get() != ANY && self.stack.get().abs_diff(stack()) > STACK {
            self.steps.set(self.steps.get().max(self.most.get() + 1));
        }
    }
}

impl Checker {
    /// One more step of work, and whether it may be taken: once it may not,
    /// whatever asked makes do with an error value.
    #[inline]
    pub(super) fn step(&self) -> bool {
        self.work.step(1)
    }

    /// As many steps as `n` of something take.
    pub(super) fn steps(&self, n: u128) -> bool {
        self.work.step(n.min(u128::from(STEPS) + 1) as u64)
    }

    /// As many steps as a string of `len` bytes is worth, which copying it
    /// takes the memory of: [`STRING`]'s at most, as one that is longer is
    /// written so (`includeStr` of a big file), and is no more work than it
    /// is long.
    pub(super) fn steps_for(&self, len: usize) -> bool {
        self.steps(1 + len.min(STRING) as u128 / 32)
    }

    /// The steps copying a literal takes: none for a number.
    pub(super) fn steps_for_lit(&self, lit: &Lit) -> bool {
        match lit {
            Lit::Str(s) if s.len() >= 32 => self.steps_for(s.len()),
            _ => true,
        }
    }

    /// Whether what is being checked has taken all its steps, so that what
    /// it is given is not what anything is, and not to be kept past it.
    pub(super) fn spent(&self) -> bool {
        self.work.spent()
    }

    /// An error is about to be reported: once the work is spent, it is not
    /// one (see [`Checker::finish_work`]).
    pub(super) fn note_error(&self) {
        if self.work.spent() {
            let n = self.errors.len();
            self.work.errors.set(Some(self.work.errors.get().map_or(n, |m| m.min(n))));
        }
    }

    /// What was being checked is done, and `what`, at `node`, is next, with
    /// steps of its own.
    pub(super) fn work_on(&mut self, node: NodeId, what: impl Into<String>) {
        self.finish_work();
        *self.work.on.borrow_mut() = Some((node, what.into()));
    }

    /// Say so if what was being checked took too many steps, in place of
    /// whatever was said after them, and begin counting again. Whether it
    /// did.
    pub(super) fn finish_work(&mut self) -> bool {
        let spent = self.work.spent();
        if spent {
            self.errors.truncate(self.work.errors.get().unwrap_or(usize::MAX));
        }
        self.forget_work();
        let on = self.work.on.borrow_mut().take();
        // (nothing in particular, once something has been refused, is what
        // comes of that)
        if spent && (on.is_some() || !self.work.refused.get()) {
            let (node, what) = on.unwrap_or_else(|| (NodeId(0), "this package".into()));
            self.work.refused.set(true);
            // (an instance's signature is checked twice, and said once)
            if !self.errors.iter().any(|e| e.node == node && matches!(e.kind, TypeErrorKind::TooMuchWork(_))) {
                self.error(node, TypeErrorKind::TooMuchWork(what));
            }
        }
        spent
    }

    /// Begin counting again, saying nothing: after what is only tried.
    /// Whether it took too many steps.
    pub(super) fn forget_work(&self) -> bool {
        let spent = self.work.spent();
        self.work.steps.set(0);
        self.work.errors.set(None);
        spent
    }

    /// Every declaration has been checked, and `what`, at `node`, is now
    /// looked at again, or what was found of it: with steps of its own, if
    /// everything has kept to its own so far. What has not is an error
    /// already, or is when this is over ([`Checker::finish_work`]), and is
    /// not to take as long again each time it is looked at.
    pub(super) fn work_on_again(&self, node: NodeId, what: &str) {
        if !self.work.refused.get() && !self.work.spent() {
            self.forget_work();
            *self.work.on.borrow_mut() = Some((node, what.to_string()));
        }
    }
}

/// How an error calls a definition: an instance with no name is this one.
pub(super) fn called(name: &str) -> &str {
    if name.starts_with("#instance") { "this instance" } else { name }
}

//! SMT-LIB 2, as much of it as the verification conditions need: terms of
//! the theories of fixed-width bit vectors (`QF_BV`) and of linear integer
//! arithmetic (`QF_LIA`), with the Boolean connectives; declarations,
//! assertions, `check-sat` and `get-model`; and the values a model gives
//! back.
//!
//! Terms are typed: each has a [`Sort`], which [`Term::sort`] works out and
//! refuses where an operation is given the wrong sorts, as the solver would.
//! [`Script::check`] holds a whole script to that before it is written out.

use std::collections::HashMap;
use std::fmt::{self, Write as _};

/// What a term is: a Boolean, an integer, or a bit vector of a width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    Bool,
    Int,
    BitVec(u32),
}

impl fmt::Display for Sort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Sort::Bool => f.write_str("Bool"),
            Sort::Int => f.write_str("Int"),
            Sort::BitVec(w) => write!(f, "(_ BitVec {w})"),
        }
    }
}

/// An operation on two bit vectors of one width, giving one of that width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BvOp {
    Add,
    Sub,
    Mul,
    /// unsigned division and remainder; by zero, SMT-LIB's total versions
    /// (all ones, and the dividend)
    Udiv,
    Urem,
    /// signed, truncating
    Sdiv,
    Srem,
    And,
    Or,
    Xor,
    Shl,
    Lshr,
    Ashr,
}

impl BvOp {
    fn name(self) -> &'static str {
        match self {
            BvOp::Add => "bvadd",
            BvOp::Sub => "bvsub",
            BvOp::Mul => "bvmul",
            BvOp::Udiv => "bvudiv",
            BvOp::Urem => "bvurem",
            BvOp::Sdiv => "bvsdiv",
            BvOp::Srem => "bvsrem",
            BvOp::And => "bvand",
            BvOp::Or => "bvor",
            BvOp::Xor => "bvxor",
            BvOp::Shl => "bvshl",
            BvOp::Lshr => "bvlshr",
            BvOp::Ashr => "bvashr",
        }
    }
}

/// A comparison of two bit vectors of one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BvCmp {
    Ult,
    Ule,
    Slt,
    Sle,
}

impl BvCmp {
    fn name(self) -> &'static str {
        match self {
            BvCmp::Ult => "bvult",
            BvCmp::Ule => "bvule",
            BvCmp::Slt => "bvslt",
            BvCmp::Sle => "bvsle",
        }
    }
}

/// An operation of linear integer arithmetic: `*` only where one side is a
/// constant, which [`Term::sort`] checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntOp {
    Add,
    Sub,
    Mul,
}

/// A comparison of two integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntCmp {
    Lt,
    Le,
}

/// A term.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Term {
    True,
    False,
    Int(i128),
    /// a bit vector's bits, of this width (at most 128)
    Bv { width: u32, bits: u128 },
    /// a constant declared by [`Command::Declare`]
    Const(String, Sort),
    Not(Box<Term>),
    And(Vec<Term>),
    Or(Vec<Term>),
    Implies(Box<Term>, Box<Term>),
    Eq(Box<Term>, Box<Term>),
    Ite(Box<Term>, Box<Term>, Box<Term>),
    BvBin(BvOp, Box<Term>, Box<Term>),
    BvNot(Box<Term>),
    BvNeg(Box<Term>),
    BvCmp(BvCmp, Box<Term>, Box<Term>),
    /// bits `hi` down to `lo`
    Extract { hi: u32, lo: u32, of: Box<Term> },
    ZeroExtend(u32, Box<Term>),
    SignExtend(u32, Box<Term>),
    IntBin(IntOp, Box<Term>, Box<Term>),
    IntNeg(Box<Term>),
    IntCmp(IntCmp, Box<Term>, Box<Term>),
}

fn b(t: Term) -> Box<Term> {
    Box::new(t)
}

/// Building terms, as they read.
impl Term {
    pub fn bool(v: bool) -> Term {
        if v {
            Term::True
        } else {
            Term::False
        }
    }

    /// `bits` of width `width`, the bits above it dropped.
    pub fn bv(width: u32, bits: u128) -> Term {
        Term::Bv { width, bits: bits & mask(width) }
    }

    pub fn var(name: impl Into<String>, sort: Sort) -> Term {
        Term::Const(name.into(), sort)
    }

    pub fn not(a: Term) -> Term {
        match a {
            Term::True => Term::False,
            Term::False => Term::True,
            Term::Not(inner) => *inner,
            a => Term::Not(b(a)),
        }
    }

    /// `a` and `b` and ..: `true` for none.
    pub fn and(ts: Vec<Term>) -> Term {
        let ts: Vec<Term> = ts.into_iter().filter(|t| *t != Term::True).collect();
        if ts.contains(&Term::False) {
            return Term::False;
        }
        match ts.len() {
            0 => Term::True,
            1 => ts.into_iter().next().expect("one"),
            _ => Term::And(ts),
        }
    }

    pub fn or(ts: Vec<Term>) -> Term {
        let ts: Vec<Term> = ts.into_iter().filter(|t| *t != Term::False).collect();
        if ts.contains(&Term::True) {
            return Term::True;
        }
        match ts.len() {
            0 => Term::False,
            1 => ts.into_iter().next().expect("one"),
            _ => Term::Or(ts),
        }
    }

    pub fn implies(a: Term, c: Term) -> Term {
        Term::Implies(b(a), b(c))
    }

    pub fn eq(x: Term, y: Term) -> Term {
        Term::Eq(b(x), b(y))
    }

    pub fn ite(c: Term, t: Term, e: Term) -> Term {
        Term::Ite(b(c), b(t), b(e))
    }

    pub fn bv_bin(op: BvOp, x: Term, y: Term) -> Term {
        Term::BvBin(op, b(x), b(y))
    }

    pub fn bv_cmp(op: BvCmp, x: Term, y: Term) -> Term {
        Term::BvCmp(op, b(x), b(y))
    }

    pub fn extract(hi: u32, lo: u32, of: Term) -> Term {
        Term::Extract { hi, lo, of: b(of) }
    }

    pub fn zext(by: u32, of: Term) -> Term {
        if by == 0 {
            of
        } else {
            Term::ZeroExtend(by, b(of))
        }
    }

    pub fn sext(by: u32, of: Term) -> Term {
        if by == 0 {
            of
        } else {
            Term::SignExtend(by, b(of))
        }
    }

    pub fn int_bin(op: IntOp, x: Term, y: Term) -> Term {
        Term::IntBin(op, b(x), b(y))
    }

    pub fn int_cmp(op: IntCmp, x: Term, y: Term) -> Term {
        Term::IntCmp(op, b(x), b(y))
    }
}

/// The low `width` bits.
pub fn mask(width: u32) -> u128 {
    if width >= 128 {
        u128::MAX
    } else {
        (1u128 << width) - 1
    }
}

impl Term {
    /// The term's sort, or why it has none: an operation given the wrong
    /// sorts.
    pub fn sort(&self) -> Result<Sort, String> {
        let same_bv = |x: &Term, y: &Term, what: &str| -> Result<u32, String> {
            match (x.sort()?, y.sort()?) {
                (Sort::BitVec(a), Sort::BitVec(c)) if a == c => Ok(a),
                (s, t) => Err(format!("{what} of a {s} and a {t}: two bit vectors of one width are wanted")),
            }
        };
        let bv = |x: &Term, what: &str| -> Result<u32, String> {
            match x.sort()? {
                Sort::BitVec(w) => Ok(w),
                s => Err(format!("{what} of a {s}: a bit vector is wanted")),
            }
        };
        let boolean = |x: &Term, what: &str| -> Result<(), String> {
            match x.sort()? {
                Sort::Bool => Ok(()),
                s => Err(format!("{what} of a {s}: a Bool is wanted")),
            }
        };
        let int = |x: &Term, what: &str| -> Result<(), String> {
            match x.sort()? {
                Sort::Int => Ok(()),
                s => Err(format!("{what} of a {s}: an Int is wanted")),
            }
        };
        Ok(match self {
            Term::True | Term::False => Sort::Bool,
            Term::Int(_) => Sort::Int,
            Term::Bv { width, bits } => {
                if *width == 0 || *width > 128 {
                    return Err(format!("a bit vector {width} bits wide"));
                }
                if bits & !mask(*width) != 0 {
                    return Err(format!("the bits {bits:#x}, wider than {width}"));
                }
                Sort::BitVec(*width)
            }
            Term::Const(_, s) => *s,
            Term::Not(a) => {
                boolean(a, "not")?;
                Sort::Bool
            }
            Term::And(ts) | Term::Or(ts) => {
                for t in ts {
                    boolean(t, "and/or")?;
                }
                Sort::Bool
            }
            Term::Implies(a, c) => {
                boolean(a, "=>")?;
                boolean(c, "=>")?;
                Sort::Bool
            }
            Term::Eq(x, y) => {
                let (s, t) = (x.sort()?, y.sort()?);
                if s != t {
                    return Err(format!("= of a {s} and a {t}"));
                }
                Sort::Bool
            }
            Term::Ite(c, t, e) => {
                boolean(c, "ite")?;
                let (s, u) = (t.sort()?, e.sort()?);
                if s != u {
                    return Err(format!("ite of a {s} and a {u}"));
                }
                s
            }
            Term::BvBin(op, x, y) => Sort::BitVec(same_bv(x, y, op.name())?),
            Term::BvNot(x) => Sort::BitVec(bv(x, "bvnot")?),
            Term::BvNeg(x) => Sort::BitVec(bv(x, "bvneg")?),
            Term::BvCmp(op, x, y) => {
                same_bv(x, y, op.name())?;
                Sort::Bool
            }
            Term::Extract { hi, lo, of } => {
                let w = bv(of, "extract")?;
                if lo > hi || *hi >= w {
                    return Err(format!("(_ extract {hi} {lo}) of a bit vector {w} wide"));
                }
                Sort::BitVec(hi - lo + 1)
            }
            Term::ZeroExtend(n, x) | Term::SignExtend(n, x) => Sort::BitVec(bv(x, "extend")? + n),
            Term::IntBin(op, x, y) => {
                int(x, "arithmetic")?;
                int(y, "arithmetic")?;
                if *op == IntOp::Mul && !matches!(**x, Term::Int(_)) && !matches!(**y, Term::Int(_)) {
                    return Err("* of two terms neither of which is a constant: not linear".into());
                }
                Sort::Int
            }
            Term::IntNeg(x) => {
                int(x, "-")?;
                Sort::Int
            }
            Term::IntCmp(_, x, y) => {
                int(x, "comparison")?;
                int(y, "comparison")?;
                Sort::Bool
            }
        })
    }

    /// The constants the term mentions, each once, in the order met.
    pub fn constants(&self, out: &mut Vec<(String, Sort)>) {
        match self {
            Term::Const(x, s) => {
                if !out.iter().any(|(y, _)| y == x) {
                    out.push((x.clone(), *s));
                }
            }
            Term::True | Term::False | Term::Int(_) | Term::Bv { .. } => {}
            Term::Not(a) | Term::BvNot(a) | Term::BvNeg(a) | Term::IntNeg(a) => a.constants(out),
            Term::Extract { of: a, .. } | Term::ZeroExtend(_, a) | Term::SignExtend(_, a) => a.constants(out),
            Term::And(ts) | Term::Or(ts) => ts.iter().for_each(|t| t.constants(out)),
            Term::Implies(x, y) | Term::Eq(x, y) | Term::BvBin(_, x, y) | Term::BvCmp(_, x, y) | Term::IntBin(_, x, y) | Term::IntCmp(_, x, y) => {
                x.constants(out);
                y.constants(out);
            }
            Term::Ite(c, t, e) => {
                c.constants(out);
                t.constants(out);
                e.constants(out);
            }
        }
    }

    /// Whether the term has a bit vector in it, or an integer.
    fn theories(&self, bv: &mut bool, int: &mut bool) {
        if let Ok(s) = self.sort() {
            match s {
                Sort::BitVec(_) => *bv = true,
                Sort::Int => *int = true,
                Sort::Bool => {}
            }
        }
        match self {
            Term::Const(..) | Term::True | Term::False | Term::Int(_) | Term::Bv { .. } => {}
            Term::Not(a) | Term::BvNot(a) | Term::BvNeg(a) | Term::IntNeg(a) => a.theories(bv, int),
            Term::Extract { of: a, .. } | Term::ZeroExtend(_, a) | Term::SignExtend(_, a) => a.theories(bv, int),
            Term::And(ts) | Term::Or(ts) => ts.iter().for_each(|t| t.theories(bv, int)),
            Term::Implies(x, y) | Term::Eq(x, y) | Term::BvBin(_, x, y) | Term::BvCmp(_, x, y) | Term::IntBin(_, x, y) | Term::IntCmp(_, x, y) => {
                x.theories(bv, int);
                y.theories(bv, int);
            }
            Term::Ite(c, t, e) => {
                c.theories(bv, int);
                t.theories(bv, int);
                e.theories(bv, int);
            }
        }
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, op: &str, ts: &[&Term]| -> fmt::Result {
            write!(f, "({op}")?;
            for t in ts {
                write!(f, " {t}")?;
            }
            f.write_str(")")
        };
        match self {
            Term::True => f.write_str("true"),
            Term::False => f.write_str("false"),
            Term::Int(n) if *n < 0 => write!(f, "(- {})", n.unsigned_abs()),
            Term::Int(n) => write!(f, "{n}"),
            Term::Bv { width, bits } if width % 4 == 0 => write!(f, "#x{bits:0w$x}", w = (*width / 4) as usize),
            Term::Bv { width, bits } => write!(f, "#b{bits:0w$b}", w = *width as usize),
            Term::Const(x, _) => f.write_str(&symbol(x)),
            Term::Not(a) => list(f, "not", &[a]),
            Term::And(ts) => list(f, "and", &ts.iter().collect::<Vec<_>>()),
            Term::Or(ts) => list(f, "or", &ts.iter().collect::<Vec<_>>()),
            Term::Implies(a, c) => list(f, "=>", &[a, c]),
            Term::Eq(x, y) => list(f, "=", &[x, y]),
            Term::Ite(c, t, e) => list(f, "ite", &[c, t, e]),
            Term::BvBin(op, x, y) => list(f, op.name(), &[x, y]),
            Term::BvNot(x) => list(f, "bvnot", &[x]),
            Term::BvNeg(x) => list(f, "bvneg", &[x]),
            Term::BvCmp(op, x, y) => list(f, op.name(), &[x, y]),
            Term::Extract { hi, lo, of } => list(f, &format!("(_ extract {hi} {lo})"), &[of]),
            Term::ZeroExtend(n, x) => list(f, &format!("(_ zero_extend {n})"), &[x]),
            Term::SignExtend(n, x) => list(f, &format!("(_ sign_extend {n})"), &[x]),
            Term::IntBin(op, x, y) => list(f, ["+", "-", "*"][*op as usize], &[x, y]),
            Term::IntNeg(x) => list(f, "-", &[x]),
            Term::IntCmp(op, x, y) => list(f, if *op == IntCmp::Lt { "<" } else { "<=" }, &[x, y]),
        }
    }
}

/// A name as an SMT-LIB symbol: as it is if it is a simple one, otherwise
/// quoted, `|..|` (which may hold anything but `|` and `\`).
pub fn symbol(x: &str) -> String {
    let simple = !x.is_empty()
        && !x.starts_with(|c: char| c.is_ascii_digit())
        && x.chars().all(|c| c.is_ascii_alphanumeric() || "~!@$%^&*_-+=<>.?/".contains(c));
    if simple {
        x.to_string()
    } else {
        format!("|{}|", x.replace(['|', '\\'], "_"))
    }
}

/// A command of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetLogic(String),
    /// `(set-option :name value)`
    SetOption(String, String),
    /// `(declare-const x s)`
    Declare(String, Sort),
    Assert(Term),
    CheckSat,
    GetModel,
    Push,
    Pop,
    Exit,
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::SetLogic(l) => write!(f, "(set-logic {l})"),
            Command::SetOption(o, v) => write!(f, "(set-option :{o} {v})"),
            Command::Declare(x, s) => write!(f, "(declare-const {} {s})", symbol(x)),
            Command::Assert(t) => write!(f, "(assert {t})"),
            Command::CheckSat => f.write_str("(check-sat)"),
            Command::GetModel => f.write_str("(get-model)"),
            Command::Push => f.write_str("(push 1)"),
            Command::Pop => f.write_str("(pop 1)"),
            Command::Exit => f.write_str("(exit)"),
        }
    }
}

/// A script: commands, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    pub commands: Vec<Command>,
}

impl Script {
    /// A script asking whether `facts` can all hold: each constant they
    /// mention declared, the logic the one they need, and a model asked
    /// for if they can.
    pub fn satisfiable(facts: &[Term]) -> Script {
        let mut consts = Vec::new();
        let (mut bv, mut int) = (false, false);
        for t in facts {
            t.constants(&mut consts);
            t.theories(&mut bv, &mut int);
        }
        let logic = match (bv, int) {
            (_, false) => "QF_BV",
            (false, true) => "QF_LIA",
            (true, true) => "ALL",
        };
        let mut commands = vec![Command::SetOption("produce-models".into(), "true".into()), Command::SetLogic(logic.into())];
        commands.extend(consts.into_iter().map(|(x, s)| Command::Declare(x, s)));
        commands.extend(facts.iter().cloned().map(Command::Assert));
        commands.extend([Command::CheckSat, Command::GetModel, Command::Exit]);
        Script { commands }
    }

    /// Whether every term is well sorted, every assertion a Bool, and every
    /// constant declared, once, at the sort it is used at.
    pub fn check(&self) -> Result<(), String> {
        let mut declared: HashMap<&str, Sort> = HashMap::new();
        for c in &self.commands {
            match c {
                Command::Declare(x, s) => {
                    if declared.insert(x, *s).is_some() {
                        return Err(format!("{x} is declared twice"));
                    }
                }
                Command::Assert(t) => {
                    if t.sort()? != Sort::Bool {
                        return Err(format!("an assertion that is no Bool: {t}"));
                    }
                    let mut consts = Vec::new();
                    t.constants(&mut consts);
                    for (x, s) in consts {
                        match declared.get(x.as_str()) {
                            None => return Err(format!("{x} is used but not declared")),
                            Some(d) if *d != s => return Err(format!("{x} is declared a {d} and used as a {s}")),
                            Some(_) => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl fmt::Display for Script {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        for c in &self.commands {
            let _ = writeln!(out, "{c}");
        }
        f.write_str(&out)
    }
}

/// A value a model gives a constant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(i128),
    Bv { width: u32, bits: u128 },
}

impl Value {
    /// A bit vector's bits read as a signed number (two's complement).
    pub fn signed(width: u32, bits: u128) -> i128 {
        if width == 0 || width >= 128 {
            return bits as i128;
        }
        if bits >> (width - 1) & 1 == 1 {
            bits as i128 - (1i128 << width)
        } else {
            bits as i128
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(v) => write!(f, "{v}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Bv { bits, .. } => write!(f, "{bits}"),
        }
    }
}

/// What a model gives each constant it names.
pub type Model = HashMap<String, Value>;

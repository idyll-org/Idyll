//! A made-up program as Idyll: only what it uses of what it declares, and a
//! type written wherever the checker could not find it. Whether what is
//! around a term says its type (`known`) decides that: `3` where an `Int8` is
//! wanted, `(3 : Int8)` where nothing says so.

use super::syntax::*;
use idyllic_builtins::Width;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

/// The indexed family every program has, an expression language, and what
/// works one out.
pub const EXPR: Id = 2;

/// `Vec`, and what a program does with one. Their names end in `§`, which
/// stands for what the program's names end in.
pub const VECTORS: &str = "\
data Nat§ = Z§ | S§ Nat§
use Nat§.*

data Vec§ : Nat§ -> Type -> Type where
  VNil§ : {a : Type} -> Vec§ Z§ a
  VCons§ : {n : Nat§} -> {a : Type} -> a -> Vec§ n a -> Vec§ (S§ n) a
use Vec§.*

vhead§ : {n : Nat§} -> {a : Type} -> Vec§ (S§ n) a -> a
vhead§ (VCons§ x _) = x

vlist§ : {n : Nat§} -> {a : Type} -> Vec§ n a -> List a
vlist§ VNil§ = Nil
vlist§ (VCons§ x xs) = x :: vlist§ xs

vmap§ : {n : Nat§} -> {a b : Type} -> (a -> b) -> Vec§ n a -> Vec§ n b
vmap§ f VNil§ = VNil§
vmap§ f (VCons§ x xs) = VCons§ (f x) (vmap§ f xs)

vzip§ : {n : Nat§} -> {a b : Type} -> Vec§ n a -> Vec§ n b -> Vec§ n (a, b)
vzip§ VNil§ VNil§ = VNil§
vzip§ (VCons§ x xs) (VCons§ y ys) = VCons§ (x, y) (vzip§ xs ys)
";

const EVAL: &str = "\
fst§ : {a b : Type} -> (a, b) -> a
fst§ (x, _) = x

ev§ : {a : Type} -> D0§ a -> a
ev§ (A0§ x) = x
ev§ (B0§ x y) = ev§ x + ev§ y
ev§ (C0§ x y) = ev§ x ++ ev§ y
ev§ (E0§ c x y) = if ev§ c then ev§ x else ev§ y
ev§ (F0§ x y) = (ev§ x, ev§ y)
ev§ (G0§ p) = fst§ (ev§ p)
ev§ (H0§ x y) = ev§ x < ev§ y
ev§ (I0§ f x) = f (ev§ x)
";

/// Something declared, which is written only if it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Item {
    Vectors,
    Tag,
    Data(Id),
    Co(Id),
    Effect(Id),
    Trait(Id),
    Instance(usize),
    Made,
    Eval,
    Def(Id),
}

pub struct Printer<'p> {
    program: &'p Program,
    /// what each of its names ends in
    end: String,
    names: HashMap<Id, String>,
    /// the functions defined inside others
    locals: HashMap<Id, Rc<Sig>>,
    /// how many of each letter there are in the definition being written
    count: HashMap<&'static str, usize>,
    used: HashSet<Item>,
    left: VecDeque<Item>,
}

/// Letters for constructors, destructors and operations.
const LETTERS: [&str; 8] = ["A", "B", "C", "E", "F", "G", "H", "I"];

/// The declarations `p` uses, its expression, and the type of that; each of its names ends in
/// `end`, so that several can be one program.
pub fn written(p: &Program, end: &str) -> (String, String, String) {
    let locals = p.locals().into_iter().map(|s| (s.id, s)).collect();
    let mut out = Printer { program: p, end: end.to_string(), names: HashMap::new(), locals, count: HashMap::new(), used: HashSet::new(), left: VecDeque::new() };
    let (main, ty) = (atom(out.term(&p.main, true)), out.ty(&p.main.ty));
    let mut items = Vec::new();
    while let Some(item) = out.left.pop_front() {
        out.count.clear();
        items.push((item, out.item(item)));
    }
    items.sort_by_key(|(item, _)| *item);
    let decls = items.into_iter().map(|(_, text)| text.replace('§', end)).collect::<Vec<_>>().join("\n");
    (decls, main, ty)
}

/// Whether `text` can be an argument as it is.
fn closed(text: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || "_.'§".contains(c);
    if text.chars().all(word) {
        return true;
    }
    let (open, shut) = match text.as_bytes() {
        [b'(', .., b')'] => ('(', ')'),
        [b'#', b'[', .., b']'] => ('[', ']'),
        [b'"', .., b'"'] | [b'\'', .., b'\''] => return !text[1..text.len() - 1].contains(['"', '\'']),
        _ => return false,
    };
    // (the bracket it ends with is the one it starts with: a quoted one is
    // taken for no bracket of the program's by giving up on any quote)
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        if c == '"' || c == '\'' {
            return false;
        }
        depth += i32::from(c == open) - i32::from(c == shut);
        if depth == 0 && i > 1 && i + 1 < text.len() {
            return false;
        }
    }
    true
}

fn atom(text: String) -> String {
    if closed(&text) {
        text
    } else {
        format!("({text})")
    }
}

/// Whether what is of type `t` is not told so by the type of what it is put
/// in, where that holds any type: `(0, \_ -> 1) : (Int, Int -> Int8)` is
/// refused, and so are an array of what needs telling and a `case` on what
/// says a type.
fn untold(t: &Ty) -> bool {
    t.any(&|t| matches!(t, Ty::Fun(..) | Ty::Array(_) | Ty::Of(_) | Ty::Co(..)))
}

/// Whether the checker may stop on what `t`'s effects are worked out to be:
/// it does on a call whose effects are any, `x |> f`, under a pattern that
/// binds something (`known_bug_effects_found_under_a_pattern_are_told`).
fn fragile(t: &Term) -> bool {
    let mut found = false;
    let polymorphic = |f: &Term| matches!(&*f.is, Is::Def { any_row: true, .. });
    walk(Piece::Term(&mut t.clone()), &mut |p| {
        if let Piece::Term(t) = p {
            found |= matches!(&*t.is, Is::Pipe(..) | Is::Handle { .. }) || polymorphic(t);
        }
    });
    found
}

/// Whether the type of `t` is worked out only after what follows it, as that
/// of a number is, alone or in something.
fn found_late(t: &Term) -> bool {
    // (and that of a number an operation gives, which is then matched on:
    // `known_bug_a_number_matched_is_of_the_type_its_row_says`)
    let numbers = |t: &Ty| t.any(&|t| matches!(t, Ty::Word(_) | Ty::Float32));
    matches!(*t.is, Is::Lit(_) | Is::Pair(..) | Is::Ctor { .. } | Is::Bin(..) | Is::Array(_)) || (matches!(*t.is, Is::Perform { .. }) && numbers(&t.ty))
}

/// Whether `k` is called, if it is, before anything is looked at: in no
/// alternative of a `case`, no branch of an `if`, and nothing else.
fn goes_on_at_once(t: &Term, k: Id) -> bool {
    let without = |t: &Term| !t.uses().names.contains(&k);
    match &*t.is {
        _ if without(t) => true,
        Is::App(f, args) => args.iter().all(without) && (matches!(*f.is, Is::Var(x) if x == k) || goes_on_at_once(f, k)),
        Is::Lam(_, e) => goes_on_at_once(e, k),
        Is::Let(locals, e) => match &locals[..] {
            [Local::Val { is, .. }] => goes_on_at_once(is, k) && without(e),
            _ => false,
        },
        _ => false,
    }
}

/// The effects of a function of this type.
fn row_of(t: &Ty) -> Row {
    match t {
        Ty::Fun(_, _, row) => row.clone(),
        _ => Row::default(),
    }
}

/// A float, which has no exponent in Idyll.
pub fn float(x: f64) -> String {
    let text = format!("{}", x.abs());
    let text = match () {
        _ if x.is_nan() => return "(0.0 / 0.0)".into(),
        _ if x.is_infinite() => "1.0 / 0.0".into(),
        _ if text.contains('.') => text,
        _ => format!("{text}.0"),
    };
    match (x.is_sign_negative(), x.is_infinite()) {
        (true, true) => "(-1.0 / 0.0)".into(),
        (true, false) => format!("(-{text})"),
        (false, true) => format!("({text})"),
        (false, false) => text,
    }
}

/// A character as it is written between quotes of either kind.
pub fn escaped(c: char) -> String {
    match c {
        '\n' => "\\n".into(),
        '\t' => "\\t".into(),
        '"' | '\'' | '\\' | '$' => format!("\\{c}"),
        c => c.to_string(),
    }
}

pub fn quoted(s: &str) -> String {
    format!("\"{}\"", s.chars().map(|c| if c == '\'' { "'".into() } else { escaped(c) }).collect::<String>())
}

impl Printer<'_> {
    fn need(&mut self, item: Item) {
        if self.used.insert(item) {
            self.left.push_back(item);
        }
    }

    /// A name for `id`, the first time a new one: `kind` and how many of its
    /// kind there are here.
    fn name(&mut self, id: Id, kind: &'static str) -> String {
        if let Some(name) = self.names.get(&id) {
            return name.clone();
        }
        let name = self.fresh(kind);
        self.names.insert(id, name.clone());
        name
    }

    fn fresh(&mut self, kind: &'static str) -> String {
        let n = self.count.entry(kind).or_insert(0);
        let name = match kind {
            // type variables
            "a" => ["a", "b", "c", "d"].get(*n).map_or_else(|| format!("a{n}"), |s| s.to_string()),
            _ => format!("{kind}{n}"),
        };
        *n += 1;
        name
    }

    fn data(&self, id: Id) -> &Data {
        self.program.datas.iter().find(|d| d.id == id).expect("a data type")
    }

    fn ctor(&mut self, data: Id, ctor: usize) -> String {
        match (data, ctor) {
            (MAYBE, 0) => return "Nothing".into(),
            (MAYBE, _) => return "Just".into(),
            (LIST, 0) => return "Nil".into(),
            (LIST, _) => return "(::)".into(),
            _ => self.need(Item::Data(data)),
        }
        // (a record's is named as it is)
        let name = if self.data(data).style == Style::Record { "D" } else { LETTERS[ctor] };
        format!("{name}{}{}", data - EXPR, self.end)
    }

    fn field(&self, data: Id, field: usize) -> String {
        format!("{}{}{}", ["p", "q", "r"][field], data - EXPR, self.end)
    }

    fn dtor(&self, co: Id, dtor: usize) -> String {
        format!("{}s{}{}", LETTERS[dtor], self.program.codatas.iter().position(|c| c.id == co).expect("a codata type"), self.end)
    }

    fn nth_effect(&self, id: Id) -> usize {
        self.program.effects.iter().position(|e| e.id == id).expect("an effect")
    }

    fn op(&mut self, effect: Id, op: usize) -> String {
        self.need(Item::Effect(effect));
        format!("op{}{}{}", ["a", "b", "c"][op], self.nth_effect(effect), self.end)
    }

    fn nth_trait(&self, id: Id) -> usize {
        self.program.traits.iter().position(|t| t.id == id).expect("a trait")
    }

    fn method(&mut self, of: Id, method: usize) -> String {
        self.need(Item::Trait(of));
        format!("m{}{}{}", ["a", "b", "c"][method], self.nth_trait(of), self.end)
    }

    /// The instance of `of` at `at` is used, and what it wants in turn.
    fn wanted(&mut self, of: Id, at: &Ty) {
        self.need(Item::Trait(of));
        for (i, inst) in self.program.instances.iter().enumerate() {
            let mut sub = Sub { of: self.program.of.iter().map(|(t, _)| t.clone()).collect(), ..Sub::default() };
            if inst.of == of && matches(&inst.at, at, &inst.vars, &mut sub) {
                self.need(Item::Instance(i));
                for v in &inst.wants {
                    if let Some(t) = sub.types.get(v) {
                        self.wanted(of, t);
                    }
                }
            }
        }
    }

    // -- types --

    fn ty(&mut self, t: &Ty) -> String {
        let applied = |this: &mut Self, head: String, args: &[Ty]| args.iter().fold(head, |out, a| format!("{out} {}", atom(this.ty(a))));
        match t {
            Ty::Int => "Int".into(),
            Ty::Word(w) => w.name().into(),
            Ty::Float => "Float".into(),
            Ty::Float32 => "Float32".into(),
            Ty::Bool => "Bool".into(),
            Ty::Char => "Char".into(),
            Ty::Str => "String".into(),
            Ty::Unit => "()".into(),
            Ty::Pair(a, b) => format!("({}, {})", self.ty(a), self.ty(b)),
            Ty::Array(a) => applied(self, "Array".into(), &[Ty::clone(a)]),
            Ty::Ref(a) => applied(self, "Ref".into(), &[Ty::clone(a)]),
            Ty::Data(MAYBE, args) => applied(self, "Maybe".into(), args),
            Ty::Data(LIST, args) => applied(self, "List".into(), args),
            Ty::Data(d, args) => {
                self.need(Item::Data(*d));
                let head = format!("D{}{}", d - EXPR, self.end);
                applied(self, head, args)
            }
            Ty::Co(d, args) => {
                self.need(Item::Co(*d));
                let head = self.co(*d);
                applied(self, head, args)
            }
            Ty::Vec(n, a) => {
                self.need(Item::Vectors);
                let end = self.end.clone();
                let size = (0..*n).fold(format!("Z{end}"), |s, _| format!("(S{end} {s})"));
                applied(self, format!("Vec{end} {size}"), &[Ty::clone(a)])
            }
            Ty::Var(v) => self.name(*v, "a"),
            Ty::Tag => {
                self.need(Item::Tag);
                format!("Tag{}", self.end)
            }
            Ty::Of(t) => {
                self.need(Item::Tag);
                let t = self.name(*t, "x");
                format!("Of{} {t}", self.end)
            }
            Ty::Fun(args, gives, row) => {
                let args: String = args.iter().map(|a| self.arg(a)).collect();
                format!("{args}{}{}", self.given(gives), self.row(row))
            }
        }
    }

    fn co(&self, id: Id) -> String {
        format!("O{}{}", self.program.codatas.iter().position(|c| c.id == id).expect("a codata type"), self.end)
    }

    /// What a function gives: another one is written in parentheses, which
    /// says no other type, but keeps its effects its own.
    fn given(&mut self, t: &Ty) -> String {
        let text = self.ty(t);
        if matches!(t, Ty::Fun(..)) { format!("({text})") } else { text }
    }

    fn arg(&mut self, a: &Arg) -> String {
        let text = self.ty(&a.ty);
        match a.ty {
            _ if a.erased => format!("(x : [0] {}) -> ", atom(text)),
            Ty::Fun(..) => format!("({text}) -> "),
            _ => format!("{text} -> "),
        }
    }

    fn row(&mut self, row: &Row) -> String {
        if row.is_empty() {
            return String::new();
        }
        let mut names: Vec<String> = row.effects.iter().map(|(e, args)| self.effect(*e, args)).collect();
        if row.mutates {
            names.push("Mut".into());
        }
        match row.var.map(|v| self.name(v, "e")) {
            None if names.len() == 1 && closed(&names[0]) => format!(" ! {}", names[0]),
            None => format!(" ! {{{}}}", names.join(", ")),
            Some(v) if names.is_empty() => format!(" ! {v}"),
            Some(v) => format!(" ! {{{} | {v}}}", names.join(", ")),
        }
    }

    fn effect(&mut self, id: Id, args: &[Ty]) -> String {
        self.need(Item::Effect(id));
        let head = format!("Ef{}{}", self.nth_effect(id), self.end);
        args.iter().fold(head, |out, a| format!("{out} {}", atom(self.ty(a))))
    }

    fn sig(&mut self, s: &Sig) -> String {
        let mut out = String::new();
        for v in &s.vars {
            out += &format!("{{{} : Type}} -> ", self.name(*v, "a"));
        }
        if let Some((v, many)) = s.row_var {
            out += &format!("{{{} : Effect{}}} -> ", self.name(v, "e"), if many { " []" } else { "" });
        }
        for (of, v) in &s.wants {
            self.need(Item::Trait(*of));
            let v = self.name(*v, "a");
            out += &format!("Tr{}{} {v} => ", self.nth_trait(*of), self.end);
        }
        for p in &s.params {
            // (a tag the rest of the type may mention)
            let named = p.arg.ty == Ty::Tag;
            out += &if named { format!("({} : {}) -> ", self.name(p.id, "x"), self.ty(&Ty::Tag)) } else { self.arg(&p.arg) };
        }
        out += &self.given(&s.gives);
        out + &self.row(&s.row)
    }

    // -- terms --

    /// `text`, a term of type `t`, with the type written.
    fn said(&mut self, text: String, t: &Ty) -> String {
        format!("({} : {})", atom(text), self.ty(t))
    }

    fn atom(&mut self, t: &Term, known: bool) -> String {
        atom(self.term(t, known))
    }

    fn atoms(&mut self, head: String, args: &[Term], known: impl Fn(usize) -> bool) -> String {
        args.iter().enumerate().fold(head, |out, (i, a)| format!("{out} {}", self.atom(a, known(i))))
    }

    fn lit(&mut self, l: &Lit, t: &Ty, known: bool) -> String {
        let text = match l {
            Lit::Int(n) if *t == Ty::Word(Width::U64) && *n < 0 => return format!("(toUInt64 ({n}))"),
            Lit::Int(n) if *n < 0 => format!("({n})"),
            Lit::Int(n) => n.to_string(),
            Lit::Float(x) => float(*x),
            Lit::Bool(b) => if *b { "True" } else { "False" }.into(),
            Lit::Char(c) => format!("'{}'", escaped(*c)),
            Lit::Str(s) => quoted(s),
            Lit::Unit => "()".into(),
            Lit::Tag(n) => {
                self.need(Item::Tag);
                format!("T{n}{}", self.end)
            }
        };
        if !known && matches!(t, Ty::Word(_) | Ty::Float32) { format!("({text} : {})", self.ty(t)) } else { text }
    }

    /// A function of the program's, given `args`.
    fn call(&mut self, f: &Is, args: &[Term], gives: &Ty, known: bool) -> String {
        match f {
            Is::Def { def, at, written, .. } => {
                let local = self.locals.get(def).cloned();
                let of_program = || self.program.defs.iter().find(|d| d.sig.id == *def).map(|d| d.sig.clone());
                let sig = local.clone().or_else(of_program).expect("a definition");
                for (of, v) in &sig.wants {
                    let at = &at[sig.vars.iter().position(|x| x == v).expect("a variable of its own")];
                    self.wanted(*of, at);
                }
                let name = if local.is_some() {
                    self.name(*def, "g")
                } else {
                    self.need(Item::Def(*def));
                    self.def(*def)
                };
                let found = |v: &Id| sig.params.iter().take(args.len()).any(|p| p.arg.ty.mentions(*v));
                let written = !at.is_empty() && (*written || !sig.vars.iter().all(found));
                let head = if written { at.iter().fold(name, |out, t| format!("{out} {{{}}}", self.ty(t))) } else { name };
                let any_row = |t: &Ty| sig.row_var.is_some_and(|(v, _)| row_of(t).var == Some(v));
                let says = |i: usize| {
                    let ty = &sig.params[i].arg.ty;
                    !any_row(ty) && (written || !sig.vars.iter().any(|v| ty.mentions(*v)))
                };
                self.atoms(head, args, says)
            }
            Is::Method { of, method, at } => {
                self.wanted(*of, at);
                let name = self.method(*of, *method);
                let t = self.program.traits.iter().find(|t| t.id == *of).expect("a trait");
                let (var, takes) = (t.var, t.methods[*method].0.clone());
                let found = takes.iter().take(args.len()).any(|t| t.mentions(var));
                let text = self.atoms(name, args, |i| !takes[i].mentions(var));
                if known || found { text } else { self.said(text, gives) }
            }
            _ => unreachable!("not a definition"),
        }
    }

    fn def(&mut self, def: Id) -> String {
        let n = self.program.defs.iter().position(|d| d.sig.id == def).expect("a definition");
        format!("f{n}{}", self.end)
    }

    fn built(&mut self, t: &Term, data: Id, ctor: usize, args: &[Term], known: bool) -> String {
        let decl = self.data(data).clone();
        let c = &decl.ctors[ctor];
        let name = self.ctor(data, ctor);
        // each type variable has to be found, from a field or from around
        let mut found: Vec<Id> = Vec::new();
        let says = |i: usize, found: &[Id]| {
            let ty = &c.fields[i].ty;
            c.vars.iter().chain(&decl.params).all(|v| !ty.mentions(*v) || found.contains(v))
        };
        if !known {
            let given = |v: &Id| c.fields.iter().take(args.len()).any(|f| f.ty.mentions(*v));
            if !decl.params.iter().all(given) || decl.style == Style::Indexed {
                let text = self.built(t, data, ctor, args, true);
                return self.said(text, &t.ty);
            }
        } else {
            found.extend(&decl.params);
        }
        let mut written = Vec::new();
        for (i, a) in args.iter().enumerate() {
            // (nor is a function told what it is to be by the type of what it
            // is put in, where that is any type)
            let any = c.vars.iter().chain(&decl.params).any(|v| c.fields[i].ty.mentions(*v));
            written.push(self.term(a, says(i, &found) && !(any && untold(&a.ty))));
            found.extend(c.vars.iter().chain(&decl.params).filter(|v| c.fields[i].ty.mentions(**v)));
        }
        if let (LIST, 1, [x, xs]) = (data, ctor, &written[..]) {
            let operand = |text: &str, e: &Term| if matches!(*e.is, Is::Ctor { data: LIST, .. }) && !text.starts_with('(') { text.to_string() } else { atom(text.to_string()) };
            return format!("{} :: {}", atom(x.clone()), operand(xs, &args[1]));
        }
        if decl.style == Style::Record {
            let fields: Vec<String> = written.iter().enumerate().map(|(i, e)| format!("{} = {e}", self.field(data, i))).collect();
            return format!("{name} {{ {} }}", fields.join(", "));
        }
        written.into_iter().fold(name, |out, a| format!("{out} {}", atom(a)))
    }

    /// Something whose fields or destructors are asked for: its type is said
    /// by its name, or written.
    fn looked_at(&mut self, t: &Term) -> String {
        match *t.is {
            Is::Var(_) => self.term(t, false),
            _ => {
                let text = self.term(t, true);
                self.said(text, &t.ty)
            }
        }
    }

    pub fn term(&mut self, t: &Term, known: bool) -> String {
        match &*t.is {
            Is::Erased(e) => self.term(e, known),
            // a function's type where it is worked out says how often it uses
            // each thing it takes, which another's of the same type may not
            Is::Var(_) | Is::Def { .. } | Is::App(..) | Is::Method { .. } if !known && matches!(t.ty, Ty::Fun(..)) => {
                let text = self.term(t, true);
                self.said(text, &t.ty)
            }
            Is::Lit(l) => self.lit(l, &t.ty, known),
            Is::Var(x) => self.name(*x, "x"),
            f @ (Is::Def { .. } | Is::Method { .. }) => self.call(f, &[], &t.ty, known),
            Is::App(f, args) => match &*f.is {
                f @ (Is::Def { .. } | Is::Method { .. }) => self.call(f, args, &t.ty, known),
                _ => {
                    let head = self.atom(f, matches!(*f.is, Is::Var(_)));
                    self.atoms(head, args, |_| true)
                }
            },
            Is::Pipe(x, f) => {
                let f = match &*f.is {
                    Is::Lam(..) => self.atom(f, false),
                    // (how often one worked out uses what it is given has to
                    // be said)
                    _ => {
                        let text = self.term(f, true);
                        self.said(text, &f.ty)
                    }
                };
                format!("{} |> {f}", self.atom(x, false))
            }
            Is::Ctor { data, ctor, args } => self.built(t, *data, *ctor, args, known),
            Is::Pair(a, b) => format!("({}, {})", self.term(a, known && !untold(&a.ty)), self.term(b, known && !untold(&b.ty))),
            Is::Array(items) => {
                let items: Vec<String> = items.iter().enumerate().map(|(i, e)| self.term(e, known || i > 0)).collect();
                format!("#[{}]", items.join("; "))
            }
            Is::Vec(items) => {
                self.need(Item::Vectors);
                let mut text = format!("VNil{}", self.end);
                for e in items.iter().rev() {
                    let e = self.atom(e, !untold(&e.ty));
                    text = format!("VCons{} {e} {}", self.end, atom(text));
                }
                if known { text } else { self.said(text, &t.ty) }
            }
            Is::Bin(op, a, b) => {
                let says = *op == "++";
                format!("{} {op} {}", self.atom(a, says), self.atom(b, true))
            }
            Is::Call(name, args) => {
                let head = match *name {
                    "mk" => {
                        self.need(Item::Made);
                        format!("mk{}", self.end)
                    }
                    "ev" => {
                        self.need(Item::Eval);
                        format!("ev{}", self.end)
                    }
                    name if name.starts_with('v') => {
                        self.need(Item::Vectors);
                        format!("{name}{}", self.end)
                    }
                    name => name.to_string(),
                };
                self.atoms(head, args, |_| false)
            }
            Is::Holes(before, e, after) => {
                let (before, after) = (quoted(before), quoted(after));
                format!("{}${{{}}}{}", &before[..before.len() - 1], self.term(e, false), &after[1..])
            }
            // (what a function gives is worked out late where nothing says
            // it, and it is to do no more than it does: `known_bug_a_type_worked_out_is_the_type`)
            Is::Lam(_, body) if !known && !(matches!(*body.is, Is::Lit(_) | Is::Var(_)) && row_of(&t.ty).is_empty()) => {
                let text = self.term(t, true);
                self.said(text, &t.ty)
            }
            Is::Lam(params, body) => {
                let uses = body.uses().names;
                let binders: Vec<String> = params
                    .iter()
                    .map(|(x, a)| {
                        let name = if uses.contains(x) { self.name(*x, "x") } else { "_".into() };
                        match (known, a.erased) {
                            (true, _) => name,
                            (false, true) => format!("({name} : [0] {})", atom(self.ty(&a.ty))),
                            (false, false) => format!("({name} : {})", self.ty(&a.ty)),
                        }
                    })
                    .collect();
                format!("\\{} -> {}", binders.join(" "), self.term(body, known))
            }
            Is::Field(e, data, field) => format!("{}.{}", self.looked_at(e), self.field(*data, *field)),
            Is::Observe(e, co, dtor, args) => {
                let head = format!("{}.{}", self.looked_at(e), self.dtor(*co, *dtor));
                self.atoms(head, args, |_| true)
            }
            Is::Perform { effect, op, args } => {
                let generic = !self.program.effects[self.nth_effect(*effect)].params.is_empty();
                let head = self.op(*effect, *op);
                if args.is_empty() { format!("{head} ()") } else { self.atoms(head, args, |_| !generic) }
            }
            // what is worked out in several ways, by a handler, or after
            // something with effects is said to be of its type
            Is::Case(..) | Is::Handle { .. } | Is::Cocase(_) | Is::Let(..) | Is::Update(..) | Is::If(..) if !known => {
                let text = self.term(t, true);
                self.said(text, &t.ty)
            }
            Is::Update(e, data, field, new) => {
                let e = self.looked_at(e);
                format!("{{ {e} | {} = {} }}", self.field(*data, *field), self.term(new, !untold(&new.ty)))
            }
            Is::If(c, a, b) => format!("if {} then {} else {}", self.term(c, true), self.atom(a, true), self.atom(b, true)),
            Is::Let(locals, body) => {
                let lines: Vec<String> = locals.iter().flat_map(|l| self.local(l)).collect();
                let body = self.term(body, known);
                match &lines[..] {
                    [one] => format!("let {one} in {body}"),
                    _ => format!("let {{ {} }} in {body}", lines.join("; ")),
                }
            }
            Is::Case(e, alts) => {
                let mut text = self.term(e, found_late(e));
                if found_late(e) {
                    text = self.said(text, &e.ty);
                }
                let alts: Vec<String> = alts.iter().map(|a| self.alt(a)).collect();
                format!("case {text} of {{ {} }}", alts.join("; "))
            }
            Is::Cocase(methods) => {
                let Ty::Co(co, _) = t.ty else { unreachable!("a cocase of no codata type") };
                self.need(Item::Co(co));
                let methods: Vec<String> = methods.iter().enumerate().map(|(i, m)| self.gives(co, i, m)).collect();
                format!("cocase {{ {} }}", methods.join("; "))
            }
            Is::Handle { effect, inside, body, result, clauses } => {
                let e = &self.program.effects[self.nth_effect(*effect)];
                let plain = matches!(*body.is, Is::Var(_) | Is::App(..) | Is::Perform { .. } | Is::Case(..) | Is::If(..));
                let alone = inside.effects.len() == 1 && !inside.mutates && inside.var.is_none();
                let body = if e.params.is_empty() && plain && alone && !fragile(body) {
                    self.atom(body, false)
                } else {
                    // what the effect is of has to be said: here, by the type
                    // of a function that does what is handled (as have the
                    // effects of much that is handled, for the checker to
                    // find those of going on with it)
                    let g = self.fresh("g");
                    let ty = self.ty(&Ty::Fun(vec![arg(Ty::Unit)], Rc::new(body.ty.clone()), inside.clone()));
                    format!("(let {{ {g} : {ty}; {g} _ = {} }} in {g} ())", self.term(body, true))
                };
                let x = self.bound(result.0, &result.1);
                let mut lines = vec![format!("return {x} -> {}", self.term(&result.1, true))];
                for (i, c) in clauses.iter().enumerate() {
                    let op = self.op(*effect, i);
                    let args: Vec<String> = c.args.iter().map(|x| self.bound(*x, &c.body)).collect();
                    let args = if args.is_empty() { "_".into() } else { args.join(" ") };
                    if goes_on_at_once(&c.body, c.resume) {
                        let k = self.bound(c.resume, &c.body);
                        lines.push(format!("{op} {args} {k} -> {}", self.term(&c.body, true)));
                        continue;
                    }
                    // going on only in some case is done by a function given
                    // how to (`known_bug_a_handler_goes_on_in_a_case`)
                    let (g, k) = (self.fresh("g"), self.fresh("x"));
                    let ty = self.ty(&Ty::Fun(vec![arg(c.goes.clone())], Rc::new(c.body.ty.clone()), row_of(&c.goes)));
                    let own = self.bound(c.resume, &c.body);
                    lines.push(format!("{op} {args} {k} -> let {{ {g} : {ty}; {g} {own} = {} }} in {g} {k}", self.term(&c.body, true)));
                }
                format!("handle {body} with {{ {} }}", lines.join("; "))
            }
        }
    }

    /// A destructor's equation, what it takes written before the arrow.
    fn gives(&mut self, co: Id, dtor: usize, m: &Term) -> String {
        let takes = self.program.codatas.iter().find(|c| c.id == co).expect("a codata type").dtors[dtor].0.len();
        let name = self.dtor(co, dtor);
        match &*m.is {
            Is::Lam(params, body) if takes == params.len() => {
                let args: Vec<String> = params.iter().map(|(x, _)| self.bound(*x, body)).collect();
                format!("{name} {} -> {}", args.join(" "), self.term(body, true))
            }
            _ => format!("{name} -> {}", self.term(m, true)),
        }
    }

    /// `x`'s name where it is bound over `body`: `_` if that has no use of it.
    fn bound(&mut self, x: Id, body: &Term) -> String {
        if body.uses().names.contains(&x) { self.name(x, "x") } else { "_".into() }
    }

    fn pat(&mut self, p: &Pat, uses: &HashSet<Id>) -> String {
        match p {
            // (one a type mentions has a name already)
            Pat::Var(x) if uses.contains(x) || self.names.contains_key(x) => self.name(*x, "x"),
            Pat::Var(_) => "_".into(),
            Pat::Lit(l) => self.lit(l, &Ty::Unit, true),
            Pat::Pair(a, b) => format!("({}, {})", self.pat(a, uses), self.pat(b, uses)),
            Pat::As(x, p) if uses.contains(x) => format!("{}@{}", self.name(*x, "x"), atom(self.pat(p, uses))),
            Pat::As(_, p) => self.pat(p, uses),
            Pat::Ctor { data, ctor, args } => {
                let name = self.ctor(*data, *ctor);
                let args: Vec<String> = args.iter().map(|a| self.pat(a, uses)).collect();
                if let (LIST, [x, xs]) = (*data, &args[..]) {
                    return format!("({} :: {})", atom(x.clone()), atom(xs.clone()));
                }
                if self.data(*data).style == Style::Record {
                    let fields: Vec<String> = args.iter().enumerate().map(|(i, p)| format!("{} = {p}", self.field(*data, i))).collect();
                    return format!("{name} {{ {} }}", fields.join(", "));
                }
                args.into_iter().fold(name, |out, a| format!("{out} {}", atom(a)))
            }
        }
    }

    fn alt(&mut self, a: &Alt) -> String {
        let mut uses = a.body.uses().names;
        uses.extend(a.guard.iter().flat_map(|g| g.uses().names));
        let pat = self.pat(&a.pat, &uses);
        let guard = a.guard.as_ref().map(|g| format!(" | {}", self.guard(g))).unwrap_or_default();
        let mut body = self.term(&a.body, true);
        // (what a handler gives is found from how it goes on, and here in
        // terms of what is matched: `known_bug_a_type_worked_out_is_the_type`)
        if fragile(&a.body) {
            body = self.said(body, &a.body.ty);
        }
        format!("{pat}{guard} -> {body}")
    }

    /// A guard, in parentheses if it starts with a word of the language's.
    fn guard(&mut self, g: &Term) -> String {
        let text = self.term(g, true);
        let opens = ["case ", "if ", "let ", "handle ", "\\"].iter().any(|w| text.starts_with(w));
        if opens { format!("({text})") } else { text }
    }

    fn local(&mut self, l: &Local) -> Vec<String> {
        match l {
            Local::Val { id, signed, is } => {
                let name = self.name(*id, "x");
                let late = !signed && found_late(is);
                let mut is_text = self.term(is, *signed || late);
                if late {
                    is_text = self.said(is_text, &is.ty);
                }
                let line = format!("{name} = {is_text}");
                if *signed { vec![format!("{name} : {}", self.ty(&is.ty)), line] } else { vec![line] }
            }
            Local::Pat(p, e) => {
                let mut bound = Vec::new();
                p.binds(&mut bound);
                let is = self.term(e, true);
                vec![format!("{} = {}", self.pat(p, &bound.into_iter().collect()), self.said(is, &e.ty))]
            }
            Local::Def(d) => {
                let name = self.name(d.sig.id, "g");
                let mut lines = vec![format!("{name} : {}", self.sig(&d.sig))];
                lines.extend(d.eqs.iter().map(|e| self.eq(&name, e, " ")));
                lines
            }
        }
    }

    /// An equation, its guards and its `where` after `sep`.
    fn eq(&mut self, name: &str, eq: &Eq, sep: &str) -> String {
        let mut uses = Uses::default();
        uses.body(&mut eq.body.clone());
        let mut out = name.to_string();
        for p in &eq.pats {
            out += &format!(" {}", atom(self.pat(p, &uses.names)));
        }
        let Body { guards, last, locals } = &eq.body;
        let locals: Vec<String> = locals.iter().flat_map(|l| self.local(l)).collect();
        for (g, e) in guards {
            out += &format!("{sep}| {} = {}", self.guard(g), self.term(e, true));
        }
        let last = self.term(last, true);
        out += &if guards.is_empty() { format!(" = {last}") } else { format!("{sep}| otherwise = {last}") };
        if !locals.is_empty() {
            out += &format!("{sep}where {{ {} }}", locals.join("; "));
        }
        out
    }

    // -- declarations --

    fn item(&mut self, item: Item) -> String {
        match item {
            Item::Vectors => VECTORS.into(),
            Item::Eval => {
                self.need(Item::Data(EXPR));
                EVAL.into()
            }
            Item::Tag => {
                let of: Vec<String> = (0..3).map(|i| format!("Of§ T{i}§ = {}\n", self.ty(&self.program.of[i].0))).collect();
                format!("data Tag§ = T0§ | T1§ | T2§\nuse Tag§.*\n\nOf§ : Tag§ -> Type\n{}", of.concat())
            }
            Item::Made => {
                self.need(Item::Tag);
                let made: Vec<String> = (0..3).map(|i| format!("mk§ T{i}§ = {}\n", self.term(&self.program.of[i].1, true))).collect();
                format!("mk§ : (t : Tag§) -> Of§ t\n{}", made.concat())
            }
            Item::Data(id) => self.data_item(&self.data(id).clone()),
            Item::Co(id) => {
                let c = self.program.codatas.iter().find(|c| c.id == id).expect("a codata type");
                let params: String = c.params.iter().map(|v| format!(" ({} : Type)", self.name(*v, "a"))).collect();
                let own = self.ty(&Ty::Co(id, c.params.iter().map(|v| Ty::Var(*v)).collect()));
                let mut out = format!("codata {}{params} where\n", self.co(id));
                for (i, (takes, gives)) in c.dtors.iter().enumerate() {
                    let takes: String = takes.iter().map(|t| self.arg(&arg(t.clone()))).collect();
                    out += &format!("  {} : {own} -> {takes}{}\n", self.dtor(id, i), self.given(gives));
                }
                out
            }
            Item::Effect(id) => {
                let e = &self.program.effects[self.nth_effect(id)];
                let params: String = e.params.iter().map(|v| format!(" ({} : Type)", self.name(*v, "a"))).collect();
                let mut out = format!("effect Ef{}§{params} where\n", self.nth_effect(id));
                for (i, op) in e.ops.iter().enumerate() {
                    let takes: String = op.takes.iter().map(|t| format!("(x : [] {}) -> ", atom(self.ty(t)))).collect();
                    let takes = if takes.is_empty() { "() -> ".into() } else { takes };
                    out += &format!("  {}{} : {takes}{}\n", if op.many { "@many " } else { "" }, self.op(id, i), self.given(&op.gives));
                }
                out
            }
            Item::Trait(id) => {
                let n = self.nth_trait(id);
                let t = &self.program.traits[n];
                let mut out = format!("trait Tr{n}§ ({} : Type) where\n", self.name(t.var, "a"));
                for (i, (takes, gives)) in t.methods.iter().enumerate() {
                    let takes: String = takes.iter().map(|t| self.arg(&arg(t.clone()))).collect();
                    out += &format!("  {} : {takes}{}\n", self.method(id, i), self.given(gives));
                }
                out
            }
            Item::Instance(n) => {
                let inst = &self.program.instances[n];
                let of = format!("Tr{}§", self.nth_trait(inst.of));
                let wants: String = inst.wants.iter().map(|v| format!("{of} {} => ", self.name(*v, "a"))).collect();
                let mut out = format!("instance {wants}{of} {} where\n", atom(self.ty(&inst.at)));
                for (i, eqs) in inst.methods.iter().enumerate() {
                    let name = self.method(inst.of, i);
                    for eq in eqs {
                        out += &format!("  {}\n", self.eq(&name, eq, " "));
                    }
                }
                out
            }
            Item::Def(id) => {
                let d = self.program.defs.iter().find(|d| d.sig.id == id).expect("a definition");
                let name = self.def(id);
                let mut out = format!("{name} : {}\n", self.sig(&d.sig));
                for eq in &d.eqs {
                    out += &format!("{}\n", self.eq(&name, eq, "\n  "));
                }
                out
            }
        }
    }

    fn data_item(&mut self, d: &Data) -> String {
        let name = format!("D{}§", d.id - EXPR);
        let own = Ty::Data(d.id, d.params.iter().map(|v| Ty::Var(*v)).collect());
        let params: String = d.params.iter().map(|v| format!(" {}", self.name(*v, "a"))).collect();
        match d.style {
            Style::Plain => {
                let ctors: Vec<String> = (0..d.ctors.len())
                    .map(|i| {
                        let name = self.ctor(d.id, i);
                        d.ctors[i].fields.iter().fold(name, |out, f| format!("{out} {}", atom(self.ty(&f.ty))))
                    })
                    .collect();
                format!("data {name}{params} = {}\nuse {name}.*\n", ctors.join(" | "))
            }
            Style::Record => {
                let params: String = d.params.iter().map(|v| format!(" ({} : Type)", self.name(*v, "a"))).collect();
                let fields: Vec<String> = d.ctors[0].fields.iter().enumerate().map(|(i, f)| format!("{} : {}", self.field(d.id, i), self.ty(&f.ty))).collect();
                format!("record {name}{params} = {{ {} }}\n", fields.join(", "))
            }
            Style::Indexed => {
                let kind = "Type -> ".repeat(d.params.len());
                let mut out = format!("data {name} : {kind}Type{} where\n", if d.large { " 1" } else { "" });
                for (i, c) in d.ctors.iter().enumerate() {
                    let free = if c.vars.is_empty() && c.gives == own_args(&own) { &d.params } else { &c.vars };
                    let vars: String = free.iter().map(|v| format!("{{{} : Type}} -> ", self.name(*v, "a"))).collect();
                    let fields: String = c.fields.iter().map(|f| self.arg(f)).collect();
                    out += &format!("  {} : {vars}{fields}{}\n", self.ctor(d.id, i), self.ty(&Ty::Data(d.id, c.gives.clone())));
                }
                out + &format!("use {name}.*\n")
            }
        }
    }
}

fn own_args(own: &Ty) -> Vec<Ty> {
    match own {
        Ty::Data(_, args) => args.clone(),
        _ => Vec::new(),
    }
}

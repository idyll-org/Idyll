//! **Finding a declaration, by name or by type**: what the REPL's `Ctrl-F`
//! finder and `:find` search.
//!
//! A query is read one of two ways, and [`Query::parse`] decides which:
//!
//! - **By name**, fuzzily, the way Helix's pickers match (the same matcher,
//!   `nucleo`): `shw` finds `showInt`.  Against the name alone, or, once the
//!   query has a `.` or a space in it and so says something about where the
//!   name lives, against its whole path: `Vector.len` and `vec len` find
//!   `Std.Collections.Vector.len` and not `FileMeta.len`, and `Nat.` the
//!   constructors of `Nat`.
//! - **By type**, the way Hoogle does, when the query is a type rather than a
//!   name: it has an arrow or a `=>` in it, or starts with `:`.
//!   `Int -> String` finds `showInt`; `: String` finds what makes one;
//!   `Display a => a -> String` finds `display` first.  See [`shape`] for
//!   what counts as a match, and in what order.
//!
//! Among answers equally good, what a line can already name comes first --
//! the `length` somebody means is the one they have -- then the shorter
//! name, then the one in the shorter module.
//!
//! A third reading belongs to the finder and `:prove`: a query starting with
//! `?` asks for a *term* of a type, which [`crate::prove`] searches for.

use idyllic::pipeline::Declaration;
use idyllic_typecheck::DeclKind;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// One thing a program can name.
#[derive(Debug, Clone)]
pub struct Decl {
    /// as a program writes it from outside: `showInt`, `Nat.Z`
    pub name: String,
    /// what it is spelled as at the prompt: the same, but for a
    /// constructor whose type's constructors are in scope bare (`Just`), and
    /// an operator, which is written in parentheses as a name (`(++)`)
    pub spelling: String,
    /// `Prelude`, a dependency's name (`Std`), or the empty string for the
    /// session's own
    pub module: String,
    pub kind: Kind,
    /// its type (a type's or an effect's kind), as written
    pub detail: String,
    /// its type, as a search compares it
    pub shape: Option<shape::Sig>,
    pub doc: Option<String>,
    /// whether the prelude or a dependency declares it, rather than the
    /// session: the session's own come first among equals
    pub prelude: bool,
    /// where it was written: the file, and its line there
    pub location: Option<(String, usize)>,
}

impl Decl {
    /// `Prelude.showInt`.
    pub fn qualified(&self) -> String {
        // (a dependency's names are written in full already)
        if self.module.is_empty() || self.name.starts_with(&format!("{}.", self.module)) {
            self.name.clone()
        } else {
            format!("{}.{}", self.module, self.name)
        }
    }

    /// One line saying what it is: `showInt : (n : [] Int) -> String`.
    pub fn headline(&self) -> String {
        format!("{} : {}", self.name, self.detail)
    }

    /// Whether a dependency declares it: a package's names are written
    /// from outside in full, and are in scope only once a `use` says so.
    pub fn from_dependency(&self) -> bool {
        !self.module.is_empty() && self.module != "Prelude"
    }

    /// For a dependency's name, the module (or type) it is declared in and
    /// its last part: `("Std.Collections.Vector", "len")`.  `None` for the
    /// session's and the prelude's, which are named as they are.
    pub fn home(&self) -> Option<(&str, &str)> {
        if self.from_dependency() { self.name.rsplit_once('.') } else { None }
    }

    /// The name without where it lives: `len` for
    /// `Std.Collections.Vector.len`; the session's and the prelude's as they
    /// are (`Nat.Z`).
    pub fn short(&self) -> &str {
        self.home().map_or(&self.name, |(_, last)| last)
    }

    /// Every declaration a compiled entry knows of, spelled for the prompt:
    /// `bare` says which types' constructors are in scope without their
    /// type's name.
    pub fn all(declarations: &[Declaration], bare: &dyn Fn(&str) -> bool) -> Vec<Decl> {
        declarations
            .iter()
            .filter(|d| !hidden(&d.name))
            .map(|d| {
                let kind = Kind::of(d);
                let spelling = match (kind, d.name.rsplit_once('.')) {
                    (Kind::Constructor, Some((ty, ctor))) if bare(ty) => operator(ctor),
                    _ => operator(&d.name),
                };
                Decl {
                    name: d.name.clone(),
                    spelling,
                    module: match &d.package {
                        Some(p) => p.clone(),
                        None if d.prelude => "Prelude".into(),
                        None => String::new(),
                    },
                    kind,
                    detail: d.shown.clone(),
                    shape: kind.is_value().then(|| shape::Sig::of_core(&d.ty)),
                    doc: d.doc.clone(),
                    prelude: d.prelude || d.package.is_some(),
                    location: (!d.prelude && d.package.is_none()).then(|| (d.file.clone(), d.line)),
                }
            })
            .map(|mut d: Decl| {
                // a library's declaration comes with neither its place nor
                // its comment: Std's are read from its sources
                if d.module == idyllic::stdlib::NAME {
                    if let Some(place) = library::place(&d.name) {
                        d.location = Some((place.file, place.line));
                        d.doc = d.doc.or(place.doc);
                    }
                }
                d
            })
            .collect()
    }
}

/// Whether a name is the compiler's own, and nobody's to write: `__` at
/// its start, or a part starting `#` (a method's default, an instance, a
/// super-interface).  [`Decl::all`] leaves these out.
pub fn hidden(name: &str) -> bool {
    name.starts_with("__") || name.split('.').any(|part| part.starts_with('#'))
}

/// Where `Std`'s declarations are written, and their `--` comments, read
/// from its sources, which the compiler embeds: a dependency's declarations
/// carry neither.
pub mod library {
    use std::collections::HashMap;
    use std::sync::OnceLock;

    /// Where a declaration is written.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Place {
        /// in the repository: `lib/Std/src/Collections/Vector.idl`
        pub file: String,
        /// one-based
        pub line: usize,
        pub doc: Option<String>,
    }

    /// `Std.Collections.Vector.len`'s place, and a constructor's
    /// (`Std.Either.Either.Left`), if Std's sources have it.
    pub fn place(name: &str) -> Option<Place> {
        let rest = name.strip_prefix(idyllic::stdlib::NAME)?.strip_prefix('.')?;
        let (module, word) = rest.rsplit_once('.').unwrap_or(("", rest));
        let index = index();
        if let Some(p) = index.get(&(module.to_string(), word.to_string())) {
            return Some(p.clone());
        }
        // a constructor, under its type
        let (module, ty) = module.rsplit_once('.').unwrap_or(("", module));
        index.get(&(module.to_string(), format!("{ty}.{word}"))).cloned()
    }

    /// Every module's top-level names, found once.
    fn index() -> &'static HashMap<(String, String), Place> {
        static INDEX: OnceLock<HashMap<(String, String), Place>> = OnceLock::new();
        INDEX.get_or_init(|| {
            let mut out = HashMap::new();
            for (module, text) in idyllic::stdlib::MODULES {
                let file = match *module {
                    "" => "lib/Std/src/Lib.idl".to_string(),
                    m => format!("lib/Std/src/{}.idl", m.replace('.', "/")),
                };
                let lines: Vec<&str> = text.lines().collect();
                let line_of = |at: usize| text[..at.min(text.len())].matches('\n').count();
                for d in crate::editor::tree::read(&file, text).declarations {
                    if matches!(d.kind, "use" | "fixity" | "instance") {
                        continue;
                    }
                    let i = line_of(d.span.0);
                    let name = d.name.trim_start_matches('(').trim_end_matches(')').to_string();
                    let mut put = |word: String| {
                        out.entry((module.to_string(), word))
                            .or_insert_with(|| Place { file: file.clone(), line: i + 1, doc: doc_above(&lines, i) });
                    };
                    // a member is under what it is a member of: `type:Either/Left`
                    let parent = d.id.split_once(':').and_then(|(_, path)| path.rsplit_once('/')).map(|(p, _)| p.to_string());
                    match parent {
                        Some(parent) => {
                            put(format!("{parent}.{name}"));
                            // a method and an operation are named at the
                            // module's top level too
                            if matches!(d.kind, "method" | "operation") {
                                put(name);
                            }
                        }
                        None => {
                            // a record's, or a trait's dictionary's,
                            // constructor is named as its type is
                            if matches!(d.kind, "type" | "trait") {
                                put(format!("{name}.{name}"));
                            }
                            put(name);
                        }
                    }
                }
            }
            out
        })
    }

    /// The `--` comment just above line `at` (zero-based), past any
    /// attribute (`@pub`) between them.
    fn doc_above(lines: &[&str], at: usize) -> Option<String> {
        let mut i = at;
        while i > 0 && lines[i - 1].trim_start().starts_with('@') {
            i -= 1;
        }
        let mut doc = Vec::new();
        while i > 0 {
            let Some(c) = lines[i - 1].trim_start().strip_prefix("--") else { break };
            if c.starts_with('-') {
                break;
            }
            doc.push(c.strip_prefix(' ').unwrap_or(c));
            i -= 1;
        }
        doc.reverse();
        (!doc.is_empty()).then(|| doc.join("\n"))
    }
}

/// Whether the constructors of the type `ty` are in scope without its name,
/// after the declarations `source`: the prelude's `List`, `Maybe` and
/// `Result` are, and so is a type `use`d.
pub fn bare(source: &str, ty: &str) -> bool {
    matches!(ty, "List" | "Maybe" | "Result") || source.lines().any(|l| l.trim_start().starts_with(&format!("use {ty}.")))
}

/// A name, as an expression writes it: an operator in parentheses.
fn operator(name: &str) -> String {
    let last = name.rsplit('.').next().unwrap_or(name);
    if last.chars().next().is_some_and(|c| !c.is_alphanumeric() && c != '_') {
        format!("({last})")
    } else {
        name.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Function,
    Value,
    Constructor,
    Operation,
    /// a data type
    Type,
    Effect,
    /// a definition that is a type or an effect row: `Eff`
    Alias,
}

impl Kind {
    fn of(d: &Declaration) -> Kind {
        use idyllic_typecheck::core::Core;
        match d.kind {
            DeclKind::Constructor => Kind::Constructor,
            DeclKind::Operation => Kind::Operation,
            DeclKind::Type => Kind::Type,
            DeclKind::Effect => Kind::Effect,
            DeclKind::Value => {
                // what a definition's type ends in says what it is
                let mut ty = &*d.ty;
                while let Core::Pi { cod, .. } = ty {
                    ty = cod;
                }
                let is_type = matches!(ty, Core::Type(_)) || d.shown.ends_with("Effect") || d.shown.ends_with("Effect []");
                match &*d.ty {
                    _ if is_type => Kind::Alias,
                    Core::Pi { .. } => Kind::Function,
                    _ => Kind::Value,
                }
            }
        }
    }

    /// Something with a type of its own, that a program can use as a value.
    pub fn is_value(self) -> bool {
        matches!(self, Kind::Function | Kind::Value | Kind::Constructor | Kind::Operation)
    }

    /// A word for it, short enough for a column.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Function => "fun",
            Kind::Value => "val",
            Kind::Constructor => "ctor",
            Kind::Operation => "op",
            Kind::Type => "data",
            Kind::Effect => "effect",
            Kind::Alias => "type",
        }
    }
}

/// What somebody typed, read as a name or as a type.
#[derive(Debug, Clone)]
pub enum Query {
    /// Nothing typed yet: everything, in order.
    Empty,
    Name(String),
    Type(shape::Sig),
}

impl Query {
    /// A type when it looks like one -- an arrow, a `=>`, or a leading `:` to
    /// say so outright -- and a name otherwise.  A bare `Maybe` is a name: that is
    /// how most people would look for the type; `: Maybe a` asks for what
    /// makes one.
    pub fn parse(text: &str) -> Query {
        let t = text.trim();
        if t.is_empty() {
            return Query::Empty;
        }
        if let Some(rest) = t.strip_prefix(':') {
            return if rest.trim().is_empty() { Query::Empty } else { Query::Type(shape::parse(rest)) };
        }
        if t.contains("->") || t.contains("=>") {
            return Query::Type(shape::parse(t));
        }
        Query::Name(t.to_string())
    }

    pub fn is_type(&self) -> bool {
        matches!(self, Query::Type(_))
    }
}

/// One answer: which declaration, and how good an answer it is -- higher is
/// better, whichever way the query was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub decl: usize,
    pub score: i64,
}

/// Every declaration a search can find.
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub decls: Vec<Decl>,
}

impl Index {
    pub fn new(decls: Vec<Decl>) -> Index {
        Index { decls }
    }

    pub fn len(&self) -> usize {
        self.decls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }

    /// The best `limit` answers to `text`, best first.  Among equals, the
    /// session's and the prelude's -- what a line names with no `use` --
    /// come before a dependency's.
    pub fn search(&self, text: &str, limit: usize) -> Vec<Hit> {
        self.search_with(&Query::parse(text), limit, &|_, d| !d.from_dependency())
    }

    /// The same, with the caller saying what should win a tie: the REPL
    /// knows what is in scope, where the index knows only where a
    /// declaration comes from.
    pub fn search_with(&self, query: &Query, limit: usize, prefer: &dyn Fn(usize, &Decl) -> bool) -> Vec<Hit> {
        let mut hits = match query {
            Query::Empty => self.decls.iter().enumerate().map(|(i, _)| Hit { decl: i, score: 0 }).collect(),
            Query::Name(text) => self.by_name(text),
            Query::Type(sig) => self.by_type(sig),
        };
        let module_len = |d: &Decl| d.home().map_or(0, |(m, _)| m.len());
        hits.sort_by(|a, b| {
            let (x, y) = (&self.decls[a.decl], &self.decls[b.decl]);
            b.score
                .cmp(&a.score)
                .then(prefer(b.decl, y).cmp(&prefer(a.decl, x)))
                // the session's own before the prelude's
                .then(x.prelude.cmp(&y.prelude))
                // among equals, the shorter name is the likelier one -- the
                // `map` somebody wanted rather than `mapAccumL` -- and the
                // one in the shorter module
                .then(x.short().len().cmp(&y.short().len()))
                .then(module_len(x).cmp(&module_len(y)))
                .then(x.name.cmp(&y.name))
        });
        hits.truncate(limit);
        hits
    }

    /// Fuzzy, against the name -- or against the whole path, once the query
    /// has a `.` or a space in it and so says something about the module.
    fn by_name(&self, text: &str) -> Vec<Hit> {
        let pattern = Pattern::parse(text, CaseMatching::Smart, Normalization::Smart);
        let qualified = text.contains('.') || text.trim().contains(' ');
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut buf = Vec::new();
        let wanted = text.trim();
        self.decls
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let whole = d.qualified();
                // unqualified, a name is matched by its last part: `len` is
                // as much `FileMeta.len` as it is `Vector.len`'s
                let hay = if qualified { whole.as_str() } else { d.name.rsplit('.').next().unwrap_or(&d.name) };
                let score = pattern.score(Utf32Str::new(hay, &mut buf), &mut matcher)?;
                // the name itself, exactly, above anything that merely
                // contains it; and exactly as typed above exactly but for
                // case, so that `map` is the function before it is the type
                let bonus = if qualified {
                    // a whole path typed out is still the one meant
                    if whole == wanted || d.name == wanted { 1 << 20 } else { 0 }
                } else if hay == wanted {
                    1 << 20
                } else if hay.eq_ignore_ascii_case(wanted) {
                    1 << 19
                } else {
                    0
                };
                Some(Hit { decl: i, score: score as i64 + bonus })
            })
            .collect()
    }

    fn by_type(&self, sig: &shape::Sig) -> Vec<Hit> {
        self.decls
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let cost = shape::cost(sig, d.shape.as_ref()?)?;
                Some(Hit { decl: i, score: -(cost as i64) })
            })
            .collect()
    }
}

pub mod shape {
    //! **Types as a search sees them**, and what it means for one to match
    //! another.
    //!
    //! The checker's types carry what checking needs: grades, effect rows,
    //! dependency, implicit binders.  A search needs less.  A signature is
    //! flattened into a [`Sig`] -- the interfaces it asks for, its explicit
    //! arguments in order, and its result -- over a small [`Ty`]: an implicit
    //! binder (`{a : Type} ->`) makes a type variable, an auto binder
    //! (`{auto d : Display a}`, `Display a =>`) names an interface it asks
    //! for, a grade (`(n : [] Int)`, `a [2]`) is left out, and so is an
    //! effect (`! Console`).  A term in a type (`Vec 3 a`) is
    //! compared as a type is: a number is a name, a constructor applied is
    //! a name applied.
    //!
    //! # Matching the way Hoogle does
    //!
    //! A match is a unification of the query with the declaration, their
    //! variables kept apart, under every way of pairing the query's arguments
    //! with the declaration's -- and a match is then *priced*, cheapest
    //! first:
    //!
    //! | what happened                                             | cost |
    //! | --------------------------------------------------------- | ---- |
    //! | the same type, up to naming its variables                 |    0 |
    //! | the arguments came in another order                       |    1 |
    //! | a variable of the declaration had to be a particular type |    1 |
    //! | the declaration takes an argument the query did not give  |    2 |
    //! | the declaration forces two of the query's variables equal |    2 |
    //! | a variable of the query had to be a particular type       |    3 |
    //! | the declaration's result is only a variable               |    3 |
    //!
    //! The result has to unify or there is no match at all.  Everything else
    //! is a price, which is what lets a search half typed still show
    //! something useful.  Two more prices round it out:
    //!
    //! - A query is typed from the left, and until it is finished its last
    //!   type is as likely the next argument as the result: `(a -> b) ->
    //!   List a` is on its way to `map`'s.  So it is also read that way, every
    //!   type an argument and the result not said yet, for one more.
    //! - An interface the query names (`Display a =>`) that the declaration
    //!   does not ask for costs 2; one the declaration asks for that the
    //!   query does not name costs 1, and nothing if the query names none,
    //!   since most people do not think of interfaces when they search.

    use idyllic_ast::Icit;
    use idyllic_typecheck::core::Core;
    use std::collections::HashMap;

    /// A type, as simple as matching can make do with.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub enum Ty {
        /// A type variable, numbered within its signature.
        Var(u32),
        /// A named type applied to its arguments: `Int`, `List a`, `()`.
        Con(String, Vec<Ty>),
        /// A function taken or returned as a value, its arguments flattened
        /// as a [`Sig`]'s are.
        Fun(Vec<Ty>, Box<Ty>),
        /// Anything at all: `_` in a query, the part of a query not typed
        /// yet, or something the checker could not say.
        Any,
    }

    /// A signature flattened for comparison.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Sig {
        /// the interfaces its auto binders ask for, by name: `Display` for
        /// `{auto d : Display a}` or `Display a =>`
        pub context: Vec<String>,
        pub args: Vec<Ty>,
        pub result: Ty,
    }

    impl Default for Ty {
        fn default() -> Ty {
            Ty::Any
        }
    }

    impl Sig {
        /// A declaration's type, as a search compares it.
        pub fn of_core(ty: &Core) -> Sig {
            let mut vars = Vec::new();
            let mut next = 0;
            let mut context = Vec::new();
            let (args, result) = match flatten(ty, &mut vars, &mut next, &mut context) {
                Ty::Fun(args, result) => (args, *result),
                result => (Vec::new(), result),
            };
            context.sort();
            context.dedup();
            Sig { context, args, result }
        }

        /// The signature as a type: a function of its arguments, if it has
        /// any.
        pub fn as_ty(&self) -> Ty {
            if self.args.is_empty() { self.result.clone() } else { Ty::Fun(self.args.clone(), Box::new(self.result.clone())) }
        }
    }

    /// A type, its binders' variables in `vars` (innermost last), numbering
    /// new ones from `next`; what its auto binders ask for goes in
    /// `context`.
    fn flatten(ty: &Core, vars: &mut Vec<Ty>, next: &mut u32, context: &mut Vec<String>) -> Ty {
        match ty {
            Core::Pi { icit, dom, cod, .. } => {
                let dom_ty = flatten(dom, vars, next, context);
                if *icit == Icit::Auto {
                    if let Ty::Con(name, _) = &dom_ty {
                        context.push(name.clone());
                    }
                }
                // whatever the binder is, a use of it in what follows is a
                // variable
                vars.push(Ty::Var(*next));
                *next += 1;
                let rest = flatten(cod, vars, next, context);
                vars.pop();
                if *icit != Icit::Explicit {
                    return rest;
                }
                match rest {
                    Ty::Fun(mut args, result) => {
                        args.insert(0, dom_ty);
                        Ty::Fun(args, result)
                    }
                    result => Ty::Fun(vec![dom_ty], Box::new(result)),
                }
            }
            Core::Comp(t, _) | Core::BoxTy(_, t) | Core::Runtime(_, t) => flatten(t, vars, next, context),
            Core::Type(_) => Ty::Con("Type".into(), Vec::new()),
            Core::LitTy(b) => Ty::Con(Core::LitTy(*b).to_string(), Vec::new()),
            Core::Lit(l) => Ty::Con(l.to_string(), Vec::new()),
            Core::Var(i, name) => match vars.len().checked_sub(i + 1) {
                Some(at) => vars[at].clone(),
                None => Ty::Con(spelling(name), Vec::new()),
            },
            Core::Opaque(_, name) => Ty::Con(spelling(name), Vec::new()),
            Core::App(..) => {
                let mut head = ty;
                let mut args = Vec::new();
                while let Core::App(f, a) = head {
                    args.push(flatten(a, vars, next, context));
                    head = f;
                }
                args.reverse();
                match flatten(head, vars, next, context) {
                    Ty::Con(name, mut already) => {
                        already.extend(args);
                        Ty::Con(name, already)
                    }
                    _ => Ty::Any,
                }
            }
            _ => Ty::Any,
        }
    }

    /// `Nat.Z` is `Z`, and `Math.Vec` is `Vec`: a search matches spellings.
    fn spelling(name: &str) -> String {
        name.rsplit('.').next().unwrap_or(name).to_string()
    }

    // --- a query, as somebody types it ------------------------------------

    /// Read a type the way it is written in a signature, and forgive
    /// whatever has not been typed yet: `List a -> ` is a function from
    /// `List a` to anything, and `Maybe` with nothing after it is `Maybe` of
    /// anything.  Implicit binders (`{a : Type} ->`), named ones (`(n : Int)
    /// ->`) and grades (`[] Int`, `a [2]`) are read and left out; an
    /// effect's `!` is where comparing stops.  An auto binder (`{auto d :
    /// Display a} ->`, `Display a =>`, or several, `(Display a, Debug a) =>`)
    /// names an interface the query asks for.
    pub fn parse(query: &str) -> Sig {
        let mut p = Parser { tokens: lex(query), at: 0, vars: HashMap::new(), context: Vec::new() };
        let (args, result) = match p.arrow() {
            Ty::Fun(args, result) => (args, *result),
            result => (Vec::new(), result),
        };
        let mut context = p.context;
        context.sort();
        context.dedup();
        Sig { context, args, result }
    }

    /// What a tuple's type is, in the prelude.
    const PAIR: &str = "Pair";

    #[derive(Debug, Clone, PartialEq)]
    enum Tok {
        Arrow,
        /// `=>`, after what an auto binder asks for
        FatArrow,
        Open,
        Close,
        OpenGrade,
        CloseGrade,
        OpenBrace,
        CloseBrace,
        Colon,
        Comma,
        Bang,
        Upper(String),
        Lower(String),
        Number(String),
        Hole,
    }

    fn lex(s: &str) -> Vec<Tok> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            match c {
                c if c.is_whitespace() => i += 1,
                '-' if chars.get(i + 1) == Some(&'>') => {
                    out.push(Tok::Arrow);
                    i += 2;
                }
                '=' if chars.get(i + 1) == Some(&'>') => {
                    out.push(Tok::FatArrow);
                    i += 2;
                }
                '(' | ')' | '[' | ']' | '{' | '}' | ':' | ',' | '!' => {
                    out.push(match c {
                        '(' => Tok::Open,
                        ')' => Tok::Close,
                        '[' => Tok::OpenGrade,
                        ']' => Tok::CloseGrade,
                        '{' => Tok::OpenBrace,
                        '}' => Tok::CloseBrace,
                        ':' => Tok::Colon,
                        ',' => Tok::Comma,
                        _ => Tok::Bang,
                    });
                    i += 1;
                }
                c if c.is_alphanumeric() || c == '_' => {
                    let start = i;
                    while i < chars.len()
                        && (chars[i].is_alphanumeric()
                            || chars[i] == '_'
                            || chars[i] == '\''
                            || (chars[i] == '.' && chars.get(i + 1).is_some_and(|c| c.is_alphabetic())))
                    {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    let last = word.rsplit('.').next().unwrap_or(&word).to_string();
                    out.push(if last == "_" {
                        Tok::Hole
                    } else if last.starts_with(|c: char| c.is_ascii_digit()) {
                        Tok::Number(last)
                    } else if last.starts_with(|c: char| c.is_uppercase()) {
                        Tok::Upper(last)
                    } else {
                        Tok::Lower(last)
                    });
                }
                // anything else is not something a type is written with;
                // skipping it is kinder than refusing the whole query
                _ => i += 1,
            }
        }
        out
    }

    struct Parser {
        tokens: Vec<Tok>,
        at: usize,
        /// each variable's number, in the order the query first mentions it
        vars: HashMap<String, u32>,
        /// the interfaces its auto binders ask for
        context: Vec<String>,
    }

    impl Parser {
        fn peek(&self) -> Option<&Tok> {
            self.tokens.get(self.at)
        }

        fn eat(&mut self, t: &Tok) -> bool {
            if self.peek() == Some(t) {
                self.at += 1;
                true
            } else {
                false
            }
        }

        fn var(&mut self, name: String) -> Ty {
            let next = self.vars.len() as u32;
            Ty::Var(*self.vars.entry(name).or_insert(next))
        }

        /// A type, arrows and all: right-associative, and flattened as it
        /// goes.
        fn arrow(&mut self) -> Ty {
            // `{a : Type} ->`: a variable, and nothing to pass; `{auto d :
            // Display a} ->`: an interface asked for
            if self.eat(&Tok::OpenBrace) {
                if self.peek() == Some(&Tok::Lower("auto".into())) {
                    self.at += 1;
                    if matches!(self.peek(), Some(Tok::Lower(_) | Tok::Hole)) && self.tokens.get(self.at + 1) == Some(&Tok::Colon) {
                        self.at += 2;
                    }
                    if let Ty::Con(name, _) = self.app() {
                        self.context.push(name);
                    }
                }
                while !matches!(self.peek(), None | Some(Tok::CloseBrace)) {
                    self.at += 1;
                }
                self.eat(&Tok::CloseBrace);
                self.eat(&Tok::Arrow);
                return self.arrow();
            }
            let first = self.binder().unwrap_or_else(|| self.app());
            // `Display a =>`: the same, unnamed
            if self.eat(&Tok::FatArrow) {
                self.asked_for(first);
                return if self.starts_type() { self.arrow() } else { Ty::Any };
            }
            if !self.eat(&Tok::Arrow) {
                return first;
            }
            // nothing after the arrow yet is a result not typed yet
            let rest = if self.starts_type() { self.arrow() } else { Ty::Any };
            match rest {
                Ty::Fun(mut args, result) => {
                    args.insert(0, first);
                    Ty::Fun(args, result)
                }
                result => Ty::Fun(vec![first], Box::new(result)),
            }
        }

        /// The interface before a `=>`, or each of a list of them.
        fn asked_for(&mut self, t: Ty) {
            match t {
                Ty::Con(name, args) if name == PAIR => args.into_iter().for_each(|a| self.asked_for(a)),
                Ty::Con(name, _) => self.context.push(name),
                _ => {}
            }
        }

        /// `(x : [g] T)`, a named binder: its type.
        fn binder(&mut self) -> Option<Ty> {
            if !(self.peek() == Some(&Tok::Open)
                && matches!(self.tokens.get(self.at + 1), Some(Tok::Lower(_) | Tok::Hole))
                && self.tokens.get(self.at + 2) == Some(&Tok::Colon))
            {
                return None;
            }
            self.at += 3;
            self.grade();
            let ty = self.arrow();
            self.eat(&Tok::Close);
            Some(ty)
        }

        /// A grade, `[..]`, left out.
        fn grade(&mut self) {
            if self.eat(&Tok::OpenGrade) {
                while !matches!(self.peek(), None | Some(Tok::CloseGrade)) {
                    self.at += 1;
                }
                self.eat(&Tok::CloseGrade);
            }
        }

        fn starts_type(&self) -> bool {
            matches!(self.peek(), Some(Tok::OpenBrace)) || self.starts_atom()
        }

        fn starts_atom(&self) -> bool {
            matches!(self.peek(), Some(Tok::Upper(_) | Tok::Lower(_) | Tok::Number(_) | Tok::Hole | Tok::Open))
        }

        /// `Maybe a`, or anything else an atom starts; a grade after it is
        /// left out.
        fn app(&mut self) -> Ty {
            if !self.starts_atom() {
                return Ty::Any;
            }
            let head = self.atom();
            let mut args = Vec::new();
            loop {
                if self.peek() == Some(&Tok::OpenGrade) {
                    self.grade();
                } else if self.starts_atom() {
                    args.push(self.atom());
                } else {
                    break;
                }
            }
            match head {
                Ty::Con(name, mut already) if already.is_empty() => {
                    already.append(&mut args);
                    Ty::Con(name, already)
                }
                // a variable applied to something is more than this search
                // compares: it matches anything
                _ if !args.is_empty() => Ty::Any,
                head => head,
            }
        }

        fn atom(&mut self) -> Ty {
            let Some(t) = self.peek().cloned() else { return Ty::Any };
            self.at += 1;
            match t {
                Tok::Upper(name) | Tok::Number(name) => Ty::Con(name, Vec::new()),
                Tok::Lower(name) => self.var(name),
                Tok::Hole => Ty::Any,
                Tok::Open => {
                    if self.eat(&Tok::Close) {
                        return Ty::Con("()".into(), Vec::new());
                    }
                    // `(a, b, c)` is `(a, (b, c))`
                    let mut items = vec![self.arrow()];
                    while self.eat(&Tok::Comma) {
                        items.push(self.arrow());
                    }
                    self.eat(&Tok::Close);
                    let last = items.pop().unwrap_or(Ty::Any);
                    items.into_iter().rev().fold(last, |rest, a| Ty::Con(PAIR.into(), vec![a, rest]))
                }
                // punctuation where a type should be: `!` starts an effect,
                // which is the end of what is compared; anything else is a
                // slip
                _ => {
                    self.at = self.tokens.len();
                    Ty::Any
                }
            }
        }
    }

    // --- matching ----------------------------------------------------------

    /// Where a declaration's variables are numbered from while it is
    /// matched, so that they and the query's are never the same variable by
    /// accident.
    pub const DECL: u32 = 1 << 24;

    /// What it costs to read `decl` as an answer to `query`: `None` if it is
    /// not one, and the cheaper the better otherwise.  See the module docs
    /// for the prices.
    pub fn cost(query: &Sig, decl: &Sig) -> Option<u32> {
        let whole = cost_as_written(query, decl);
        // a signature is typed from the left, and until it is finished its
        // last type is as likely the next argument as the result: read it
        // that way too, at a small price, so that what has exactly the
        // signature typed still comes first
        let unfinished = (!query.args.is_empty() && !matches!(query.result, Ty::Any)).then(|| {
            let mut args = query.args.clone();
            args.push(query.result.clone());
            Sig { context: query.context.clone(), args, result: Ty::Any }
        });
        let started = unfinished.and_then(|q| cost_as_written(&q, decl)).map(|c| c + 1);
        match (whole, started) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// [`cost`], of the query as it is written: its last type the result.
    fn cost_as_written(query: &Sig, decl: &Sig) -> Option<u32> {
        let m = query.args.len();
        let n = decl.args.len();
        // more arguments than the declaration takes, it cannot be given
        if m > n {
            return None;
        }
        let result = rename(&decl.result, DECL);
        let args: Vec<Ty> = decl.args.iter().map(|a| rename(a, DECL)).collect();

        // the result is what cannot be negotiated, and trying it first rules
        // out nearly every declaration before any argument is looked at
        let mut base = Subst::default();
        if !base.unify(&query.result, &result) {
            return None;
        }

        let mut best: Option<u32> = None;
        for pick in pairings(m, n) {
            let mut s = base.clone();
            if !query.args.iter().zip(&pick).all(|(q, &j)| s.unify(q, &args[j])) {
                continue;
            }
            let mut c = s.price(query, decl);
            // a declaration taking more than was asked still answers, a
            // little less well
            let extra = (n - m) as u32;
            c += extra * if m == 0 { 1 } else { 2 };
            if pick.windows(2).any(|w| w[0] > w[1]) {
                c += 1;
            }
            best = Some(best.map_or(c, |b| b.min(c)));
            if best == Some(0) {
                break;
            }
        }
        best.map(|c| c + context_cost(query, decl) + anything_cost(query, decl))
    }

    /// An interface the query names that the declaration does not ask for
    /// is a small mismatch; one the declaration asks for that the query
    /// does not name is a smaller one, and nothing at all if the query names
    /// none.
    fn context_cost(query: &Sig, decl: &Sig) -> u32 {
        if query.context.is_empty() {
            return 0;
        }
        let missing = query.context.iter().filter(|c| !decl.context.contains(c)).count();
        let extra = decl.context.iter().filter(|c| !query.context.contains(c)).count();
        (2 * missing + extra) as u32
    }

    /// A declaration whose result is a bare type variable produces whatever
    /// the query asks for, and so answers every query anybody types.  It is
    /// rarely what they meant.
    fn anything_cost(query: &Sig, decl: &Sig) -> u32 {
        let asked_for_something = !matches!(query.result, Ty::Var(_) | Ty::Any);
        if asked_for_something && matches!(decl.result, Ty::Var(_)) { 3 } else { 0 }
    }

    /// Every way of giving `m` query arguments to `n` declaration arguments,
    /// one each: all of them while there are few, and past that only the
    /// ones that keep the query's order.
    fn pairings(m: usize, n: usize) -> Vec<Vec<usize>> {
        fn go(m: usize, n: usize, every: bool, current: &mut Vec<usize>, used: &mut Vec<bool>, out: &mut Vec<Vec<usize>>) {
            if current.len() == m {
                out.push(current.clone());
                return;
            }
            let from = if every { 0 } else { current.last().map_or(0, |&j| j + 1) };
            for j in from..n {
                if used[j] {
                    continue;
                }
                used[j] = true;
                current.push(j);
                go(m, n, every, current, used, out);
                current.pop();
                used[j] = false;
            }
        }
        let mut out = Vec::new();
        let every = (n - m + 1..=n).product::<usize>().max(1) <= 120;
        go(m, n, every, &mut Vec::with_capacity(m), &mut vec![false; n], &mut out);
        out
    }

    /// A type, its variables moved clear of others by `by`.
    pub fn rename(t: &Ty, by: u32) -> Ty {
        match t {
            Ty::Var(v) => Ty::Var(by + v),
            Ty::Con(n, args) => Ty::Con(n.clone(), args.iter().map(|a| rename(a, by)).collect()),
            Ty::Fun(args, r) => Ty::Fun(args.iter().map(|a| rename(a, by)).collect(), Box::new(rename(r, by))),
            Ty::Any => Ty::Any,
        }
    }

    /// A unifier.  With `rigid`, the variables below [`DECL`] (the query's)
    /// stand for one particular type each, unknown: they equal themselves,
    /// and a declaration's variable may become one, but nothing else may.
    /// That is what proof search needs; a search for a declaration lets the
    /// query's variables be particular types, at a price.
    #[derive(Clone, Default)]
    pub struct Subst {
        map: HashMap<u32, Ty>,
        pub rigid: bool,
    }

    impl Subst {
        pub fn rigid() -> Subst {
            Subst { map: HashMap::new(), rigid: true }
        }

        fn walk(&self, t: &Ty) -> Ty {
            let mut t = t.clone();
            while let Ty::Var(v) = t {
                match self.map.get(&v) {
                    Some(next) => t = next.clone(),
                    None => break,
                }
            }
            t
        }

        /// `t`, with what its variables have become.
        pub fn resolve(&self, t: &Ty) -> Ty {
            match self.walk(t) {
                Ty::Con(n, args) => Ty::Con(n, args.iter().map(|a| self.resolve(a)).collect()),
                Ty::Fun(args, r) => Ty::Fun(args.iter().map(|a| self.resolve(a)).collect(), Box::new(self.resolve(&r))),
                other => other,
            }
        }

        fn occurs(&self, v: u32, t: &Ty) -> bool {
            match self.walk(t) {
                Ty::Var(w) => w == v,
                Ty::Con(_, args) => args.iter().any(|a| self.occurs(v, a)),
                Ty::Fun(args, r) => args.iter().any(|a| self.occurs(v, a)) || self.occurs(v, &r),
                Ty::Any => false,
            }
        }

        fn flexible(&self, v: u32) -> bool {
            !self.rigid || v >= DECL
        }

        pub fn unify(&mut self, a: &Ty, b: &Ty) -> bool {
            let (a, b) = (self.walk(a), self.walk(b));
            match (&a, &b) {
                (Ty::Any, _) | (_, Ty::Any) => true,
                (Ty::Var(x), Ty::Var(y)) if x == y => true,
                (Ty::Var(x), t) | (t, Ty::Var(x)) if self.flexible(*x) => {
                    if self.occurs(*x, t) {
                        return false;
                    }
                    self.map.insert(*x, t.clone());
                    true
                }
                (Ty::Var(_), _) | (_, Ty::Var(_)) => false,
                (Ty::Con(n1, a1), Ty::Con(n2, a2)) => {
                    n1 == n2 && a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| self.unify(x, y))
                }
                (Ty::Fun(p1, r1), Ty::Fun(p2, r2)) => {
                    p1.len() == p2.len() && p1.iter().zip(p2).all(|(x, y)| self.unify(x, y)) && self.unify(r1, r2)
                }
                _ => false,
            }
        }

        /// What the variables had to become for the match to hold.  See the
        /// module docs for why each costs what it does.
        fn price(&self, query: &Sig, decl: &Sig) -> u32 {
            let mut qvars = Vec::new();
            for t in query.args.iter().chain(std::iter::once(&query.result)) {
                vars(t, &mut qvars);
            }
            let mut dvars = Vec::new();
            for t in decl.args.iter().chain(std::iter::once(&decl.result)) {
                vars(&rename(t, DECL), &mut dvars);
            }
            qvars.sort_unstable();
            qvars.dedup();
            dvars.sort_unstable();
            dvars.dedup();
            let mut cost = 0;
            // which variable each ended up as, for the ones that stayed
            // variables
            let mut classes: HashMap<u32, (u32, u32)> = HashMap::new();
            for &v in &qvars {
                match self.resolve(&Ty::Var(v)) {
                    Ty::Var(root) => classes.entry(root).or_default().0 += 1,
                    Ty::Any => {}
                    _ => cost += 3,
                }
            }
            for &v in &dvars {
                match self.resolve(&Ty::Var(v)) {
                    Ty::Var(root) => classes.entry(root).or_default().1 += 1,
                    Ty::Any => {}
                    _ => cost += 1,
                }
            }
            for (q, d) in classes.values() {
                cost += 2 * q.saturating_sub(1);
                cost += d.saturating_sub(1);
            }
            cost
        }
    }

    fn vars(t: &Ty, out: &mut Vec<u32>) {
        match t {
            Ty::Var(v) => out.push(*v),
            Ty::Con(_, args) => args.iter().for_each(|a| vars(a, out)),
            Ty::Fun(args, r) => {
                args.iter().for_each(|a| vars(a, out));
                vars(r, out);
            }
            Ty::Any => {}
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sig(s: &str) -> Sig {
            parse(s)
        }

        #[test]
        fn a_query_is_read_as_a_signature_is_written() {
            let s = sig("{a : Type} -> (n : [] Int) -> List a [2] -> (a -> b) -> Maybe b ! Console");
            assert_eq!(
                s.args,
                vec![
                    Ty::Con("Int".into(), vec![]),
                    Ty::Con("List".into(), vec![Ty::Var(0)]),
                    Ty::Fun(vec![Ty::Var(0)], Box::new(Ty::Var(1))),
                ]
            );
            assert_eq!(s.result, Ty::Con("Maybe".into(), vec![Ty::Var(1)]));
        }

        #[test]
        fn what_is_not_typed_yet_is_anything() {
            let s = sig("List a -> ");
            assert_eq!(s.args.len(), 1);
            assert_eq!(s.result, Ty::Any);
            assert_eq!(sig("Maybe").result, Ty::Con("Maybe".into(), vec![]));
            assert_eq!(sig("()").result, Ty::Con("()".into(), vec![]));
            assert_eq!(sig("Nat.Nat").result, Ty::Con("Nat".into(), vec![]));
        }

        #[test]
        fn the_same_type_under_other_names_costs_nothing() {
            assert_eq!(cost(&sig("List a -> Int"), &sig("List b -> Int")), Some(0));
            assert_eq!(cost(&sig("(a -> b) -> List a -> List b"), &sig("(x -> y) -> List x -> List y")), Some(0));
        }

        #[test]
        fn a_different_result_is_no_match() {
            assert_eq!(cost(&sig("List a -> Int"), &sig("List a -> String")), None);
            assert_eq!(cost(&sig("a -> b -> c"), &sig("a -> c")), None, "more arguments than it takes");
        }

        #[test]
        fn arguments_in_another_order_still_match() {
            let take = sig("Int -> List a -> List a");
            assert_eq!(cost(&sig("List a -> Int -> List a"), &take), Some(1));
            assert_eq!(cost(&sig("Int -> List a -> List a"), &take), Some(0));
        }

        #[test]
        fn more_general_is_better_than_less() {
            let general = cost(&sig("List Int -> Int"), &sig("List a -> Int")).unwrap();
            let specific = cost(&sig("List a -> Int"), &sig("List Int -> Int")).unwrap();
            assert!(general < specific, "{general} < {specific}");
        }

        #[test]
        fn an_auto_binder_names_an_interface_asked_for() {
            assert_eq!(sig("Display a => a -> String").context, vec!["Display".to_string()]);
            let s = sig("{a : Type} -> {auto d : Debug a} -> Display a => a -> String");
            assert_eq!(s.context, vec!["Debug".to_string(), "Display".to_string()]);
            assert_eq!(s.args, vec![Ty::Var(0)]);
            assert_eq!(s.result, Ty::Con("String".into(), vec![]));
            // nothing after the `=>` yet is anything
            assert_eq!(sig("Display a =>").result, Ty::Any);
        }

        #[test]
        fn a_list_of_interfaces_asks_for_each() {
            let both = vec!["Debug".to_string(), "Display".to_string()];
            let s = sig("{a : Type} -> (Display a, Debug a) => a -> String");
            assert_eq!(s, sig("{a : Type} -> Display a => Debug a => a -> String"));
            assert_eq!(s.context, both);
            assert_eq!(sig("((Display a, Debug a), Eq (a, b)) => a").context, ["Debug", "Display", "Eq"]);
            // one in parentheses, and a list not typed to its end
            assert_eq!(sig("(Display a) => a -> String"), sig("Display a => a -> String"));
            assert_eq!(sig("(Display a, Debug a) =>").context, both);
        }

        #[test]
        fn a_tuple_is_the_pair_it_is() {
            let int = || Ty::Con("Int".into(), vec![]);
            let pair = |a, b| Ty::Con("Pair".into(), vec![a, b]);
            assert_eq!(sig("(Int, Int) -> Int").args, vec![pair(int(), int())]);
            assert_eq!(sig("Int -> (Int, Int, Int)").result, pair(int(), pair(int(), int())));
        }

        #[test]
        fn the_interfaces_asked_for_are_priced() {
            let display = sig("Display a => a -> String");
            let debug = sig("Debug a => a -> String");
            let plain = sig("a -> String");
            let q = sig("Display a => a -> String");
            assert_eq!(cost(&q, &display), Some(0));
            assert!(cost(&q, &display) < cost(&q, &debug), "the one asked for first");
            assert!(cost(&q, &plain) < cost(&q, &debug), "missing one costs more than none");
            // a query that names none does not mind
            assert_eq!(cost(&sig("a -> String"), &display), Some(0));
        }

        #[test]
        fn a_query_half_typed_is_read_as_unfinished_too() {
            let map = sig("(a -> b) -> List a -> List b");
            // `List a` is the next argument, not the result
            assert_eq!(cost(&sig("(a -> b) -> List a"), &map), Some(1));
            // and what has exactly what was typed still comes first
            let exact = sig("(a -> b) -> List a");
            assert!(cost(&sig("(a -> b) -> List a"), &exact) < cost(&sig("(a -> b) -> List a"), &map));
            // a lone result is never read as an argument
            assert_eq!(cost(&sig("List a"), &sig("List a -> Int")), None);
        }

        #[test]
        fn a_rigid_variable_is_one_type() {
            let mut s = Subst::rigid();
            assert!(!s.unify(&Ty::Var(0), &Ty::Con("Int".into(), vec![])));
            assert!(s.unify(&Ty::Var(DECL), &Ty::Var(0)));
            assert!(!s.unify(&Ty::Var(DECL), &Ty::Con("Int".into(), vec![])));
        }
    }
}

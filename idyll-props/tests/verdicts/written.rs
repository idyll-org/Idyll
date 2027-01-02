//! A program written so that a piece of it can be put elsewhere: its blocks
//! in braces, as the layout reads them, and each thing it declares on one
//! line. No indentation is left to go wrong when something is put around an
//! expression, and it is the same program: its syntax is compared.

use idyll_props::read;
use idyllic_ast::{Ctor, Decl, Icit, Ident, LDecl, LTerm, Pat, Program, Rhs, Term};
use idyllic_lexer::token::Token;
use idyllic_span::{LineIndex, Span};

/// A program in braces, read.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub program: Program,
}

/// One thing declared, or several lines that are to stay together: a
/// signature and its equations. Its lines, each with its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub span: Span,
    /// what it defines, if that is a function or a value
    pub defines: Option<String>,
    pub is: Is,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Use,
    /// a signature and its equations
    Signed,
    /// equations with no signature
    Unsigned,
    /// data, an effect, a trait, an instance and so on
    Other,
    /// a module inside this one
    Module,
    /// the expression the program is
    Body,
}

/// Where an expression stands that something can be put around.
#[derive(Clone, Debug)]
pub struct Spot {
    pub span: Span,
    /// what it is wanted as, where that is known
    pub at: Option<At>,
    /// whether it is all there is to the right of an equation's `=`
    pub whole: bool,
}

/// What an expression is wanted as, as its definition's signature says it.
#[derive(Clone, Debug)]
pub struct At {
    pub ty: String,
    /// the effects it may have
    pub row: Option<String>,
}

type Each<'a> = &'a mut dyn FnMut(&LTerm, Option<&At>, bool);

impl Written {
    /// `src` in braces; `None` if it does not parse, or would be another
    /// program so written.
    pub fn new(src: &str) -> Option<Written> {
        let text = in_braces(src)?;
        if read::syntax(src)? != read::syntax(&text)? {
            return None;
        }
        Written::again(text)
    }

    /// `text`, which is in braces already.
    pub fn again(text: String) -> Option<Written> {
        let laid = idyllic_layout::layout(&LineIndex::new(&text), &idyllic_lexer::tokenize(&text).tokens);
        let program = idyllic_parser::parse_file(0, text.len(), &laid.tokens).ok()?;
        Some(Written { text, program })
    }

    pub fn at(&self, span: Span) -> &str {
        &self.text[span.range()]
    }

    /// This with `with` in place of what is at `span`.
    pub fn put(&self, span: Span, with: &str) -> String {
        format!("{}{with}{}", &self.text[..span.start], &self.text[span.end..])
    }

    /// Whether `word` is a word of the program.
    pub fn has(&self, word: &str) -> bool {
        words(&self.text).any(|w| w == word)
    }

    /// A name the program does not have, that starts with `like`.
    pub fn fresh(&self, like: &str) -> String {
        (1..).map(|n| format!("{like}{n}q")).find(|name| !self.text.contains(name.as_str())).expect("a name")
    }

    /// What the program is made of, in order.
    pub fn items(&self) -> Vec<Item> {
        let names: Vec<(usize, &str, bool)> = self
            .program
            .decls
            .iter()
            .map(|d| match &d.node {
                Decl::Sig(x, _) | Decl::Native(x, _) => (x.span.start, x.node.as_str(), true),
                Decl::Def(x, ..) => (x.span.start, x.node.as_str(), false),
            })
            .collect();
        let body = self.program.body.as_ref().map(|b| b.span);
        let mut items: Vec<Item> = Vec::new();
        let mut at = 0;
        let mut open = false;
        for line in self.text.split_inclusive('\n') {
            let span = Span::new(at, at + line.len());
            at = span.end;
            // an attribute goes with what is after it, and a line further
            // in with what is before
            if open || line.starts_with(' ') {
                if let Some(last) = items.last_mut() {
                    last.span.end = span.end;
                    open = open && attribute(line);
                    if !attribute(line) && last.is == Is::Other && last.defines.is_none() {
                        let start = last.span.start;
                        *last = self.item(Span::new(start, span.end), line, span, &names, body);
                    }
                    continue;
                }
            }
            open = attribute(line);
            let item = self.item(span, line, span, &names, body);
            match items.last_mut() {
                Some(last) if last.defines.is_some() && last.defines == item.defines && last.is != Is::Other => {
                    last.span.end = span.end;
                }
                _ => items.push(item),
            }
        }
        items
    }

    fn item(&self, span: Span, line: &str, on: Span, names: &[(usize, &str, bool)], body: Option<Span>) -> Item {
        let first = words(line).next().unwrap_or("");
        let first = if first == "pub" { words(line).nth(1).unwrap_or("") } else { first };
        let is = |is| Item { span, defines: None, is };
        match first {
            "use" => return is(Is::Use),
            "module" => return is(Is::Module),
            "data" | "effect" | "trait" | "instance" | "record" | "codata" | "infix" | "infixl" | "infixr" | "macro" => return is(Is::Other),
            _ => {}
        }
        let here = names.iter().filter(|(at, ..)| on.start <= *at && *at < on.end).min_by_key(|(at, ..)| *at);
        if let Some((_, name, signed)) = here {
            return Item { span, defines: Some(name.to_string()), is: if *signed { Is::Signed } else { Is::Unsigned } };
        }
        match body {
            Some(b) if on.start <= b.start && b.start < on.end => is(Is::Body),
            _ => is(Is::Other),
        }
    }

    /// The signature of a definition of the program's own: no method's, nor
    /// an instance's.
    pub fn signature(&self, name: &str) -> Option<&LTerm> {
        self.signatures().find(|(x, _)| x.node == name).map(|(_, ty)| ty)
    }

    fn signatures(&self) -> impl Iterator<Item = (&Ident, &LTerm)> {
        self.program.decls.iter().filter_map(|d| match &d.node {
            Decl::Sig(x, ty) if self.is_written(x) => {
                let line = self.text[..x.span.start].rfind('\n').map_or(0, |n| n + 1);
                let first = words(&self.text[line..]).next()?;
                (!["trait", "instance", "data", "record", "effect", "codata"].contains(&first)).then_some((x, ty))
            }
            _ => None,
        })
    }

    /// Whether a name is where the tree says: not made by the parser.
    fn is_written(&self, x: &Ident) -> bool {
        self.text.get(x.span.range()) == Some(x.node.as_str())
    }

    /// Where something can be put around an expression.
    pub fn spots(&self) -> Vec<Spot> {
        let mut out = Vec::new();
        self.each_term(&mut |e, at, whole| {
            let mut span = self.whole(e.span);
            // (with the brackets around it, where it is all there is)
            while whole && self.text[..span.start].ends_with('(') && self.text[span.end..].starts_with(')') {
                span = Span::new(span.start - 1, span.end + 1);
            }
            out.push(Spot { span, at: at.cloned(), whole });
        });
        // (what the parser made twice of one thing written is one)
        out.sort_by_key(|s| (s.span, s.at.is_none()));
        out.dedup_by_key(|s| s.span);
        // (nor does a function that names what it is given implicitly stand
        // anywhere but where the type it is of is: in anything else, that is
        // given already)
        out.retain(|s| !self.at(s.span).trim_start_matches(['(', ' ']).starts_with("\\{"));
        let additions = self.additions();
        out.retain(|s| s.span.start < s.span.end && self.stands(s.span) && !additions.iter().any(|a| a.start <= s.span.start && s.span.end <= a.end));
        out
    }

    /// Where the program's functions of two of its own data that give one
    /// more are, in case one is an addition: the checker knows that by how
    /// it is written (idyllic-typecheck's nats.rs), and a type that goes by
    /// it is another where it is written otherwise.
    pub fn additions(&self) -> Vec<Span> {
        let items = self.items();
        let own = |t: &LTerm| matches!(&t.node, Term::Var(x) if self.program.datas.iter().any(|d| d.node.name.node == x.node)).then(|| self.at(t.span));
        let adds = |ty: &LTerm| {
            let Term::Pi(_, _, _, a, rest) = &ty.node else { return false };
            let Term::Pi(_, _, _, b, c) = &rest.node else { return false };
            own(a).is_some_and(|a| own(b) == Some(a) && own(c) == Some(a))
        };
        let is = |i: &&Item| i.defines.as_ref().and_then(|x| self.signature(x)).is_some_and(adds);
        items.iter().filter(is).map(|i| i.span).collect()
    }

    /// Each expression of the program something can be put around, with the
    /// type and effects it is wanted at if they are known, and whether it is
    /// all there is to the right of an equation's `=`.
    fn each_term(&self, out: Each<'_>) {
        for d in &self.program.decls {
            if let Decl::Def(x, pats, ann, rhs) = &d.node {
                let at = match ann {
                    Some(_) => None,
                    None => self.signature(&x.node).and_then(|ty| self.after(ty, pats.iter().map(|p| &p.node), names_one(&self.program.decls, &x.node))),
                };
                self.in_rhs(rhs, at, true, out);
            }
        }
        if let Some(body) = &self.program.body {
            self.in_term(body, None, false, out);
        }
    }

    /// `span`, and the brackets it is short of, if there are any: a tuple is
    /// where its first part starts, and a function type ends where what it
    /// gives does.
    pub fn whole(&self, span: Span) -> Span {
        let mut span = span;
        while let Some(text) = self.text.get(span.range()) {
            let (opened, closed) = (text.matches('(').count(), text.matches(')').count());
            if closed > opened && self.text[..span.start].ends_with('(') {
                span.start -= 1;
            } else if opened > closed && self.text[span.end..].starts_with(')') {
                span.end += 1;
            } else {
                break;
            }
        }
        span
    }

    /// Whether what is at `span` is an expression by itself.
    fn stands(&self, span: Span) -> bool {
        let Some(text) = self.text.get(span.range()) else { return false };
        let mut depth = 0i64;
        for t in idyllic_lexer::tokenize(text).tokens {
            match t.node {
                Token::LParen | Token::LBracket | Token::LBrace => depth += 1,
                Token::RParen | Token::RBracket | Token::RBrace => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return false;
            }
        }
        // (`if c then` and the like, which the parser made something of)
        depth == 0 && Written::again(format!("({text})\n")).is_some_and(|w| w.program.body.is_some())
    }

    /// The type and effects of what an equation with these patterns gives, by
    /// its signature, `named` if some equation of the definition names what it
    /// takes implicitly: `None` where it goes by a value the equation has no
    /// name for.
    fn after<'a>(&self, ty: &LTerm, pats: impl Iterator<Item = &'a Pat>, named: bool) -> Option<At> {
        let mut ty = ty;
        // (one with a name the type has, for something else, hides it)
        let mut renamed: Vec<String> = Vec::new();
        let mut given = false;
        for p in pats {
            let mut bound = binds(p);
            loop {
                let Term::Pi(x, icit, _, _, cod) = &ty.node else { return None };
                ty = cod;
                let mut same = |p: &Pat| {
                    let same = matches!((p, x), (Pat::Bind(b), Some(x)) if b.name.node == x.node && !b.unbox);
                    if same {
                        bound.clear();
                    }
                    same
                };
                match p {
                    Pat::Proj(_) => return None,
                    Pat::Implicit(_, p) => {
                        if !same(&p.node) {
                            renamed.extend(x.as_ref().map(|x| x.node.clone()));
                        }
                        break;
                    }
                    // (one the equation does not name is in scope only if
                    // it comes before everything it is given, and no other
                    // equation names one)
                    _ if *icit != Icit::Explicit => {
                        if given || named {
                            renamed.extend(x.as_ref().map(|x| x.node.clone()));
                        }
                    }
                    _ => {
                        given = true;
                        if !same(p) {
                            renamed.extend(x.as_ref().map(|x| x.node.clone()));
                        }
                        break;
                    }
                }
            }
            renamed.extend(bound);
        }
        while let Term::Pi(x, Icit::Implicit | Icit::Auto, _, _, cod) = &ty.node {
            if given || named {
                renamed.extend(x.as_ref().map(|x| x.node.clone()));
            }
            ty = cod;
        }
        let (ty, row) = match &ty.node {
            Term::Eff(ty, row) => (&**ty, Some(self.text.get(row.span.range())?.to_string())),
            _ => (ty, None),
        };
        let text = self.text.get(self.whole(ty.span).range())?.to_string();
        let said = format!("{text} {}", row.as_deref().unwrap_or(""));
        let knows = !text.is_empty() && !renamed.iter().any(|x| words(&said).any(|w| w == x));
        knows.then_some(At { ty: text, row })
    }

    /// What is wanted, if none of the names in it is one of `bound`.
    fn not_hidden(&self, at: Option<At>, bound: &[String]) -> Option<At> {
        at.filter(|at| {
            let said = format!("{} {}", at.ty, at.row.as_deref().unwrap_or(""));
            let hidden = bound.iter().any(|x| words(&said).any(|w| w == x));
            !hidden
        })
    }

    fn in_rhs(&self, rhs: &Rhs, at: Option<At>, whole: bool, out: Each<'_>) {
        match rhs {
            Rhs::Plain(e) => self.in_term(e, at, whole, out),
            Rhs::Guarded(of) => of.iter().for_each(|(_, e)| self.in_term(e, at.clone(), false, out)),
            Rhs::Impossible | Rhs::With(..) => {}
        }
    }

    fn in_term(&self, e: &LTerm, at: Option<At>, whole: bool, out: Each<'_>) {
        // a `where` is a `let` whose definitions come after what they are for
        let mut before = true;
        if let Term::Let(decls, _, body) = &e.node {
            before = decls.iter().all(|d| d.span.start < body.span.start);
            for d in decls {
                if let Decl::Def(x, pats, None, rhs) = &d.node {
                    let ty = decls.iter().find_map(|d| match &d.node {
                        Decl::Sig(y, ty) if y.node == x.node => Some(ty),
                        _ => None,
                    });
                    let at = ty.and_then(|ty| self.after(ty, pats.iter().map(|p| &p.node), names_one(decls, &x.node)));
                    self.in_rhs(rhs, at, false, out);
                }
            }
            let defined: Vec<String> = decls.iter().filter_map(|d| if let Decl::Def(x, ..) = &d.node { Some(x.node.clone()) } else { None }).collect();
            self.in_term(body, self.not_hidden(at.clone(), &defined), false, out);
        }
        if before {
            out(e, at.as_ref(), whole);
        }
        match &e.node {
            Term::Case(_, alts) => alts.iter().for_each(|a| self.in_rhs(&a.rhs, self.not_hidden(at.clone(), &binds(&a.pat.node)), false, out)),
            Term::Lam(_, body) => self.in_term(body, None, false, out),
            Term::Handle(_, clauses) => clauses.iter().for_each(|c| {
                let given: Vec<String> = c.params.iter().map(|p| p.node.name.node.clone()).collect();
                self.in_term(&c.body, self.not_hidden(at.clone(), &given), false, out);
            }),
            Term::Cocase(alts) => alts.iter().for_each(|a| self.in_rhs(&a.rhs, None, false, out)),
            Term::App(_, a) => self.in_term(a, None, false, out),
            _ => {}
        }
    }

    /// Every call `f a` that is written so, `f` a name and what it was given
    /// before: its place, and those of `f` and `a`.
    pub fn calls(&self) -> Vec<(Span, Span, Span)> {
        let mut out = Vec::new();
        self.each_term(&mut |e, _, _| {
            let Term::App(f, a) = &e.node else { return };
            let head = head(f);
            let named = matches!(&head.node, Term::Var(x) if self.is_written(x) && x.node.starts_with(|c: char| c.is_ascii_lowercase()));
            if !named || head.span.start != e.span.start || a.span.start < f.span.end {
                return;
            }
            let between = &self.text[f.span.end..a.span.start];
            if between.starts_with(' ') && between.chars().all(|c| c == ' ' || c == '(') {
                let from = f.span.end + between.len() - between.trim_start_matches(' ').len();
                out.push((e.span, f.span, Span::new(from, e.span.end)));
            }
        });
        out.sort();
        out.dedup();
        let additions = self.additions();
        out.retain(|(e, ..)| !additions.iter().any(|a| a.start <= e.start && e.end <= a.end));
        out.retain(|(e, f, a)| self.stands(*e) && self.stands(*f) && self.stands(*a));
        out
    }

    /// The types written in it, those of a signature's parts and of a
    /// constructor's fields: each with the names bound before it there.
    pub fn types(&self) -> Vec<(Span, Vec<String>)> {
        let mut out = Vec::new();
        for (_, ty) in self.signatures() {
            self.parts(ty, true, &mut Vec::new(), &mut out);
        }
        for d in self.program.datas.iter().filter(|d| !d.node.is_trait && !d.node.codata) {
            let params: Vec<String> = d.node.params.iter().map(|(x, _)| x.node.clone()).collect();
            for (_, c) in d.node.ctors.iter().filter(|(x, _)| self.is_written(x)) {
                match c {
                    Ctor::Fields(tys) => out.extend(tys.iter().map(|t| (self.whole(t.span), params.clone()))),
                    // (what it makes stays as it is: it has to be the type)
                    Ctor::Sig(ty) => self.parts(ty, false, &mut params.clone(), &mut out),
                }
            }
        }
        out.sort();
        out.dedup();
        out.retain(|(s, _)| s.start < s.end && self.stands(*s));
        out
    }

    fn parts(&self, ty: &LTerm, last: bool, bound: &mut Vec<String>, out: &mut Vec<(Span, Vec<String>)>) {
        match &ty.node {
            Term::Pi(x, _, _, dom, cod) => {
                out.push((self.whole(dom.span), bound.clone()));
                self.parts(dom, true, &mut bound.clone(), out);
                bound.extend(x.as_ref().map(|x| x.node.clone()));
                self.parts(cod, last, bound, out);
            }
            Term::Eff(ty, _) if last => out.push((self.whole(ty.span), bound.clone())),
            _ if last => out.push((self.whole(ty.span), bound.clone())),
            _ => {}
        }
    }
}

/// Whether an equation of `name` names what it takes implicitly.
fn names_one(decls: &[LDecl], name: &str) -> bool {
    decls.iter().any(|d| matches!(&d.node, Decl::Def(x, pats, ..) if x.node == name && pats.iter().any(|p| matches!(p.node, Pat::Implicit(..)))))
}

/// The names a pattern binds.
fn binds(p: &Pat) -> Vec<String> {
    match p {
        Pat::Bind(b) => vec![b.name.node.clone()],
        Pat::As(x, p) => std::iter::once(x.node.clone()).chain(binds(&p.node)).collect(),
        Pat::Con(_, ps) | Pat::Seq(ps) => ps.iter().flat_map(|p| binds(&p.node)).collect(),
        Pat::Record(_, fields) => fields.iter().flat_map(|(_, p)| binds(&p.node)).collect(),
        Pat::Implicit(_, p) => binds(&p.node),
        Pat::Wild | Pat::Lit(_) | Pat::Dot(_) | Pat::Proj(_) => Vec::new(),
    }
}

fn head(t: &LTerm) -> &LTerm {
    match &t.node {
        Term::App(f, _) | Term::ImplicitApp(f, _) | Term::AutoApp(f, _) => head(f),
        _ => t,
    }
}

/// Whether a line is an attribute, and no more.
fn attribute(line: &str) -> bool {
    let rest = line.trim();
    let Some(rest) = rest.strip_prefix('@') else { return false };
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    rest.is_empty() || (rest.starts_with('(') && rest.ends_with(')') && rest.matches('(').count() == rest.matches(')').count())
}

/// The names in `text`, each piece of a qualified one by itself.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'')).filter(|w| !w.is_empty())
}

/// `src` with every block the layout finds in braces.
fn in_braces(src: &str) -> Option<String> {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    if !lexed.diagnostics.is_empty() || !laid.errors.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut depth = 0;
    let mut last: Option<(usize, Token)> = None;
    for t in &laid.tokens {
        match &t.node {
            Token::VLBrace => {
                depth += 1;
                let herald = matches!(last, Some((_, Token::Let | Token::Where | Token::Of | Token::With | Token::Cocase)));
                // (what an equation's `with` matches runs to the end of the
                // line)
                match (depth, herald) {
                    (1, _) => {}
                    (_, true) => out.push_str(" {"),
                    (_, false) => out.push_str("\n  {"),
                }
            }
            Token::VRBrace => {
                depth -= 1;
                if depth > 0 {
                    out.push_str(" }");
                }
            }
            Token::VSemi if depth == 1 => out.push('\n'),
            Token::VSemi => out.push(';'),
            node => {
                let near = last.as_ref().is_some_and(|(end, _)| *end == t.span.start);
                if !near && !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(src.get(t.span.range())?);
                last = Some((t.span.end, node.clone()));
            }
        }
    }
    Some(out.trim().to_string() + "\n")
}

//! How deep a program nests, and the limit on it.
//!
//! Every pass after this one walks a program's structure recursively, on a
//! stack of a fixed size (`STACK` in idyllic/src/main.rs): a term nested
//! deeply enough overflows it, and the process aborts, with no diagnostic
//! (and the language server with it). So a program that nests deeper than
//! [`LIMIT`] is refused here, with a diagnostic, before anything recurses
//! on it: as rustc's `recursion_limit` and Go's parser limit do.
//!
//! The depth that counts is the one the passes after this one see, not only
//! the brackets written: an operator chain, `1 + 1 + .. + 1`, groups into a
//! tree as deep as it is long; an application, `f a b c`, is a spine as long
//! as its arguments; and a sequence literal, `#[a, b, c]`, is built with its
//! constructors, `a :: b :: c :: Nil`, each element one deeper than the one
//! before it. A long literal is written as several shorter ones, joined.
//!
//! The parser recurses too, on brackets and on what nests without them (`if`,
//! `\`, `let`, `case`, an arrow, a run of an operator that groups to the
//! right), so [`guard`] first bounds that on the tokens, from above, before
//! anything is parsed; and [`deepest`] then measures the program parsed
//! exactly. Neither recurses, and a program refused is taken apart by
//! [`dismantle`], which does not either.

use idyllic_ast::*;
use idyllic_lexer::token::Token;
use idyllic_span::Span;

/// How deep a program may nest: far deeper than anything written by hand
/// (nothing in the standard library, the self-hosted compiler or the
/// examples nests more than about 150 deep; the deepest things in the tests
/// are a list literal of 20,000 elements and an arithmetic expression of
/// 2,000 operands, about 4,000), and shallow enough that every pass after
/// the parser has stack to spare: in a debug build, on the 256 MB stack the
/// commands run on, every kind of nesting compiles 32,000 deep, and a list
/// or a chain of `if`s overflows the stack at about 40,000 (a release
/// build's frames are smaller).
pub const LIMIT: usize = 24_000;

/// Where the parser would nest deeper than [`LIMIT`] on `tokens`, if it
/// would; `right` says whether an operator groups to the right.
pub fn guard<'a>(tokens: impl IntoIterator<Item = (&'a Token, Span)>, right: &dyn Fn(&str) -> bool) -> Option<Span> {
    let (deepest, at) = guarded(tokens, right);
    (deepest > LIMIT).then_some(at)
}

/// How deep the parser nests on `tokens`, at most, and where first: an
/// upper bound, from the brackets open and, since the last separator inside
/// the innermost of them, the things that nest without brackets. (An
/// operator that groups to the left is read in a loop, as an application's
/// arguments are: what that nests is [`deepest`]'s to say.)
pub fn guarded<'a>(tokens: impl IntoIterator<Item = (&'a Token, Span)>, right: &dyn Fn(&str) -> bool) -> (usize, Span) {
    // for each bracket open, how much nests in it since its last separator
    let mut open: Vec<usize> = vec![0];
    // the sum of what `open` holds, and one for each bracket
    let mut depth = 0;
    let mut deepest = (0, Span::new(0, 0));
    for (t, at) in tokens {
        match t {
            Token::LParen | Token::LBrace | Token::LBracket | Token::VLBrace | Token::InterpStart(_) => {
                depth += 1;
                open.push(0);
            }
            Token::RParen | Token::RBrace | Token::RBracket | Token::VRBrace | Token::InterpEnd(_) => {
                if open.len() > 1 {
                    depth -= 1 + open.pop().expect("a bracket is open");
                }
            }
            Token::Comma | Token::Semi | Token::VSemi | Token::InterpMid(_) => {
                depth -= std::mem::take(open.last_mut().expect("the outermost is open"));
            }
            Token::If
            | Token::Let
            | Token::Case
            | Token::Handle
            | Token::BackSlash
            | Token::RArrow
            | Token::RFatArrow
            | Token::Colon
            | Token::Bang
            | Token::And
            | Token::Or => {
                depth += 1;
                *open.last_mut().expect("the outermost is open") += 1;
            }
            Token::OpIdent(op) | Token::ConOpIdent(op) | Token::BacktickIdent(op) if right(op) => {
                depth += 1;
                *open.last_mut().expect("the outermost is open") += 1;
            }
            _ => {}
        }
        if depth > deepest.0 {
            deepest = (depth, at);
        }
    }
    deepest
}

/// One node of a program, to be measured or taken apart.
enum Node<'a> {
    Term(&'a LTerm),
    Pat(&'a LPat),
}

/// Where `program` nests deeper than [`LIMIT`], if it does.
pub fn deepest(program: &Program) -> Option<Span> {
    let (deepest, at) = depth(program);
    (deepest > LIMIT).then_some(at)
}

/// How deep `program` nests, and where first.
pub fn depth(program: &Program) -> (usize, Span) {
    let mut todo: Vec<(Node, usize)> = Vec::new();
    push_program(program, &mut todo);
    let mut deepest = (0, Span::new(0, 0));
    while let Some((node, depth)) = todo.pop() {
        let (at, more) = match node {
            Node::Term(t) => (t.span, children(t, depth + 1, &mut todo)),
            Node::Pat(p) => (p.span, pat_children(p, depth + 1, &mut todo)),
        };
        if depth + 1 + more > deepest.0 {
            deepest = (depth + 1 + more, at);
        }
    }
    deepest
}

fn push_program<'a>(program: &'a Program, todo: &mut Vec<(Node<'a>, usize)>) {
    for d in &program.datas {
        todo.extend(d.node.params.iter().filter_map(|(_, k)| k.as_ref()).map(|k| (Node::Term(k), 0)));
        todo.extend(d.node.kind.iter().map(|k| (Node::Term(k), 0)));
        for (_, c) in &d.node.ctors {
            match c {
                Ctor::Fields(fields) => todo.extend(fields.iter().map(|f| (Node::Term(f), 0))),
                Ctor::Sig(t) => todo.push((Node::Term(t), 0)),
            }
        }
    }
    for e in &program.effects {
        todo.extend(e.node.params.iter().filter_map(|(_, k)| k.as_ref()).map(|k| (Node::Term(k), 0)));
        todo.extend(e.node.ops.iter().map(|op| (Node::Term(&op.ty), 0)));
    }
    for d in &program.decls {
        push_decl(d, 0, todo);
    }
    todo.extend(program.body.iter().map(|b| (Node::Term(b), 0)));
    for (_, m) in &program.modules {
        push_program(m, todo);
    }
}

fn push_decl<'a>(d: &'a LDecl, depth: usize, todo: &mut Vec<(Node<'a>, usize)>) {
    match &d.node {
        Decl::Sig(_, t) | Decl::Native(_, t) => todo.push((Node::Term(t), depth)),
        Decl::Def(_, pats, ty, rhs) => {
            todo.extend(pats.iter().map(|p| (Node::Pat(p), depth)));
            todo.extend(ty.iter().map(|t| (Node::Term(t), depth)));
            push_rhs(rhs, depth, todo);
        }
    }
}

fn push_rhs<'a>(rhs: &'a Rhs, depth: usize, todo: &mut Vec<(Node<'a>, usize)>) {
    match rhs {
        Rhs::Plain(e) => todo.push((Node::Term(e), depth)),
        Rhs::Guarded(guards) => {
            // tried in turn: each nests in the one before
            for (i, (g, e)) in guards.iter().enumerate() {
                todo.push((Node::Term(g), depth + i));
                todo.push((Node::Term(e), depth + i));
            }
        }
        Rhs::Impossible => {}
        Rhs::With(e, clauses) => {
            todo.push((Node::Term(e), depth));
            for c in clauses {
                todo.extend(c.node.lhs.iter().flat_map(|(_, ps)| ps).map(|p| (Node::Pat(p), depth)));
                todo.push((Node::Pat(&c.node.with), depth));
                push_rhs(&c.node.rhs, depth, todo);
            }
        }
    }
}

fn push_param<'a>(p: &'a Param, depth: usize, todo: &mut Vec<(Node<'a>, usize)>) {
    if let Some(g) = &p.grade {
        todo.push((Node::Term(&g.subject), depth));
        todo.extend(g.in_type.iter().map(|t| (Node::Term(t), depth)));
    }
    todo.extend(p.ty.iter().map(|t| (Node::Term(t), depth)));
}

/// Push what is in `t`, at `depth`; and how much deeper than `depth` a
/// list of what it holds nests, which a sequence's elements do.
fn children<'a>(t: &'a LTerm, depth: usize, todo: &mut Vec<(Node<'a>, usize)>) -> usize {
    let mut push = |t: &'a LTerm| todo.push((Node::Term(t), depth));
    match &t.node {
        Term::Type
        | Term::Var(_)
        | Term::Lit(_)
        | Term::Resolved(..)
        | Term::Search
        | Term::Hole
        | Term::Goal(_)
        | Term::Inf => 0,
        Term::Pi(_, _, grade, dom, cod) => {
            if let Some(g) = grade {
                push(&g.subject);
                g.in_type.iter().for_each(|t| push(t));
            }
            push(dom);
            push(cod);
            0
        }
        Term::Lam(p, body) => {
            push(body);
            push_param(&p.node, depth, todo);
            0
        }
        Term::App(a, b)
        | Term::ImplicitApp(a, b)
        | Term::AutoApp(a, b)
        | Term::Ann(a, b)
        | Term::Range(a, b)
        | Term::LetBox(_, a, b)
        | Term::Eff(a, b) => {
            push(a);
            push(b);
            0
        }
        Term::BoxIntro(e) | Term::Proj(e, _) => {
            push(e);
            0
        }
        Term::RecordOf(_, args, fields, _) => {
            args.iter().for_each(&mut push);
            fields.iter().for_each(|(_, e)| push(e));
            0
        }
        Term::RecordLit(_, fields) => {
            fields.iter().for_each(|(_, e)| push(e));
            0
        }
        Term::Update(e, fields) => {
            push(e);
            fields.iter().for_each(|(_, e)| push(e));
            0
        }
        Term::Row(labels, tail) => {
            labels.iter().for_each(&mut push);
            tail.iter().for_each(|t| push(t));
            0
        }
        // built with the sequence's constructors, each element inside the
        // one before it
        Term::Seq(items) | Term::ArrayLit(items) => {
            for (i, e) in items.iter().enumerate() {
                todo.push((Node::Term(e), depth + i));
            }
            items.len()
        }
        Term::Equations(eqs) => {
            for (pats, rhs) in eqs {
                todo.extend(pats.iter().map(|p| (Node::Pat(p), depth)));
                push_rhs(rhs, depth, todo);
            }
            0
        }
        Term::Let(decls, _, body) => {
            push(body);
            decls.iter().for_each(|d| push_decl(d, depth, todo));
            0
        }
        Term::Case(scrutinee, alts) => {
            push(scrutinee);
            for a in alts {
                todo.push((Node::Pat(&a.pat), depth));
                push_rhs(&a.rhs, depth, todo);
            }
            0
        }
        Term::Cocase(alts) => {
            for a in alts {
                todo.extend(a.pats.iter().map(|p| (Node::Pat(p), depth)));
                push_rhs(&a.rhs, depth, todo);
            }
            0
        }
        Term::Handle(e, clauses) => {
            push(e);
            for c in clauses {
                todo.push((Node::Term(&c.body), depth));
                c.params.iter().for_each(|p| push_param(&p.node, depth, todo));
            }
            0
        }
    }
}

/// The same, of a pattern.
fn pat_children<'a>(p: &'a LPat, depth: usize, todo: &mut Vec<(Node<'a>, usize)>) -> usize {
    match &p.node {
        Pat::Bind(param) => {
            push_param(param, depth, todo);
            0
        }
        Pat::Wild | Pat::Lit(_) | Pat::Proj(_) => 0,
        Pat::Con(_, ps) => {
            todo.extend(ps.iter().map(|p| (Node::Pat(p), depth)));
            0
        }
        Pat::As(_, p) | Pat::Implicit(_, p) => {
            todo.push((Node::Pat(p), depth));
            0
        }
        Pat::Dot(t) => {
            todo.push((Node::Term(t), depth));
            0
        }
        Pat::Seq(ps) => {
            for (i, p) in ps.iter().enumerate() {
                todo.push((Node::Pat(p), depth + i));
            }
            ps.len()
        }
        Pat::Record(_, fields) => {
            todo.extend(fields.iter().map(|(_, p)| (Node::Pat(p), depth)));
            0
        }
    }
}

/// A node owned, to be taken apart.
enum Owned {
    Term(LTerm),
    Pat(LPat),
    Rhs(Rhs),
    Param(Param),
}

/// Drop `program` without recursing on it, as dropping it as usual would
/// (and overflow the stack, on a program [`deepest`] refused): every node is
/// taken out of the one it is in before either is dropped.
pub fn dismantle(program: Program) {
    let mut todo: Vec<Owned> = Vec::new();
    let mut programs = vec![program];
    while let Some(p) = programs.pop() {
        for d in p.datas {
            let d = d.node;
            todo.extend(d.params.into_iter().filter_map(|(_, k)| k).map(Owned::Term));
            todo.extend(d.kind.map(Owned::Term));
            for (_, c) in d.ctors {
                match c {
                    Ctor::Fields(fields) => todo.extend(fields.into_iter().map(Owned::Term)),
                    Ctor::Sig(t) => todo.push(Owned::Term(t)),
                }
            }
        }
        for e in p.effects {
            let e = e.node;
            todo.extend(e.params.into_iter().filter_map(|(_, k)| k).map(Owned::Term));
            todo.extend(e.ops.into_iter().map(|op| Owned::Term(op.ty)));
        }
        p.decls.into_iter().for_each(|d| take_decl(d.node, &mut todo));
        todo.extend(p.body.map(Owned::Term));
        programs.extend(p.modules.into_iter().map(|(_, m)| m));
        while let Some(node) = todo.pop() {
            take_apart(node, &mut todo);
        }
    }
}

fn take_decl(d: Decl, todo: &mut Vec<Owned>) {
    match d {
        Decl::Sig(_, t) | Decl::Native(_, t) => todo.push(Owned::Term(t)),
        Decl::Def(_, pats, ty, rhs) => {
            todo.extend(pats.into_iter().map(Owned::Pat));
            todo.extend(ty.map(Owned::Term));
            todo.push(Owned::Rhs(rhs));
        }
    }
}

fn take_apart(node: Owned, todo: &mut Vec<Owned>) {
    let mut term = |t: Box<LTerm>| todo.push(Owned::Term(*t));
    match node {
        Owned::Term(t) => match t.node {
            Term::Type
            | Term::Var(_)
            | Term::Lit(_)
            | Term::Resolved(..)
            | Term::Search
            | Term::Hole
            | Term::Goal(_)
            | Term::Inf => {}
            Term::Pi(_, _, grade, dom, cod) => {
                if let Some(g) = grade {
                    term(g.subject);
                    g.in_type.into_iter().for_each(&mut term);
                }
                term(dom);
                term(cod);
            }
            Term::Lam(p, body) => {
                term(body);
                todo.push(Owned::Param(p.node));
            }
            Term::App(a, b)
            | Term::ImplicitApp(a, b)
            | Term::AutoApp(a, b)
            | Term::Ann(a, b)
            | Term::Range(a, b)
            | Term::LetBox(_, a, b)
            | Term::Eff(a, b) => {
                term(a);
                term(b);
            }
            Term::BoxIntro(e) | Term::Proj(e, _) => term(e),
            Term::RecordOf(_, args, fields, _) => {
                todo.extend(args.into_iter().map(Owned::Term));
                todo.extend(fields.into_iter().map(|(_, e)| Owned::Term(e)));
            }
            Term::RecordLit(_, fields) => todo.extend(fields.into_iter().map(|(_, e)| Owned::Term(e))),
            Term::Update(e, fields) => {
                term(e);
                todo.extend(fields.into_iter().map(|(_, e)| Owned::Term(e)));
            }
            Term::Row(labels, tail) => {
                tail.into_iter().for_each(&mut term);
                todo.extend(labels.into_iter().map(Owned::Term));
            }
            Term::Seq(items) | Term::ArrayLit(items) => todo.extend(items.into_iter().map(Owned::Term)),
            Term::Equations(eqs) => {
                for (pats, rhs) in eqs {
                    todo.extend(pats.into_iter().map(Owned::Pat));
                    todo.push(Owned::Rhs(rhs));
                }
            }
            Term::Let(decls, _, body) => {
                term(body);
                decls.into_iter().for_each(|d| take_decl(d.node, todo));
            }
            Term::Case(scrutinee, alts) => {
                term(scrutinee);
                for a in alts {
                    todo.push(Owned::Pat(a.pat));
                    todo.push(Owned::Rhs(a.rhs));
                }
            }
            Term::Cocase(alts) => {
                for a in alts {
                    todo.extend(a.pats.into_iter().map(Owned::Pat));
                    todo.push(Owned::Rhs(a.rhs));
                }
            }
            Term::Handle(e, clauses) => {
                term(e);
                for c in clauses {
                    todo.push(Owned::Term(c.body));
                    todo.extend(c.params.into_iter().map(|p| Owned::Param(p.node)));
                }
            }
        },
        Owned::Pat(p) => match p.node {
            Pat::Bind(param) => todo.push(Owned::Param(param)),
            Pat::Wild | Pat::Lit(_) | Pat::Proj(_) => {}
            Pat::Con(_, ps) | Pat::Seq(ps) => todo.extend(ps.into_iter().map(Owned::Pat)),
            Pat::As(_, p) | Pat::Implicit(_, p) => todo.push(Owned::Pat(*p)),
            Pat::Dot(t) => todo.push(Owned::Term(*t)),
            Pat::Record(_, fields) => todo.extend(fields.into_iter().map(|(_, p)| Owned::Pat(p))),
        },
        Owned::Rhs(rhs) => match rhs {
            Rhs::Plain(e) => todo.push(Owned::Term(e)),
            Rhs::Guarded(guards) => {
                for (g, e) in guards {
                    todo.push(Owned::Term(g));
                    todo.push(Owned::Term(e));
                }
            }
            Rhs::Impossible => {}
            Rhs::With(e, clauses) => {
                todo.push(Owned::Term(*e));
                for c in clauses {
                    let c = c.node;
                    todo.extend(c.lhs.into_iter().flat_map(|(_, ps)| ps).map(Owned::Pat));
                    todo.push(Owned::Pat(c.with));
                    todo.push(Owned::Rhs(c.rhs));
                }
            }
        },
        Owned::Param(p) => {
            if let Some(g) = p.grade {
                todo.push(Owned::Term(*g.subject));
                todo.extend(g.in_type.map(|t| Owned::Term(*t)));
            }
            todo.extend(p.ty.map(Owned::Term));
        }
    }
}

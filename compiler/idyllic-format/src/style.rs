//! The rules of how Idyll is set out, and what lays a tree out by them.
//!
//! `rule_of` is front/'s `format!` (`front/src/Syntax.mw`), rule for rule, and
//! the rest is Lingua's `Format.mw`, the engine under `format!`, in the same
//! order and under the same names, so that the two can be read side by side
//! and come out the same: `compiler/idyllic/tests/front.rs` compares them on
//! every program of the corpus.
//!
//! A node with a rule goes on one line if it fits, and breaks where its rule
//! says if not. A node with no rule is written as it was, with its line breaks
//! where they were, set in by what is around it.

use crate::doc::{self, Doc};
use crate::tree::{Branch, Kind, Syntax};

/// How wide a level is.
const UNIT: i64 = 2;

/// How wide a line may be.
const WIDTH: usize = 100;

/// What a rule says a node holds: a token, by its text; a child, by the kinds
/// it may be, one or as many as there are; several of those some columns in,
/// or on one line or broken together; and how they are parted.
#[derive(Clone, Copy)]
enum Elem {
    Tok(&'static str),
    Child(&'static [Kind], bool),
    IndentBy(i64, &'static [Elem]),
    /// These, their lines after the first at the column they start at.
    Align(&'static [Elem]),
    Group(&'static [Elem]),
    Mark(i64),
    /// A rule's first element, for a rule that is not a group of its own.
    NoGroup,
    /// As many children of these kinds as there are, one after another, and
    /// how they are parted: with the token given, a field and its comma, or
    /// a `|` and its constructor; with none, a space or a break.
    Sep(&'static [Kind], Separated),
}

/// How the children of a `Sep` are parted.
#[derive(Clone, Copy, PartialEq)]
enum Separated {
    /// a space between each, or a break where the group breaks
    Lines,
    /// `a, b`: the comma after each, and then a space or a break
    Commas,
    /// `a | b`: a space or a break, and then the bar before each
    Bars,
}

use Elem::{Align, Child, Group, IndentBy, Mark, NoGroup, Sep, Tok};

// How two things are parted, weakest first: by nothing; by nothing, or a
// break where the group breaks; by a space, or a break where it breaks; by a
// break, always; by a blank line, which is kept where the text had one.
const TIGHT: Elem = Mark(TIGHTLY);
const CUT: Elem = Mark(CUTTING);
const LINE: Elem = Mark(LINING);
const NEWLINE: Elem = Mark(BREAKING);
const TIGHTLY: i64 = 0;
const CUTTING: i64 = 1;
const LINING: i64 = 2;
const BREAKING: i64 = 3;
const BLANKING: i64 = 4;

/// Parts of none: a parting that is not there.
const NONE: i64 = -1;

const TERM: &[Kind] = &[Kind::Lam, Kind::LetE, Kind::CaseE, Kind::CocaseE, Kind::IfE, Kind::HandleE, Kind::Op];
const OPENS: Elem = Child(&[Kind::OpenBrace, Kind::OpenLaid], false);
const CLOSES: Elem = Child(&[Kind::CloseBrace, Kind::CloseLaid], false);
const EFFECTS: Elem = Child(&[Kind::Effects], false);
const ATOM: &[Kind] = &[
    Kind::Name,
    Kind::Number,
    Kind::StrLit,
    Kind::CharLit,
    Kind::Hole,
    Kind::GoalA,
    Kind::TypeA,
    Kind::InfA,
    Kind::OpName,
    Kind::Paren,
    Kind::BoxA,
    Kind::SeqA,
    Kind::Braced,
    Kind::RecordLit,
    Kind::DotA,
    Kind::AutoA,
    Kind::InterpA,
];
const ATOMS: Elem = Child(ATOM, true);
const WHOLE: Elem = Child(TERM, false);
const GROUPED: Elem = Group(&[WHOLE]);
/// A body after its `=` or `->`, or under it a level in.
const BODY: Elem = IndentBy(UNIT, &[LINE, GROUPED]);
/// What an equation gives.
const RHS: Elem = Child(&[Kind::Plain, Kind::Guards, Kind::WithRhs], false);

/// The rule of a node of this kind.
fn rule_of(kind: Kind) -> Option<&'static [Elem]> {
    Some(match kind {
        // the layout's `;` is a line break; a written one keeps the next item
        // on its line
        Kind::LaidSemi => &[TIGHT, Tok("vsemi"), NEWLINE],
        Kind::WrittenSemi => &[TIGHT, Tok(";")],
        Kind::Plain => &[Tok("="), BODY],
        // guards a line each, a level in
        Kind::Line => &[Child(&[Kind::AttrLine], true), WHOLE, EFFECTS, RHS, Child(&[Kind::WhereClause], false)],
        // `with e`, and its equations under it a level in, a line each
        Kind::WithRhs => &[
            Tok("with"),
            GROUPED,
            OPENS,
            IndentBy(UNIT, &[NEWLINE, Child(&[Kind::WithClause, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::WithClause => &[Child(&[Kind::Ellipsis, Kind::Lam, Kind::LetE, Kind::CaseE, Kind::CocaseE, Kind::IfE, Kind::HandleE, Kind::Op], false), Child(&[Kind::WithPat], true), RHS, Child(&[Kind::WhereClause], false)],
        Kind::Ellipsis => &[Tok("...")],
        Kind::WithPat => &[Tok("|"), Group(&[Child(&[Kind::Chain], false)])],
        // a `where` under its equation, a level in, and its declarations a
        // level further
        Kind::WhereClause => &[IndentBy(UNIT, &[NEWLINE, Tok("where"), OPENS, DECLARATIONS, CLOSES])],
        Kind::Guards => &[IndentBy(UNIT, &[Child(&[Kind::Guard], true)])],
        Kind::Guard => &[NEWLINE, Tok("|"), GROUPED, Tok("="), BODY],
        Kind::AltPlain => &[Tok("->"), BODY],
        Kind::Alt => &[Child(&[Kind::Chain], false), Child(&[Kind::AltPlain, Kind::AltGuards], false)],
        Kind::AltGuards => &[IndentBy(UNIT, &[Child(&[Kind::AltGuard], true)])],
        Kind::AltGuard => &[NEWLINE, Tok("|"), Group(&[Child(&[Kind::Chain], false)]), Tok("->"), BODY],
        Kind::Clause => &[Child(&[Kind::Lower], false), Child(&[Kind::ClauseParam, Kind::Paren], true), Tok("->"), BODY],
        Kind::Lam => &[Tok("\\"), TIGHT, ATOMS, Tok("->"), BODY],
        Kind::IfE => &[
            Tok("if"),
            GROUPED,
            IndentBy(UNIT, &[LINE, Tok("then"), GROUPED]),
            IndentBy(UNIT, &[LINE, Tok("else"), GROUPED]),
        ],
        // a block's items after what opens it, or under it a level in, each a
        // line of its own. A `let`'s first binding is on the `let`'s line and
        // the rest under it, at its column (*Chris*, 2026-12-24); its `in`
        // under the `let`, wherever the `let` is. A block of declarations always under it.
        Kind::LetE => &[Align(LET)],
        Kind::CaseE => &[
            Tok("case"),
            GROUPED,
            Tok("of"),
            OPENS,
            IndentBy(UNIT, &[LINE, Child(&[Kind::Alt, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::CocaseE => &[
            Tok("cocase"),
            OPENS,
            IndentBy(UNIT, &[LINE, Child(&[Kind::Alt, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::HandleE => &[
            Tok("handle"),
            GROUPED,
            Tok("with"),
            OPENS,
            IndentBy(UNIT, &[LINE, Child(&[Kind::Clause, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::CtorSigs => &[
            Tok("where"),
            OPENS,
            IndentBy(UNIT, &[NEWLINE, Child(&[Kind::CtorSig, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::TraitDecl => &[Tok("trait"), GROUPED, Tok("where"), OPENS, DECLARATIONS, CLOSES],
        Kind::InstanceDecl => &[
            Child(&[Kind::Instance, Kind::InstanceNamed], false),
            Child(&[Kind::InstanceName], false),
            GROUPED,
            Tok("where"),
            OPENS,
            DECLARATIONS,
            CLOSES,
        ],
        Kind::OpBlock => &[
            Tok("where"),
            OPENS,
            IndentBy(UNIT, &[NEWLINE, Child(&[Kind::OpSig, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        Kind::ModuleDecl => &[
            Tok("module"),
            Child(&[Kind::Upper], false),
            Tok("where"),
            OPENS,
            IndentBy(UNIT, &[NEWLINE, Child(&[Kind::Item, Kind::WrittenSemi, Kind::LaidSemi], true)]),
            CLOSES,
        ],
        // a signature that does not fit an entry a line: the name alone, the
        // colon three spaces in and each arrow two, so every type starts in
        // one column. A chain of arrows breaks as one (`NoGroup`: an arrow's
        // line breaks with the group around it).
        Kind::Annot => &[IndentBy(2, &[LINE, IndentBy(1, &[Tok(":")]), WHOLE])],
        // elsewhere a type is a group of its own, so that its arrows break
        // only if it does not fit: a level in, as a line at the column of
        // what it is the type of would be the next of its block
        Kind::OpSig => &[
            Child(&[Kind::AttrLine], true),
            Child(&[Kind::OpAttr], false),
            Child(&[Kind::Lower], false),
            Tok(":"),
            IndentBy(UNIT, &[GROUPED]),
        ],
        // a constructor's attributes a line each where they were written so
        // (`@cfg(fast)` over it), and the rest on its line
        Kind::CtorSig => &[
            Child(&[Kind::AttrLine], true),
            Group(&[
                Child(&[Kind::CtorAttr], true),
                Child(&[Kind::PlainCtor, Kind::ParenCtor], false),
                Tok(":"),
                IndentBy(UNIT, &[GROUPED]),
            ]),
        ],
        Kind::CtorAttr => &[Tok("@"), TIGHT, Child(&[Kind::Lower], false), TIGHT, Child(&[Kind::AttrArgs], false), LINE],
        Kind::DataKind => &[Tok(":"), IndentBy(UNIT, &[GROUPED])],
        Kind::FieldDecl => &[Child(&[Kind::AttrLine], true), Child(&[Kind::Lower], false), Tok(":"), GROUPED],
        // an attribute is a line of its own
        Kind::AttrLine => &[
            Tok("@"),
            TIGHT,
            Child(&[Kind::Lower], false),
            TIGHT,
            Child(&[Kind::AttrArgs], false),
            TIGHT,
            Child(&[Kind::Semi, Kind::LaidSep], false),
            NEWLINE,
        ],
        // and a `use`'s `@pub` is in front of it
        Kind::UseAttr => &[Tok("@"), TIGHT, Child(&[Kind::Lower], false), TIGHT, Child(&[Kind::AttrArgs], false), TIGHT, Child(&[Kind::Semi, Kind::LaidSep], false)],
        // a sequence on one line, or an item a line under what opens it
        Kind::SeqA => &[Tok("#"), TIGHT, Tok("["), IndentBy(UNIT, &[CUT, WHOLE, Child(&[Kind::SeqRest], true)]), CUT, Tok("]")],
        // a separator with nothing after it, `#[r;]`, is closed up to the
        // `]`: the space goes only before an element
        Kind::SeqRest => &[NoGroup, TIGHT, Child(&[Kind::Comma, Kind::Semi], false), IndentBy(0, &[LINE, WHOLE])],
        Kind::Op => &[
            NoGroup,
            Child(&[Kind::Chain], false),
            Child(&[Kind::Annot, Kind::Arrow, Kind::Constraint], false),
        ],
        Kind::Arrow => &[NoGroup, LINE, Tok("->"), WHOLE, EFFECTS],
        Kind::Constraint => &[NoGroup, LINE, Tok("=>"), WHOLE, EFFECTS],
        // constructors on the line of what they are of if they fit, and if not
        // a line each under it, a `|` before each but the first
        Kind::Ctors => &[IndentBy(UNIT, &[LINE, Tok("="), Sep(&[Kind::Ctor, Kind::Other], Separated::Bars)])],
        // a constructor's fields on its line if they fit, and if not a line
        // each, a level in: a field is never broken across lines while the
        // constructor can be broken between them
        Kind::Ctor => &[Child(&[Kind::PlainCtor, Kind::ParenCtor], false), IndentBy(UNIT, &[LINE, Sep(ATOM, Separated::Lines)])],
        // a record's fields on its line if they fit, and if not a line each
        Kind::RecordDecl => &[
            Tok("record"),
            Child(&[Kind::Upper], false),
            ATOMS,
            Tok("="),
            Tok("{"),
            // (`{}`, with no fields)
            IndentBy(UNIT, &[LINE, Sep(&[Kind::FieldDecl, Kind::Comma], Separated::Commas), LINE]),
            TIGHT,
            Tok("}"),
        ],
        _ => return None,
    })
}

/// A `let`: its first binding on its line, the rest at that binding's column,
/// its `in` a line of its own if it does not fit. The `in` goes under the
/// `let`, wherever that is, but for a `let` that is another's `in`'s body,
/// a chain (which STYLE.md says to write as one block), whose `in` goes under
/// the first `in` rather than stepping further in at each.
const LET: &[Elem] = &[
    Tok("let"),
    OPENS,
    Align(&[Child(&[Kind::Line, Kind::WrittenSemi, Kind::LaidSemi], true)]),
    CLOSES,
    LINE,
    Tok("in"),
    GROUPED,
];

const DECLARATIONS: Elem = IndentBy(UNIT, &[NEWLINE, Child(&[Kind::Line, Kind::WrittenSemi, Kind::LaidSemi], true)]);

/// A record's fields given values, `P { x = 1, y = 2 }`, as a record's are
/// declared: on the line if they fit, and if not a field a line.
const FIELD_VALUES: &[Elem] = &[
    Tok("{"),
    IndentBy(UNIT, &[LINE, Sep(&[Kind::BracedItem, Kind::Comma], Separated::Commas), Child(&[Kind::BraceRest], false), LINE]),
    TIGHT,
    Tok("}"),
];

/// A constructor given its fields, `MkH f g`, as its declaration is set out:
/// on the line if it fits, and if not a field a line, a level in.
const CONSTRUCTED: &[Elem] = &[Child(ATOM, false), IndentBy(UNIT, &[LINE, Sep(ATOM, Separated::Lines)])];

/// A piece of a node being laid out: a parting -- how strong, and how many
/// columns in -- or something to write, at a column, and the partings it
/// begins and ends with of its own: a break it begins or ends with stands with
/// one beside it rather than as well as it.
#[derive(Clone)]
enum Item {
    Parting(i64, i64),
    Written(i64, Doc, i64, i64),
}

use Item::{Parting, Written};

/// How many breaks a parting is: none, one, or -- a blank line -- two.
fn breaks_of(strength: i64) -> i64 {
    if strength >= BLANKING {
        2
    } else if strength >= BREAKING {
        1
    } else {
        0
    }
}

/// `doc` and `n` breaks after it.
fn breaks_after(doc: Doc, n: i64) -> Doc {
    (0..n).fold(doc, |d, _| doc::append(d, doc::hardline()))
}

/// The tree's text laid out: each node with a rule on one line if it fits,
/// and broken where its rule says if not.
///
/// The items that start at the bytes in `kept` are kept as they were written.
pub fn layout(src: &str, tree: &Syntax, kept: &std::collections::HashSet<usize>) -> String {
    let mut breaks = std::collections::HashSet::new();
    closed_by_a_break(src, tree, &mut breaks);
    let mut alone = std::collections::HashSet::new();
    applications_alone(tree, &mut alone);
    let mut piped = std::collections::HashSet::new();
    pipes(src, tree, &mut piped);
    let mut chained = std::collections::HashSet::new();
    chained_lets(tree, &mut chained);
    let st = Style { src, breaks, alone, kept, piped, chained };
    let out = doc::render(WIDTH, st.doc_of(tree, true));
    // A line of nothing but its indent is an empty one; and the text ends
    // with a line's end if it did.
    let lines: Vec<&str> = out.split('\n').map(|l| if l.trim().is_empty() { "" } else { l }).collect();
    let mut text = lines.join("\n").trim_end().to_string();
    if src.ends_with('\n') && !out.trim().is_empty() {
        text.push('\n');
    }
    text
}

/// What a node's parts are as what is around it sees it: the parting its rule
/// begins with; what it writes, with what that begins and ends with of its
/// own; and the parting its rule ends with.
type Parts = (i64, Option<(Doc, i64, i64)>, i64);

/// A node no rule is for being written: what is written so far; the breaks
/// owed, and whether a rule asked for them; how many it ends with already;
/// the space the text had, which a break that follows drops; how far in the
/// line the text broke to was written; how far in the line being written is
/// set; whether anything is written yet, before which blank space is no
/// one's; and whether anything but a comment is, before which there is no
/// line for the next to go on with.
struct Writing {
    doc: Doc,
    owed: i64,
    asked: bool,
    broke: i64,
    gap: String,
    col: i64,
    cur: i64,
    shown: bool,
    begun: bool,
}

struct Style<'s> {
    src: &'s str,
    /// The ends of the blocks laid out by their lines that only the end of a
    /// line may close (see [`closed_by_a_break`]).
    breaks: std::collections::HashSet<*const Syntax>,
    /// Where the applications that are a whole operand start (see
    /// [`applications_alone`]).
    alone: std::collections::HashSet<usize>,
    /// Where the items to keep as they were written start.
    kept: &'s std::collections::HashSet<usize>,
    /// Where the pipe chains start, and the steps of each (see [`pipes`]).
    piped: std::collections::HashSet<usize>,
    /// Where each `let` that is another `let`'s body starts.
    chained: std::collections::HashSet<usize>,
}

/// Where each application that is the whole of a term a rule sets out -- a
/// body, a branch, a field's value -- starts, into `out`: `f x y`, and not `f
/// x y :: rest` or `g (f x y)`. Only such a constructor's application is set
/// out as its declaration is; one with an operator beside it, or in an
/// application, is broken where the line it is on was written to be.
fn applications_alone(s: &Syntax, out: &mut std::collections::HashSet<usize>) {
    fn walk(s: &Syntax, parent: Kind, out: &mut std::collections::HashSet<usize>) {
        let Syntax::Branch(b) = s else { return };
        let whole = |k: Kind| k == Kind::FieldValue || rule_of(k).is_some();
        if b.kind == Kind::Op && whole(parent) {
            fn only(b: &Branch) -> Option<&Branch> {
                let mut kids = b.kids.iter().filter(|k| !k.is_trivia());
                match (kids.next(), kids.next()) {
                    (Some(Syntax::Branch(only)), None) => Some(only),
                    _ => None,
                }
            }
            if let Some(chain) = only(b).filter(|c| c.kind == Kind::Chain) {
                if let Some(app) = only(&chain).filter(|a| a.kind == Kind::App) {
                    out.insert(app.from);
                }
            }
        }
        b.kids.iter().for_each(|k| walk(k, b.kind, out));
    }
    walk(s, s.kind(), out)
}

/// Where each pipe chain starts, and each of its steps, into `out`: a chain
/// of applications whose every operator is `|>`, or every one `<|`. A pipe
/// chain is on one line if it fits, and if not the value (or, for `<|`, the
/// function) is alone on the first line and each step is on a line of its
/// own, a level in, its operator first (*Chris*, 2026-12-24):
///
/// ```text
/// xs
///   |> filter (\x -> x % 2 == 0)
///   |> sum
/// ```
///
/// Only a chain that is not inside brackets is one: a chain in an argument or
/// an operand, `f (xs |> g) y`, stays as it was written, as a long nested
/// application does, since a step a line there would read as the steps of
/// what is around it. Any other chain of operators is broken where the text
/// broke it.
fn pipes(src: &str, s: &Syntax, out: &mut std::collections::HashSet<usize>) {
    fn walk(src: &str, s: &Syntax, inside: bool, out: &mut std::collections::HashSet<usize>) {
        let Syntax::Branch(b) = s else { return };
        if b.kind == Kind::Chain && !inside {
            chain(src, b, out);
        }
        let inside = inside || matches!(b.kind, Kind::Paren | Kind::SeqA | Kind::Braced | Kind::RecordLit | Kind::BoxA | Kind::InterpA);
        b.kids.iter().for_each(|k| walk(src, k, inside, out));
    }
    walk(src, s, false, out)
}

/// `b` and its steps, into `out`, if it is a chain of pipes.
fn chain(src: &str, b: &Branch, out: &mut std::collections::HashSet<usize>) {
    let links: Vec<&Branch> = b
        .kids
        .iter()
        .filter_map(|k| match k {
            Syntax::Branch(l) if l.kind == Kind::Link => Some(l),
            _ => None,
        })
        .collect();
    let op = |l: &Branch| l.kids.iter().find(|k| !k.is_trivia()).map(|t| t.text(src));
    let first = links.first().and_then(|l| op(l));
    if matches!(first, Some("|>" | "<|")) && links.iter().all(|l| op(l) == first) {
        out.insert(b.from);
        out.extend(links.iter().map(|l| l.from));
    }
}

/// Where each `let` that is the body of another's `in` starts, into `out`.
fn chained_lets(s: &Syntax, out: &mut std::collections::HashSet<usize>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::LetE {
        for k in &b.kids {
            if let Syntax::Branch(body) = k {
                if body.kind == Kind::LetE {
                    out.insert(body.from);
                }
            }
        }
    }
    b.kids.iter().for_each(|k| chained_lets(k, out));
}

/// A pipe chain: the value, then its steps a level in (see [`pipes`]).
const PIPED: &[Elem] = &[Child(&[Kind::App], false), IndentBy(UNIT, &[Child(&[Kind::Link], true)])];
/// A step of a pipe chain: a space before it, or a break where the chain
/// breaks.
const PIPED_FORWARD: &[Elem] = &[NoGroup, LINE, Tok("|>"), Child(&[Kind::App], false)];
const PIPED_BACKWARD: &[Elem] = &[NoGroup, LINE, Tok("<|"), Child(&[Kind::App], false)];

/// The ends of the blocks laid out by their lines -- a `case`'s alternatives,
/// a `where`'s declarations, a handler's clauses -- after which what follows
/// has to start a line of its own, into `out`.
///
/// Layout closes such a block where a line starts to the left of its column,
/// and otherwise only at a `)`, a `]` or a `,` of a group opened before it (or,
/// for a `let`'s, at its `in`). Anything else written after the block on its
/// last line is read as part of the block's last item: `if c then case x of
/// Just y -> y else 1` reads the `else` as the alternative's. So a block
/// followed by anything else ends with a break, whatever the groups around it
/// would fit on a line, and formatting never changes what a program means.
fn closed_by_a_break(src: &str, tree: &Syntax, out: &mut std::collections::HashSet<*const Syntax>) {
    // every token, and the kind of the node it is in
    fn tokens<'t>(s: &'t Syntax, parent: Kind, out: &mut Vec<(&'t Syntax, Kind)>) {
        match s {
            Syntax::Leaf(l) if !l.kind.is_trivia() => out.push((s, parent)),
            Syntax::Leaf(_) => {}
            Syntax::Branch(b) => b.kids.iter().for_each(|k| tokens(k, b.kind, out)),
        }
    }
    let mut all = Vec::new();
    tokens(tree, tree.kind(), &mut all);
    for (i, (end, of)) in all.iter().enumerate() {
        if end.kind() != Kind::CloseLaid {
            continue;
        }
        // what follows the blocks that end here
        let closing = all[i + 1..].iter().take_while(|(t, _)| t.kind() == Kind::CloseLaid).count();
        let after = all.get(i + 1 + closing).map(|(t, _)| (t.kind(), t.text(src)));
        let closes = match after {
            // the end of the text, or of a line: the layout's `;`
            None | Some((Kind::LaidSep, _)) => true,
            Some((_, ")" | "]" | ",")) => true,
            Some((_, "in")) => *of == Kind::LetE && closing == 0,
            Some(_) => false,
        };
        if !closes {
            out.insert(*end as *const Syntax);
        }
    }
}

impl<'s> Style<'s> {
    /// The rule a node is set out by: its kind's, but for braces that give a
    /// record's fields their values and a constructor given its fields, which
    /// are set out as a record and a constructor are declared.
    fn rule_for(&self, b: &Branch) -> Option<&'static [Elem]> {
        let kids = || b.kids.iter().filter(|k| !k.is_trivia());
        match b.kind {
            Kind::LetE if self.chained.contains(&b.from) => Some(LET),
            Kind::Chain if self.piped.contains(&b.from) => Some(PIPED),
            Kind::Link if self.piped.contains(&b.from) => match kids().next().map(|t| t.text(self.src)) {
                Some("|>") => Some(PIPED_FORWARD),
                _ => Some(PIPED_BACKWARD),
            },
            Kind::Braced => {
                let valued = |k: &Syntax| match k {
                    Syntax::Branch(item) => item.kids.iter().any(|f| f.kind() == Kind::FieldValue),
                    Syntax::Leaf(_) => false,
                };
                kids().any(|k| k.kind() == Kind::BracedItem && valued(k)).then_some(FIELD_VALUES).or(rule_of(b.kind))
            }
            Kind::App => {
                let upper = |k: &Syntax| match k {
                    Syntax::Branch(name) if name.kind == Kind::Name => name.kids.iter().find(|t| !t.is_trivia()).is_some_and(|t| {
                        t.text(self.src).rsplit('.').next().is_some_and(|last| last.starts_with(char::is_uppercase))
                    }),
                    _ => false,
                };
                // a constructor and two fields at least: `.x` after an atom
                // is a field of it, not of the constructor
                let fields = kids().skip(1).filter(|k| k.kind() != Kind::DotA).count();
                let constructed = self.alone.contains(&b.from) && kids().next().is_some_and(upper) && fields >= 2;
                constructed.then_some(CONSTRUCTED).or(rule_of(b.kind))
            }
            kind => rule_of(kind),
        }
    }

    fn doc_of(&self, s: &Syntax, root: bool) -> Doc {
        match s {
            Syntax::Leaf(_) => doc::text(s.text(self.src)),
            Syntax::Branch(b) => match self.rule_for(b) {
                Some(elems) => self.ruled_doc(b, elems),
                None => {
                    let (d, n, _) = self.written_parts(b, root);
                    breaks_after(d, n)
                }
            },
        }
    }

    /// How far in the line of the text that `at` is on starts.
    fn indent_of_line(&self, at: usize) -> i64 {
        let bytes = self.src.as_bytes();
        let at = at.min(bytes.len());
        let start = bytes[..at].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        bytes[start..].iter().take_while(|&&b| b == b' ' || b == b'\t').count() as i64
    }

    /// `d` written next, which begins with `opens` breaks of its own. A line
    /// a rule broke to -- the layout's `;` before it, say -- or one that
    /// begins with a break of its own is set in as what is around it says. A
    /// line only the text broke to goes on with the one before: it is as far
    /// in from the node's first line as it was, and further in than that line
    /// by a level at least -- at its column, in a language whose layout is
    /// part of its meaning, it would be a new item.
    fn put(&self, w: &mut Writing, base: i64, opens: i64, d: Doc) {
        let n = (w.owed - w.broke - opens).max(0);
        let fresh = w.owed > 0 || w.broke > 0 || opens > 0;
        let set = if !fresh {
            w.cur
        } else if opens > 0 || w.asked || w.col < 0 {
            0
        } else {
            (w.col - base).max(if w.begun { UNIT } else { 0 })
        };
        let lead = if fresh {
            breaks_after(doc::nil(), n)
        } else {
            doc::text(if w.shown { &w.gap } else { "" })
        };
        w.doc = doc::append(w.doc.clone(), doc::nest(set, doc::append(lead, d)));
        w.owed = 0;
        w.asked = false;
        w.broke = 0;
        w.gap = String::new();
        w.col = -1;
        w.cur = set;
        w.shown = true;
        w.begun = true;
    }

    /// A node no rule is for, as it was written: its tokens and children in
    /// turn, a break where there was one -- and a blank line where there was
    /// -- and the spaces between as they were; but for the breaks it ends
    /// with: how many, for what holds it to write as a parting, and whether a
    /// rule asked for them. A line the text broke to is as far in from the
    /// line the node began on as it was, but for a child whose rule begins
    /// with a break, which its rule sets in.
    fn written_parts(&self, b: &Branch, root: bool) -> (Doc, i64, bool) {
        if self.as_written(b) {
            return self.verbatim(b);
        }
        let all = &b.kids;
        let base = self.indent_of_line(b.from);
        let blank = |c: &Syntax| c.is_trivia() && c.text(self.src).trim().is_empty();
        let (Some(first), Some(last)) = (all.iter().position(|c| !blank(c)), all.iter().rposition(|c| !blank(c))) else {
            return (doc::nil(), 0, false);
        };
        let mut w = Writing {
            doc: doc::nil(),
            owed: 0,
            asked: false,
            broke: 0,
            gap: String::new(),
            col: -1,
            cur: 0,
            shown: false,
            begun: false,
        };
        // after a `use`'s `@pub`, whose line the `use` goes on
        let mut joins = false;
        for c in &all[first..=last] {
            let joined = std::mem::replace(&mut joins, c.kind() == Kind::UseAttr);
            match c {
                _ if joined && blank(c) => w.gap = " ".to_string(),
                _ if c.is_trivia() => {
                    let t = c.text(self.src);
                    if !t.trim().is_empty() {
                        // A comment on a line of its own between two items
                        // is neither's: the next line is set in as it would be.
                        let (asked, begun) = (w.asked, w.begun);
                        w.begun = false;
                        self.put(&mut w, base, 0, doc::text(t.trim()));
                        w.asked = asked;
                        w.begun = begun;
                    } else {
                        let lines: Vec<&str> = t.split('\n').collect();
                        let n = 2.min(lines.len() as i64 - 1);
                        if n == 0 {
                            if w.owed <= 0 && w.broke <= 0 {
                                w.gap = t.to_string();
                            }
                        } else {
                            w.owed = w.owed.max(n);
                            w.gap = String::new();
                            w.col = lines[lines.len() - 1].len() as i64;
                        }
                    }
                }
                Syntax::Leaf(_) => {
                    let t = c.text(self.src);
                    if !t.is_empty() {
                        self.put(&mut w, base, 0, doc::text(t));
                    }
                    if self.breaks.contains(&(c as *const Syntax)) {
                        w.owed = w.owed.max(1);
                        w.asked = true;
                    }
                }
                Syntax::Branch(child) => match self.rule_for(child) {
                    None => {
                        let (d, n, a) = self.written_parts(child, false);
                        self.put(&mut w, base, 0, d);
                        w.owed = n;
                        w.asked = a;
                    }
                    Some(elems) => {
                        // What begins with a space or a break of its own, a
                        // data type's constructors, begins on a line of its
                        // own where the text broke before it (after a comment,
                        // it has to), and otherwise as its rule says.
                        let (lead, body, trail) = self.ruled_parts_after(child, elems, w.owed > 0);
                        if breaks_of(lead) > 0 {
                            w.owed = w.owed.max(breaks_of(lead));
                            w.asked = true;
                        }
                        match body {
                            Some((d, opens, closes)) => {
                                // A rule that is not a group of its own breaks
                                // with the group around it, and there is none
                                // here: it is one, so that `(Int -> Int)` is
                                // broken only if it does not fit.
                                let d = if elems.iter().any(|e| matches!(e, NoGroup)) { doc::group(d) } else { d };
                                // what begins with a space of its own, or a
                                // break, is written without the text's
                                if opens == LINING {
                                    w.gap = String::new();
                                }
                                self.put(&mut w, base, breaks_of(opens), d);
                                w.owed = breaks_of(trail);
                                w.asked = breaks_of(trail) > 0 || breaks_of(closes) > 0;
                                w.broke = breaks_of(closes);
                            }
                            None => {
                                if breaks_of(trail) > 0 {
                                    w.owed = w.owed.max(breaks_of(trail));
                                    w.asked = true;
                                }
                            }
                        }
                    }
                },
            }
        }
        let n = (w.owed - w.broke).max(0);
        // A comment that ends it is followed by a break, so that nothing
        // after the node is taken for part of the comment -- but not at the
        // end of the text.
        if all[last].is_trivia() && !root {
            (w.doc, n.max(1), w.asked)
        } else {
            (w.doc, n, w.asked)
        }
    }

    /// Whether a node is written exactly as it was: a string with holes in
    /// it, which a break anywhere in would end; a macro's call or a pattern
    /// macro's declaration, whose tokens are the macro's and not a term
    /// (setting them out as one could change what the macro is given, or
    /// what it reads them as); and an item that setting out would have
    /// changed the meaning of (see `format` in `lib.rs`).
    fn as_written(&self, b: &Branch) -> bool {
        match b.kind {
            Kind::InterpA | Kind::MacroCall | Kind::MacroDecl => true,
            Kind::Item => self.kept.contains(&b.from),
            _ => false,
        }
    }

    /// A node as it was written, byte for byte, but for how far in its lines
    /// after the first are: each as far further in than the line it starts
    /// on as it was, which keeps their places to one another, and so any
    /// block laid out by its lines inside it, whatever moves the line it
    /// starts on. It ends with a break if it ends with a comment.
    fn verbatim(&self, b: &Branch) -> (Doc, i64, bool) {
        fn leaves<'t>(s: &'t Syntax, out: &mut Vec<&'t crate::tree::Leaf>) {
            match s {
                Syntax::Leaf(l) => out.push(l),
                Syntax::Branch(b) => b.kids.iter().for_each(|k| leaves(k, out)),
            }
        }
        let mut all = Vec::new();
        b.kids.iter().for_each(|k| leaves(k, &mut all));
        let to = all.iter().map(|l| l.to).max().unwrap_or(b.from).max(b.from);
        let ends_with_a_comment = all.iter().rev().find(|l| l.to > l.from).is_some_and(|l| l.kind == Kind::Comment);
        let base = self.indent_of_line(b.from);
        let mut lines = self.src[b.from..to].split('\n');
        let first = doc::text(lines.next().unwrap_or("").trim_end());
        let rest = lines
            .map(|l| {
                let l = l.trim_end();
                let t = l.trim_start();
                (!t.is_empty()).then(|| ((l.len() - t.len()) as i64 - base, t.to_string()))
            })
            .collect();
        (doc::append(first, doc::lines(rest)), ends_with_a_comment as i64, false)
    }

    /// A rule's items as one document: a group, unless the rule says `NoGroup`.
    fn as_rule(&self, elems: &[Elem], items: &[Item]) -> Doc {
        if elems.iter().any(|e| matches!(e, NoGroup)) {
            assemble(items)
        } else {
            doc::group(assemble(items))
        }
    }

    fn ruled_doc(&self, b: &Branch, elems: &[Elem]) -> Doc {
        self.as_rule(elems, &self.ruled_items(b, elems))
    }

    /// A node as its rule lays it out, as what is around it sees it: the
    /// parting its rule begins with -- the strongest, if several -- what it
    /// writes, and the parting its rule ends with. A parting is `NONE` where
    /// there is none, and a node with nothing to write -- a layout `;` -- is
    /// its partings.
    fn ruled_parts(&self, b: &Branch, elems: &[Elem]) -> Parts {
        self.ruled_parts_after(b, elems, false)
    }

    /// The same, after a break if `broken`: a rule that begins with a space
    /// or a break of its own then begins with a break.
    fn ruled_parts_after(&self, b: &Branch, elems: &[Elem], broken: bool) -> Parts {
        let mut items = self.ruled_items(b, elems);
        if broken {
            if let Some(first) = items.iter_mut().find(|i| !matches!(i, Parting(_, 0))) {
                if let Parting(n @ LINING, _) = first {
                    *n = BREAKING;
                }
            }
        }
        let leading = items.iter().take_while(|i| matches!(i, Parting(_, 0))).count();
        let middle = &items[leading..];
        // What it ends with, at any level, parts it from what follows -- which
        // a break is set in as, whatever level it was written at.
        let trailing = middle.iter().rev().take_while(|i| matches!(i, Parting(..))).count();
        let inner = &middle[..middle.len() - trailing];
        let strongest = |is: &[Item]| {
            is.iter().fold(NONE, |m, i| match i {
                Parting(n, _) => m.max(*n),
                Written(..) => m.max(NONE),
            })
        };
        (
            strongest(&items[..leading]),
            (!inner.is_empty()).then(|| (self.as_rule(elems, inner), opening_of(inner), closing_of(inner))),
            strongest(&middle[middle.len() - trailing..]),
        )
    }

    fn ruled_items(&self, b: &Branch, elems: &[Elem]) -> Vec<Item> {
        let all = &b.kids;
        // Where each child that is not trivia is among them all.
        let places: Vec<usize> = (0..all.len()).filter(|&i| !all[i].is_trivia()).collect();
        let lv = leaves(elems);
        let found = self.match_leaves(all, &places, &lv);
        let ctx = Holding { all, places: &places, found: &found };
        let (mut items, _, taken) = self.items_of(&ctx, elems, 0, 0, -1);
        for j in (taken + 1)..places.len() as i64 {
            items.extend(self.kid_item(&ctx, 0, j as usize));
        }
        let last = places.last().map_or(0, |&p| p + 1);
        // Comments after a node's last child: each written, and a break after
        // it, so that nothing which follows is taken for part of it.
        for c in &all[last..] {
            let t = c.text(self.src).trim();
            if !t.is_empty() {
                items.push(Written(0, doc::text(t), NONE, NONE));
                items.push(Parting(BREAKING, 0));
            }
        }
        items
    }

    /// Each leaf against the children, from the first on: which of them it is
    /// -- the first and the last, or `None`.
    fn match_leaves(&self, all: &[Syntax], places: &[usize], leaves: &[Elem]) -> Vec<Option<(usize, usize)>> {
        let kid = |j: usize| places.get(j).map(|&p| &all[p]);
        let fits = |kinds: &[Kind], j: usize| kid(j).is_some_and(|c| kinds.contains(&c.kind()));
        let mut at = 0;
        leaves
            .iter()
            .map(|e| match e {
                Tok(t) => {
                    let found = (at..places.len())
                        .find(|&j| kid(j).is_some_and(|c| matches!(c, Syntax::Leaf(_)) && c.text(self.src) == *t))?;
                    at = found + 1;
                    Some((found, found))
                }
                Child(kinds, many) => {
                    if !fits(kinds, at) {
                        return None;
                    }
                    let first = at;
                    let mut last = at;
                    while *many && fits(kinds, last + 1) {
                        last += 1;
                    }
                    at = last + 1;
                    Some((first, last))
                }
                _ => None,
            })
            .collect()
    }

    /// The items of `es`, `level` columns in: `leaf` is how many leaves came
    /// before, and `taken` the last child written. A child the rule did not
    /// name is written before the next one it did, so nothing that was in the
    /// text is left out. Between two of the nodes a child that is many names,
    /// a blank line in the text is kept.
    fn items_of(&self, ctx: &Holding, es: &[Elem], level: i64, leaf: usize, taken: i64) -> (Vec<Item>, usize, i64) {
        let mut out = Vec::new();
        let (mut at, mut done) = (leaf, taken);
        for e in es {
            match e {
                Mark(strength) => out.push(Parting(*strength, level)),
                NoGroup => {}
                // nothing at all where it has nothing to write -- an empty
                // list -- not the partings around that nothing
                IndentBy(n, inner) => {
                    let (items, at2, done2) = self.items_of(ctx, inner, level + n, at, done);
                    if !items.iter().all(|i| matches!(i, Parting(..))) {
                        out.extend(items);
                    }
                    (at, done) = (at2, done2);
                }
                Align(inner) => {
                    let (items, at2, done2) = self.items_of(ctx, inner, 0, at, done);
                    (at, done) = (at2, done2);
                    let tail = items.iter().rev().take_while(|i| matches!(i, Parting(..))).count();
                    let (body, after) = items.split_at(items.len() - tail);
                    if !body.is_empty() {
                        out.push(Written(level, doc::align(assemble(body)), opening_of(body), NONE));
                    }
                    out.extend(after.iter().map(|i| match i {
                        Parting(n, _) => Parting(*n, level),
                        other => other.clone(),
                    }));
                }
                Group(inner) => {
                    let (items, at2, done2) = self.items_of(ctx, inner, 0, at, done);
                    (at, done) = (at2, done2);
                    // What it ends with parts it from what follows.
                    let tail = items.iter().rev().take_while(|i| matches!(i, Parting(..))).count();
                    let (body, after) = items.split_at(items.len() - tail);
                    if !body.is_empty() {
                        out.push(Written(level, doc::group(assemble(body)), opening_of(body), NONE));
                    }
                    out.extend(after.iter().map(|i| match i {
                        Parting(n, _) => Parting(*n, level),
                        other => other.clone(),
                    }));
                }
                Sep(_, how) => {
                    let found = ctx.found[at];
                    at += 1;
                    let Some((first, last)) = found else { continue };
                    for j in (done + 1)..first as i64 {
                        out.extend(self.kid_item(ctx, level, j as usize));
                    }
                    for j in first..=last {
                        let token = matches!(ctx.all[ctx.places[j]], Syntax::Leaf(_));
                        if j > first {
                            if !token && self.blank_before(ctx, j) {
                                out.push(Parting(BLANKING, level));
                            }
                            let parting = match how {
                                // `r.x` is one operand, a field of `r`
                                Separated::Lines if ctx.all[ctx.places[j]].kind() == Kind::DotA => TIGHTLY,
                                Separated::Lines => LINING,
                                Separated::Commas if token => TIGHTLY,
                                Separated::Commas => LINING,
                                Separated::Bars if token => LINING,
                                Separated::Bars => NONE,
                            };
                            if parting >= 0 {
                                out.push(Parting(parting, level));
                            }
                        }
                        self.put_kid(ctx, &mut out, level, j);
                    }
                    done = last as i64;
                }
                _ => {
                    let found = ctx.found[at];
                    at += 1;
                    let Some((first, last)) = found else { continue };
                    for j in (done + 1)..first as i64 {
                        out.extend(self.kid_item(ctx, level, j as usize));
                    }
                    for j in first..=last {
                        if j > first && self.blank_before(ctx, j) {
                            out.push(Parting(BLANKING, level));
                        }
                        self.put_kid(ctx, &mut out, level, j);
                    }
                    done = last as i64;
                }
            }
        }
        (out, at, done)
    }

    /// Child `j`'s items after `out`: a comment on the line of what is before
    /// it stays at that line's end, before the partings a rule put between
    /// the two.
    fn put_kid(&self, ctx: &Holding, out: &mut Vec<Item>, level: i64, j: usize) {
        let mut items = self.kid_item(ctx, level, j);
        if self.ends_line(ctx, j) && items.len() >= 2 {
            let partings = out.iter().rev().take_while(|i| matches!(i, Parting(..))).count();
            let at = out.len() - partings;
            out.splice(at..at, items.drain(..2));
        }
        out.extend(items);
    }

    /// Whether child `j` has a comment before it on the line of the child
    /// before it.
    fn ends_line(&self, ctx: &Holding, j: usize) -> bool {
        let (all, at) = (ctx.all, ctx.places[j]);
        let before = if j == 0 { 0 } else { ctx.places[j - 1] + 1 };
        let first = (before..at).find(|&i| !all[i].text(self.src).trim().is_empty());
        first.is_some_and(|i| j > 0 && !(before..i).any(|k| all[k].text(self.src).contains('\n')))
    }

    /// Whether the text between child `j` and the one before it has a blank line.
    fn blank_before(&self, ctx: &Holding, j: usize) -> bool {
        let from = ctx.places[j - 1] + 1;
        let text: String = ctx.all[from..ctx.places[j]].iter().map(|c| c.text(self.src)).collect();
        let pieces: Vec<&str> = text.split('\n').collect();
        pieces.len() > 2 && pieces[1..pieces.len() - 1].iter().any(|p| p.trim().is_empty())
    }

    /// Child `j`, with the comments written before it, each on a line of its
    /// own: the partings its rule begins and ends with, standing with those
    /// around it, and what it writes. A token with no text is nothing -- but
    /// the comments. A comment on the line of what is before it stays at that
    /// line's end, and a break follows it. Nothing written ends with a break:
    /// a break written at the end of something is set in as what follows it
    /// is, not as itself, so a break after it is a parting, which what follows
    /// sets in.
    fn kid_item(&self, ctx: &Holding, level: i64, j: usize) -> Vec<Item> {
        let all = ctx.all;
        let at = ctx.places[j];
        let before = if j == 0 { 0 } else { ctx.places[j - 1] + 1 };
        let found: Vec<(usize, &str)> = (before..at)
            .filter_map(|i| {
                let t = all[i].text(self.src).trim();
                (!t.is_empty()).then_some((i, t))
            })
            .collect();
        let ends_line = found.first().is_some_and(|&(i, _)| j > 0 && !(before..i).any(|k| all[k].text(self.src).contains('\n')));
        let mut items = Vec::new();
        if let (true, Some(&(_, t))) = (ends_line, found.first()) {
            items.push(Written(level, doc::text(t), NONE, NONE));
            items.push(Parting(BREAKING, level));
        }
        let comments: Vec<&str> = found.iter().skip(ends_line as usize).map(|&(_, t)| t).collect();
        let commented = |own: Doc| {
            comments.iter().rev().fold(own, |d, c| doc::append(doc::append(doc::text(c), doc::hardline()), d))
        };
        let only_comments = || -> Vec<Item> {
            if comments.is_empty() {
                return Vec::new();
            }
            let joined = comments.iter().skip(1).fold(doc::text(comments[0]), |acc, c| {
                doc::append(doc::append(acc, doc::hardline()), doc::text(c))
            });
            vec![Written(level, joined, NONE, NONE), Parting(BREAKING, level)]
        };
        match &all[at] {
            c @ Syntax::Leaf(_) => {
                let t = c.text(self.src);
                if t.is_empty() {
                    items.extend(only_comments());
                } else {
                    items.push(Written(level, commented(doc::text(t)), NONE, NONE));
                }
                if self.breaks.contains(&(c as *const Syntax)) {
                    items.push(Parting(BREAKING, level));
                }
            }
            Syntax::Branch(c) => match self.rule_for(c) {
                None => {
                    let (d, n, _) = self.written_parts(c, false);
                    items.push(Written(level, commented(d), NONE, NONE));
                    if n > 0 {
                        items.push(Parting(if n > 1 { BLANKING } else { BREAKING }, level));
                    }
                }
                Some(elems) => {
                    let (lead, body, trail) = self.ruled_parts(c, elems);
                    if lead >= 0 {
                        items.push(Parting(lead, level));
                    }
                    match body {
                        Some((d, opens, closes)) => {
                            let opening = if comments.is_empty() { opens } else { NONE };
                            items.push(Written(level, commented(d), opening, closes));
                        }
                        None => items.extend(only_comments()),
                    }
                    if trail >= 0 {
                        items.push(Parting(trail, level));
                    }
                }
            },
        }
        items
    }
}

/// A node's children, as the rule being read goes over them.
struct Holding<'t> {
    all: &'t [Syntax],
    places: &'t [usize],
    found: &'t [Option<(usize, usize)>],
}

/// The tokens and children a rule names, in order, through what encloses them.
fn leaves(es: &[Elem]) -> Vec<Elem> {
    es.iter()
        .flat_map(|e| match e {
            IndentBy(_, inner) | Align(inner) | Group(inner) => leaves(inner),
            Sep(kinds, _) => vec![Child(kinds, true)],
            Mark(_) | NoGroup => Vec::new(),
            other => vec![*other],
        })
        .collect()
}

/// The parting items begin with, of their own -- or `NONE`.
fn opening_of(items: &[Item]) -> i64 {
    match items.first() {
        Some(Parting(n, _)) => *n,
        Some(Written(_, _, o, _)) => *o,
        None => NONE,
    }
}

/// The parting items end with, of their own -- or `NONE`.
fn closing_of(items: &[Item]) -> i64 {
    match items.last() {
        Some(Parting(n, _)) => *n,
        Some(Written(_, _, _, c)) => *c,
        None => NONE,
    }
}

/// Items as one document: each at its column, a parting as what it is, and a
/// space between two written things nothing parts. Of several partings in a
/// row the strongest stands -- and of a parting and a break beside it that
/// something written begins or ends with of its own, what the stronger asks.
fn assemble(items: &[Item]) -> Doc {
    let (mut out, mut pending, mut level, mut closed) = (doc::nil(), NONE, 0, TIGHTLY);
    for item in items {
        match item {
            Parting(strength, at) => {
                pending = pending.max(*strength);
                level = *at;
            }
            Written(at, d, opens, closes) => {
                // What ended the last written thing is there only if it is a
                // break: a softer parting at the end of a group writes nothing.
                let beside = (*opens).max(if closed >= BREAKING { closed } else { NONE });
                // A break is set in as what follows it is, so the two are
                // nested together.
                let sep = if pending >= 0 {
                    besides(pending, beside)
                } else if closed >= 0 || *opens >= 0 {
                    doc::nil()
                } else {
                    doc::text(" ")
                };
                out = doc::append(out, doc::nest(*at, doc::append(sep, d.clone())));
                pending = NONE;
                level = 0;
                closed = *closes;
            }
        }
    }
    // A parting with nothing after it parts nothing -- unless it is a break
    // that was asked for.
    if pending >= BREAKING && closed < BREAKING {
        doc::append(out, doc::nest(level, doc::hardline()))
    } else {
        out
    }
}

/// A parting, where what is beside it begins or ends with one of its own,
/// `beside`: only what the parting asks for that that does not.
fn besides(pending: i64, beside: i64) -> Doc {
    if beside < 0 {
        parting_doc(pending)
    } else if pending <= beside {
        doc::nil()
    } else if pending >= BLANKING && beside >= BREAKING {
        doc::hardline()
    } else {
        parting_doc(pending)
    }
}

fn parting_doc(strength: i64) -> Doc {
    match strength {
        TIGHTLY => doc::nil(),
        CUTTING => doc::line_(),
        LINING => doc::line(),
        BREAKING => doc::hardline(),
        _ => doc::append(doc::hardline(), doc::hardline()),
    }
}

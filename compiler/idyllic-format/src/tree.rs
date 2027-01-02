//! A lossless tree of a program: every byte of the source is in it, spaces
//! and comments as trivia, and the three tokens layout inserts as tokens of
//! no text. The parser (`idyllic-parser`) keeps none of that, and a formatter
//! has to.
//!
//! This is front/'s grammar (`front/src/Syntax.mw`), rule for rule, and what
//! `syntax!` makes of it: a node for each rule that is not a choice of rules,
//! and each choice made by looking ahead. `Reader` follows it by hand. It
//! only ever reads a program the parser has accepted, so what it cannot read
//! it gives up on rather than reports.
//!
//! Trivia goes where Lingua puts it: before a node opens, into the node
//! around it, and otherwise into the node being read.

use idyllic_layout::LayoutOutput;
use idyllic_lexer::keyword::Soft;
use idyllic_lexer::{LexOutput, Token};

/// What a node or a token is, as far as a formatter's rules can tell. Every
/// rule of the grammar has a node; tokens are told apart only where a rule
/// names one by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Item,
    ModuleDecl,
    AttrLine,
    /// `@pub` on a `use`, in front of it: `@pub use M (x)`
    UseAttr,
    AttrArgs,
    AttrArg,
    AttrValue,
    Line,
    WhereClause,
    Effects,
    Plain,
    Guards,
    Guard,
    /// `with e`, and a block of the equations under it (docs/VIEWS.md)
    WithRhs,
    /// one of those equations
    WithClause,
    /// `...`: the equation above's patterns, again
    Ellipsis,
    /// `| p`, a pattern for what a `with` matches
    WithPat,
    WrittenSemi,
    LaidSemi,
    DataDecl,
    /// `Kind` in the grammar: a data type's `: Type`.
    DataKind,
    Ctors,
    Ctor,
    /// an attribute on a constructor, `@token("+")`, for a derive to read
    CtorAttr,
    PlainCtor,
    ParenCtor,
    CtorSigs,
    CtorSig,
    RecordDecl,
    FieldDecl,
    TraitDecl,
    InstanceDecl,
    InstanceName,
    EffectDecl,
    OpBlock,
    OpSig,
    OpAttr,
    EffectAlias,
    UseDecl,
    FixityDecl,
    FixityOp,
    BareOp,
    ParenOp,
    UseAlias,
    UseNames,
    UseName,
    Lam,
    LetE,
    CaseE,
    /// `cocase` and a block of alternatives, `D x -> e` (docs/CODATA.md)
    CocaseE,
    Alt,
    AltPlain,
    AltGuards,
    AltGuard,
    IfE,
    HandleE,
    Clause,
    ClauseParam,
    Op,
    Annot,
    Arrow,
    Constraint,
    Chain,
    Link,
    App,
    Name,
    AsTail,
    Number,
    StrLit,
    CharLit,
    Hole,
    GoalA,
    TypeA,
    InfA,
    OpName,
    Paren,
    BoxA,
    SeqA,
    SeqRest,
    Braced,
    BracedItem,
    FieldValue,
    BraceRest,
    EqField,
    TailTerm,
    BraceMore,
    FieldVal,
    RecordLit,
    DotA,
    AutoA,
    InterpA,
    InterpRest,
    InterpHole,
    EmptyRow,
    /// A macro's call, `name!(..)`, `name![..]` or `name!{..}`: its body is
    /// tokens for the macro, not a term, so it is kept as it was written
    /// (docs/MACROS.md).
    MacroCall,
    /// A pattern macro's declaration, `macro name where` and its rules, kept
    /// as it was written.
    MacroDecl,
    /// What [`read_lossy`] could not read as an item: its tokens as they
    /// are, up to the `;` (written or the layout's) or the block's close
    /// after it.
    Error,

    // tokens
    OpenBrace,
    OpenLaid,
    CloseBrace,
    CloseLaid,
    Comma,
    Semi,
    LaidSep,
    Lower,
    Upper,
    Instance,
    InstanceNamed,
    Other,
    Space,
    Comment,
}

impl Kind {
    pub fn is_trivia(self) -> bool {
        matches!(self, Kind::Space | Kind::Comment)
    }
}

/// A token, trivia among them, and the bytes it covers.
#[derive(Clone, Debug)]
pub struct Leaf {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug)]
pub struct Branch {
    pub kind: Kind,
    /// Where it opened: after the trivia before it, which is not its own.
    pub from: usize,
    pub kids: Vec<Syntax>,
}

#[derive(Clone, Debug)]
pub enum Syntax {
    Leaf(Leaf),
    Branch(Branch),
}

impl Syntax {
    pub fn kind(&self) -> Kind {
        match self {
            Syntax::Leaf(l) => l.kind,
            Syntax::Branch(b) => b.kind,
        }
    }

    pub fn is_trivia(&self) -> bool {
        self.kind().is_trivia()
    }

    /// A token's text; a node has none of its own here.
    pub fn text<'s>(&self, src: &'s str) -> &'s str {
        match self {
            Syntax::Leaf(l) => &src[l.from..l.to],
            Syntax::Branch(_) => "",
        }
    }
}

// ---------------------------------------------------------------------------
// Tokens and trivia
// ---------------------------------------------------------------------------

/// A token of the source in the order the tree reads them: `token` is
/// `None` for trivia.
struct Lexeme {
    token: Option<Token>,
    kind: Kind,
    from: usize,
    to: usize,
}

/// The source's spaces, line ends and comments: everything between the
/// lexer's tokens. A run of spaces and line ends is one piece, as a blank
/// line is read off its text.
fn trivia_of(src: &str, lexed: &LexOutput) -> Vec<Leaf> {
    fn spaced(out: &mut Vec<Leaf>, from: usize, to: usize) {
        match out.last_mut() {
            Some(last) if last.kind == Kind::Space && last.to == from => last.to = to,
            _ => out.push(Leaf { kind: Kind::Space, from, to }),
        }
    }
    // what lies between two tokens is on one line: some space, and perhaps a
    // comment to its end
    fn gap(src: &str, out: &mut Vec<Leaf>, from: usize, to: usize) {
        let comment = src[from..to].find("--").map_or(to, |at| from + at);
        if comment > from {
            spaced(out, from, comment);
        }
        if comment < to {
            out.push(Leaf { kind: Kind::Comment, from: comment, to });
        }
    }
    let mut out = Vec::new();
    let mut at = 0;
    for t in &lexed.tokens {
        gap(src, &mut out, at, t.span.start);
        if t.node == Token::Newline {
            spaced(&mut out, t.span.start, t.span.end);
        }
        at = t.span.end;
    }
    gap(src, &mut out, at, src.len());
    out
}

/// Where the line a token ends at `at` ends, for what follows it: past a
/// comment after it on that line, if there is one.
fn line_end(src: &str, trivia: &[Leaf], at: usize) -> usize {
    let starting = |at: usize| trivia.binary_search_by_key(&at, |t| t.from).ok().map(|i| &trivia[i]);
    let past = match starting(at) {
        Some(t) if t.kind == Kind::Space && !src[t.from..t.to].contains('\n') => t.to,
        _ => at,
    };
    match starting(past) {
        Some(t) if t.kind == Kind::Comment => t.to,
        _ => at,
    }
}

fn kind_of(t: &Token) -> Kind {
    match t {
        Token::LBrace => Kind::OpenBrace,
        Token::VLBrace => Kind::OpenLaid,
        Token::RBrace => Kind::CloseBrace,
        Token::VRBrace => Kind::CloseLaid,
        Token::Comma => Kind::Comma,
        Token::Semi => Kind::Semi,
        Token::VSemi => Kind::LaidSep,
        Token::LowerIdent(_) => Kind::Lower,
        Token::UpperIdent(_) => Kind::Upper,
        _ => Kind::Other,
    }
}

/// The laid-out tokens and the trivia as one run, in the order of the text.
///
/// A block's virtual close and `;` stand where the last token before them
/// ends (or a comment after it on its line), not where the next one starts:
/// the blank lines and comments after a block are around it, not in it, and
/// those between two items are before the second. An empty block's open moves
/// with its close, and a block's open that is not empty stands at its first
/// token, so that what is before that is before the block. A virtual token
/// comes before trivia that starts where it stands.
fn lexemes(src: &str, trivia: Vec<Leaf>, laid: &LayoutOutput) -> Vec<Lexeme> {
    // a negative number, `-1`, is one token, as the parser reads it
    let tokens = &idyllic_parser::negative_literals(&laid.tokens);
    let is_virtual = |t: &Token| matches!(t, Token::VLBrace | Token::VRBrace | Token::VSemi);
    // where the next real token starts: where a virtual one stands if it has
    // nothing to move back to
    let next_start = |i: usize| {
        if i == 0 {
            return 0;
        }
        tokens[i..].iter().find(|t| !is_virtual(&t.node)).map_or(src.len(), |t| t.span.start)
    };
    let mut placed: Vec<Lexeme> = Vec::with_capacity(tokens.len());
    let (mut last, mut movable) = (0, false);
    for (i, t) in tokens.iter().enumerate() {
        let at = |movable: bool| if movable { last } else { next_start(i) };
        let (from, to) = match t.node {
            Token::VRBrace | Token::VSemi => (at(movable), at(movable)),
            Token::VLBrace if tokens.get(i + 1).is_some_and(|n| n.node == Token::VRBrace) => (at(movable), at(movable)),
            Token::VLBrace => {
                movable = false;
                (at(false), at(false))
            }
            _ => {
                last = line_end(src, &trivia, t.span.end);
                movable = true;
                (t.span.start, t.span.end)
            }
        };
        placed.push(Lexeme { token: Some(t.node.clone()), kind: kind_of(&t.node), from, to });
    }
    // two runs, each in order; on a tie, the token first
    let mut out = Vec::with_capacity(placed.len() + trivia.len());
    let mut trivia = trivia.into_iter().peekable();
    for x in placed {
        while let Some(y) = trivia.next_if(|y| y.from < x.from) {
            out.push(Lexeme { token: None, kind: y.kind, from: y.from, to: y.to });
        }
        out.push(x);
    }
    out.extend(trivia.map(|y| Lexeme { token: None, kind: y.kind, from: y.from, to: y.to }));
    out
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// Reading stopped, at this byte: something the grammar has no rule for, or
/// one nested deeper than [`DEEPEST`].
pub type Read = Result<(), usize>;

/// How many nodes a token may be inside: what [`Reader`] recurses by, and
/// everything that walks the tree after it. [`read_lossy`] reads what the
/// parser has refused, or has not looked at, so the parser's limit on how
/// deep a program nests does not bound it. This is more than any program the
/// parser accepts has (a level of its [`LIMIT`](idyllic_parser::depth::LIMIT)
/// is about five nodes here, a hole's in a string), and less than half of what
/// overflows the 256 MB stack the compiler's threads have.
const DEEPEST: usize = 10 * idyllic_parser::depth::LIMIT;

struct Reader {
    lexemes: Vec<Lexeme>,
    /// Which lexemes are tokens, what a choice looks at, and where it is.
    tokens: Vec<usize>,
    pos: usize,
    /// The next lexeme to go into the tree.
    cursor: usize,
    /// The nodes open, innermost last.
    open: Vec<Branch>,
    offset: usize,
    /// How many `with`s deep the equation being read is: how many `| p`
    /// come after its patterns, before a guard's `|`
    with_depth: usize,
}

/// `src` as a tree, or the byte it could not be read past.
pub fn read(src: &str, lexed: &LexOutput, laid: &LayoutOutput) -> Result<Syntax, usize> {
    let lexemes = lexemes(src, trivia_of(src, lexed), laid);
    let tokens = (0..lexemes.len()).filter(|&i| lexemes[i].token.is_some()).collect();
    let mut r = Reader { lexemes, tokens, pos: 0, cursor: 0, open: Vec::new(), offset: 0, with_depth: 0 };
    r.file()?;
    // what is left, trailing space and comments, is the file's
    while r.cursor < r.lexemes.len() {
        r.take();
    }
    Ok(Syntax::Branch(r.open.pop().expect("the file's node stays open")))
}

/// `src` as a tree whatever is in it, and where reading stopped in each item
/// that could not be read: what `idyll tree` shows an editor of a file being
/// written. An item the grammar has no rule for is an [`Kind::Error`] node of
/// its tokens, up to the `;` or the close of the file's block after it, and
/// what comes after it is read on; so every byte of the source is still in
/// the tree, in order, however broken the program is. A program the parser
/// accepts is read as [`read`] reads it.
///
/// An item nested deeper than anything the parser accepts ([`DEEPEST`]) is an
/// error node too.
///
/// The layout leaves out a `}` that closes nothing, which is put back here as
/// an error token. And an item is also ended by a line that starts at the
/// column of the file's items, whatever brackets are open: a `(` not closed
/// takes no more than its own item with it.
pub fn read_lossy(src: &str, lexed: &LexOutput, laid: &LayoutOutput) -> (Syntax, Vec<usize>) {
    let is_virtual = |t: &Token| matches!(t, Token::VLBrace | Token::VRBrace | Token::VSemi);
    let kept: std::collections::HashSet<(usize, usize)> =
        laid.tokens.iter().filter(|t| !is_virtual(&t.node)).map(|t| (t.span.start, t.span.end)).collect();
    let mut left_out =
        lexed.tokens.iter().filter(|t| t.node != Token::Newline && !kept.contains(&(t.span.start, t.span.end))).peekable();
    let mut tokens = Vec::with_capacity(laid.tokens.len());
    for t in &laid.tokens {
        if !is_virtual(&t.node) {
            while let Some(gone) = left_out.next_if(|g| g.span.start < t.span.start) {
                tokens.push(idyllic_span::Spanned::new(Token::Error, gone.span));
            }
        }
        tokens.push(t.clone());
    }
    // what is left out after the last token goes before the virtual tokens
    // that end the file
    let mut at = tokens.len();
    while at > 0 && is_virtual(&tokens[at - 1].node) {
        at -= 1;
    }
    let rest: Vec<_> = left_out.map(|g| idyllic_span::Spanned::new(Token::Error, g.span)).collect();
    tokens.splice(at..at, rest);
    // where a line starts at the column of the file's items
    let mut starts = Vec::new();
    let (mut column, mut end) = (None, 0);
    for t in tokens.iter().filter(|t| !is_virtual(&t.node)) {
        let before = &src[end..t.span.start];
        if end == 0 || before.contains(['\n', '\r', '\x0c']) {
            let line = src[..t.span.start].rfind(['\n', '\r', '\x0c']).map_or(0, |i| i + 1);
            let col = t.span.start - line;
            if *column.get_or_insert(col) == col {
                starts.push(t.span.start);
            }
        }
        end = t.span.end;
    }
    let laid = LayoutOutput { tokens, errors: Vec::new() };
    let lexemes = lexemes(src, trivia_of(src, lexed), &laid);
    let tokens: Vec<usize> = (0..lexemes.len()).filter(|&i| lexemes[i].token.is_some()).collect();
    let mut r = Reader { lexemes, tokens, pos: 0, cursor: 0, open: Vec::new(), offset: 0, with_depth: 0 };
    let mut stuck = Vec::new();
    r.open.push(Branch { kind: Kind::File, from: 0, kids: Vec::new() });
    if r.at(Token::VLBrace) {
        r.advance();
    }
    loop {
        let read = match r.nth(0) {
            None => break,
            Some(Token::Semi) => r.node(Kind::WrittenSemi, |r| Ok(r.advance())),
            Some(Token::VSemi) => r.node(Kind::LaidSemi, |r| Ok(r.advance())),
            // the file's own close: the last token there is
            Some(Token::VRBrace) if r.pos + 1 == r.tokens.len() => {
                r.advance();
                break;
            }
            _ => {
                let (pos, cursor, offset, kids) = (r.pos, r.cursor, r.offset, r.open[0].kids.len());
                match r.item() {
                    Ok(()) => Ok(()),
                    Err(at) => {
                        // read again, as tokens: what was read of it is
                        // taken back, the kinds it gave its tokens too
                        stuck.push(at);
                        r.open.truncate(1);
                        r.open[0].kids.truncate(kids);
                        for l in &mut r.lexemes[cursor..r.cursor] {
                            if let Some(t) = &l.token {
                                l.kind = kind_of(t);
                            }
                        }
                        (r.pos, r.cursor, r.offset) = (pos, cursor, offset);
                        r.node(Kind::Error, |r| Ok(r.skip_item(&starts)))
                    }
                }
            }
        };
        read.expect("a separator, or an error node, is always read");
    }
    // what is left, trailing space and comments, is the file's
    while r.cursor < r.lexemes.len() {
        r.take();
    }
    (Syntax::Branch(r.open.pop().expect("the file's node stays open")), stuck)
}

fn is_virtual(t: &Token) -> bool {
    matches!(t, Token::VLBrace | Token::VRBrace | Token::VSemi)
}

impl Reader {
    /// The tokens of an item that cannot be read: at least one, and on up to
    /// the `;` or the block's close that ends it, past any brackets opened in
    /// it, or up to a line starting at one of `starts`.
    fn skip_item(&mut self, starts: &[usize]) {
        let mut depth = 0usize;
        let mut first = true;
        while let Some(t) = self.nth(0) {
            let from = self.lexemes[self.tokens[self.pos]].from;
            if !first && starts.binary_search(&from).is_ok() && !is_virtual(t) {
                break;
            }
            match t {
                Token::Semi | Token::VSemi | Token::RBrace | Token::VRBrace if depth == 0 && !first => break,
                Token::LBrace | Token::VLBrace | Token::LParen | Token::LBracket => depth += 1,
                Token::RBrace | Token::VRBrace | Token::RParen | Token::RBracket => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.advance();
            first = false;
        }
    }

    fn nth(&self, n: usize) -> Option<&Token> {
        self.tokens.get(self.pos + n).and_then(|&i| self.lexemes[i].token.as_ref())
    }

    fn at(&self, t: Token) -> bool {
        self.nth(0) == Some(&t)
    }

    fn nth_is(&self, n: usize, t: Token) -> bool {
        self.nth(n) == Some(&t)
    }

    fn nth_lower(&self, n: usize) -> bool {
        matches!(self.nth(n), Some(Token::LowerIdent(_)))
    }

    fn nth_upper(&self, n: usize) -> bool {
        matches!(self.nth(n), Some(Token::UpperIdent(_)))
    }

    /// An operator between operands: a symbol's, a name in backticks, or
    /// `and` and `or`.
    fn nth_op(&self, n: usize) -> bool {
        matches!(self.nth(n), Some(Token::OpIdent(_) | Token::ConOpIdent(_) | Token::BacktickIdent(_) | Token::And | Token::Or))
    }

    fn at_soft(&self, k: Soft) -> bool {
        matches!(self.nth(0), Some(Token::LowerIdent(w)) if w == k.word())
    }

    /// Where reading stopped.
    fn stuck(&self) -> usize {
        self.tokens.get(self.pos).map_or(self.offset, |&i| self.lexemes[i].from)
    }

    /// The next lexeme, into the node being read.
    fn take(&mut self) {
        let l = &self.lexemes[self.cursor];
        let leaf = Leaf { kind: l.kind, from: l.from, to: l.to };
        self.cursor += 1;
        self.offset = leaf.to;
        self.open.last_mut().expect("a node is open").kids.push(Syntax::Leaf(leaf));
    }

    fn trivia(&mut self) {
        while self.lexemes.get(self.cursor).is_some_and(|l| l.token.is_none()) {
            self.take();
        }
    }

    fn advance(&mut self) {
        self.trivia();
        self.take();
        self.pos += 1;
    }

    /// Take the next token, as a kind of its own by where it is.
    fn advance_as(&mut self, kind: Kind) {
        let i = self.tokens[self.pos];
        self.lexemes[i].kind = kind;
        self.advance();
    }

    fn expect(&mut self, t: Token) -> Read {
        if self.at(t) {
            self.advance();
            Ok(())
        } else {
            Err(self.stuck())
        }
    }

    fn expect_lower(&mut self) -> Read {
        if self.nth_lower(0) {
            self.advance();
            Ok(())
        } else {
            Err(self.stuck())
        }
    }

    fn expect_upper(&mut self) -> Read {
        if self.nth_upper(0) {
            self.advance();
            Ok(())
        } else {
            Err(self.stuck())
        }
    }

    fn node(&mut self, kind: Kind, body: impl FnOnce(&mut Self) -> Read) -> Read {
        if self.open.len() >= DEEPEST {
            return Err(self.stuck());
        }
        if !self.open.is_empty() {
            self.trivia();
        }
        self.open.push(Branch { kind, from: self.offset, kids: Vec::new() });
        body(self)?;
        let done = self.open.pop().expect("the node just opened");
        self.open.last_mut().expect("a node is open").kids.push(Syntax::Branch(done));
        Ok(())
    }

    fn file(&mut self) -> Read {
        self.open.push(Branch { kind: Kind::File, from: 0, kids: Vec::new() });
        self.expect(Token::VLBrace)?;
        self.entries(Self::item)?;
        self.expect(Token::VRBrace)
    }

    /// A block's items and what parts them, up to what closes it.
    fn entries(&mut self, item: fn(&mut Self) -> Read) -> Read {
        loop {
            match self.nth(0) {
                Some(Token::Semi) => self.node(Kind::WrittenSemi, |r| Ok(r.advance()))?,
                Some(Token::VSemi) => self.node(Kind::LaidSemi, |r| Ok(r.advance()))?,
                Some(Token::RBrace | Token::VRBrace) | None => return Ok(()),
                _ => item(self)?,
            }
        }
    }

    /// `open:("{" | "vlbrace") entries close:("}" | "vrbrace")`
    fn block(&mut self, item: fn(&mut Self) -> Read) -> Read {
        if !matches!(self.nth(0), Some(Token::LBrace | Token::VLBrace)) {
            return Err(self.stuck());
        }
        self.advance();
        self.entries(item)?;
        if !matches!(self.nth(0), Some(Token::RBrace | Token::VRBrace)) {
            return Err(self.stuck());
        }
        self.advance();
        Ok(())
    }

    // --- items ---

    fn item(&mut self) -> Read {
        self.node(Kind::Item, |r| {
            while r.at(Token::At) && r.nth_lower(1) {
                r.attribute(if r.at_pub_use() { Kind::UseAttr } else { Kind::AttrLine })?;
            }
            match r.nth(0) {
                Some(Token::Module) => r.module_decl(),
                Some(Token::Data | Token::Codata) => r.data_decl(),
                Some(Token::Effect) => r.effect_decl(),
                Some(Token::Use) => r.use_decl(),
                _ if r.macro_decl_at() => r.macro_decl(),
                _ if r.macro_call_at(0) && r.call_is_item() => r.macro_call(),
                _ if r.fixity_at() => r.fixity_decl(),
                _ if r.at_soft(Soft::Record) && r.nth_upper(1) => r.record_decl(),
                _ if r.at_soft(Soft::Trait) && (r.nth_upper(1) || r.wanting_at()) => r.trait_decl(),
                _ if r.at_soft(Soft::Instance) && (r.nth_upper(1) || r.nth_lower(1) || r.wanting_at()) => r.instance_decl(),
                _ => r.line(),
            }
        })
    }

    /// Whether a trait's or an instance's head starts with what it wants in
    /// parentheses, `trait (Eq a, Show a) => Key a where`: a `where` comes
    /// before any `=`, as it does not in an equation of a function that is
    /// called `trait`, `trait (Just x) = ..`.
    fn wanting_at(&self) -> bool {
        self.nth_is(1, Token::LParen)
            && (2..)
                .map_while(|n| self.nth(n))
                .find(|t| matches!(t, Token::Where | Token::Eq | Token::Semi | Token::VSemi | Token::RBrace | Token::VRBrace))
                .is_some_and(|t| *t == Token::Where)
    }

    /// Whether a macro's call starts `n` tokens ahead: a name touching a `!`
    /// before an opening bracket, as the compiler finds them
    /// (`compiler/idyllic/src/macros.rs`, `calls_in`).
    fn macro_call_at(&self, n: usize) -> bool {
        let touching = match (self.tokens.get(self.pos + n), self.tokens.get(self.pos + n + 1)) {
            (Some(&a), Some(&b)) => self.lexemes[a].to == self.lexemes[b].from,
            _ => false,
        };
        matches!(self.nth(n), Some(Token::LowerIdent(_) | Token::QualLower(_)))
            && self.nth_is(n + 1, Token::Bang)
            && touching
            && matches!(self.nth(n + 2), Some(Token::LParen | Token::LBracket | Token::LBrace))
    }

    /// Whether the call that starts here is the whole of its item: what
    /// follows its closing bracket ends the item.
    fn call_is_item(&self) -> bool {
        let mut depth = 0usize;
        let mut n = 2;
        while let Some(t) = self.nth(n) {
            match t {
                Token::LParen | Token::LBracket | Token::LBrace => depth += 1,
                Token::RParen | Token::RBracket | Token::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(self.nth(n + 1), None | Some(Token::Semi | Token::VSemi | Token::RBrace | Token::VRBrace));
                    }
                }
                _ => {}
            }
            n += 1;
        }
        false
    }

    /// A macro's call: the name, the `!`, and every token to the bracket that
    /// closes the one after it, the layout's among them.
    fn macro_call(&mut self) -> Read {
        self.node(Kind::MacroCall, |r| {
            r.advance();
            r.advance();
            let mut depth = 0usize;
            loop {
                match r.nth(0) {
                    None => return Err(r.stuck()),
                    Some(Token::LParen | Token::LBracket | Token::LBrace) => depth += 1,
                    Some(Token::RParen | Token::RBracket | Token::RBrace) => depth -= 1,
                    _ => {}
                }
                r.advance();
                if depth == 0 {
                    return Ok(());
                }
            }
        })
    }

    /// Whether a pattern macro's declaration starts here: `macro name where`
    /// and a block laid out by its lines.
    fn macro_decl_at(&self) -> bool {
        self.at_soft(Soft::Macro) && self.nth_lower(1) && self.nth_is(2, Token::Where) && self.nth_is(3, Token::VLBrace)
    }

    /// `macro name where` and its rules, to the layout's close of their block.
    fn macro_decl(&mut self) -> Read {
        self.node(Kind::MacroDecl, |r| {
            r.advance();
            r.advance();
            r.advance();
            let mut depth = 0usize;
            loop {
                match r.nth(0) {
                    None => return Err(r.stuck()),
                    Some(Token::VLBrace) => depth += 1,
                    Some(Token::VRBrace) => depth -= 1,
                    _ => {}
                }
                r.advance();
                if depth == 0 {
                    return Ok(());
                }
            }
        })
    }

    fn module_decl(&mut self) -> Read {
        self.node(Kind::ModuleDecl, |r| {
            r.advance();
            r.expect_upper()?;
            r.expect(Token::Where)?;
            r.block(Self::item)
        })
    }

    fn attr_line(&mut self) -> Read {
        self.attribute(Kind::AttrLine)
    }

    fn attribute(&mut self, kind: Kind) -> Read {
        self.node(kind, |r| {
            r.advance();
            r.advance();
            if r.at(Token::LParen) {
                r.attr_args()?;
            }
            if matches!(r.nth(0), Some(Token::Semi | Token::VSemi)) {
                r.advance();
            }
            Ok(())
        })
    }

    fn attr_args(&mut self) -> Read {
        self.node(Kind::AttrArgs, |r| {
            r.advance();
            if !r.at(Token::RParen) {
                r.attr_arg()?;
                while r.at(Token::Comma) {
                    r.advance();
                    r.attr_arg()?;
                }
            }
            r.expect(Token::RParen)
        })
    }

    /// A literal (`@token("+")`), `name`, `Mod.Name` (`@derive(Scythe.Lexer)`), `name = Ctor`, `name = "text"`
    /// (`@cfg(os = "linux")`), or `name(args)` (`@cfg(all(unix, not(test)))`).
    fn attr_arg(&mut self) -> Read {
        self.node(Kind::AttrArg, |r| {
            // a word (`@pub(pkg)`, `@seq(nil = ..)`), or a literal, which a
            // derive reads (`@token("+")`)
            let literal = matches!(r.nth(0), Some(Token::Str(_) | Token::Int(_) | Token::Char(_) | Token::Float(_)));
            let path = matches!(r.nth(0), Some(Token::QualUpper(_)));
            if !r.nth_lower(0) && !r.nth_upper(0) && !path && !literal {
                return Err(r.stuck());
            }
            r.advance();
            if r.at(Token::Eq) {
                r.node(Kind::AttrValue, |r| {
                    r.advance();
                    if matches!(r.nth(0), Some(Token::Str(_))) {
                        r.advance();
                        Ok(())
                    } else {
                        r.ctor_name()
                    }
                })?;
            } else if r.at(Token::LParen) {
                r.attr_args()?;
            }
            Ok(())
        })
    }

    /// Whether a `@cfg(..)` starts here: what a field or an operation may
    /// have before it (a constructor's attributes are [`Self::ctor_attrs`]).
    fn at_cfg(&self) -> bool {
        self.at(Token::At) && matches!(self.nth(1), Some(Token::LowerIdent(w)) if w == "cfg")
    }

    /// `@cfg(..)` on a part of a declaration, on a line of its own.
    fn cfg_lines(&mut self) -> Read {
        while self.at_cfg() {
            self.attr_line()?;
        }
        Ok(())
    }

    /// An equation, a signature, or the program's expression. One in a
    /// `let` or a `where` has its attributes in it, `@terminating` over its
    /// signature (a top-level one's are its item's).
    fn line(&mut self) -> Read {
        self.node(Kind::Line, |r| {
            while r.at(Token::At) && r.nth_lower(1) {
                r.attr_line()?;
            }
            r.term()?;
            if r.at(Token::Bang) {
                r.effects()?;
            }
            r.rhs()
        })
    }

    /// An equation under a `with`: `...` or the equation's own patterns,
    /// a `| p` for each `with` it is under (one, after `...`), and a
    /// right-hand side.
    fn with_clause(&mut self) -> Read {
        self.node(Kind::WithClause, |r| {
            let bars = if matches!(r.nth(0), Some(Token::OpIdent(s)) if s == "...") {
                r.node(Kind::Ellipsis, |r| Ok(r.advance()))?;
                1
            } else {
                r.term()?;
                r.with_depth
            };
            for _ in 0..bars {
                r.node(Kind::WithPat, |r| {
                    r.expect(Token::Bar)?;
                    r.chain()
                })?;
            }
            r.rhs()
        })
    }

    /// What an equation gives: `= e`, guards, `with e` and its equations, or
    /// nothing (a signature, or `impossible`); then perhaps a `where`.
    fn rhs(&mut self) -> Read {
        let r = self;
        {
            if r.at(Token::With) {
                r.node(Kind::WithRhs, |r| {
                    r.advance();
                    r.term()?;
                    r.with_depth += 1;
                    let read = r.block(Self::with_clause);
                    r.with_depth -= 1;
                    read
                })
            } else if r.at(Token::Eq) {
                r.node(Kind::Plain, |r| {
                    r.advance();
                    r.term()
                })
            } else if r.at(Token::Bar) {
                r.node(Kind::Guards, |r| {
                    while r.at(Token::Bar) {
                        r.node(Kind::Guard, |r| {
                            r.advance();
                            r.term()?;
                            r.expect(Token::Eq)?;
                            r.term()
                        })?;
                    }
                    Ok(())
                })
            } else {
                Ok(())
            }?;
            // `where`, and a block of declarations
            if r.at(Token::Where) {
                r.node(Kind::WhereClause, |r| {
                    r.advance();
                    r.block(Self::line)
                })?;
            }
            Ok(())
        }
    }

    fn effects(&mut self) -> Read {
        self.node(Kind::Effects, |r| {
            r.advance();
            r.row()
        })
    }

    fn row(&mut self) -> Read {
        if self.at(Token::LBrace) && self.nth_is(1, Token::RBrace) {
            self.node(Kind::EmptyRow, |r| {
                r.advance();
                r.advance();
                Ok(())
            })
        } else {
            self.app()
        }
    }

    fn atoms(&mut self) -> Read {
        while self.atom_at(0) {
            self.atom()?;
        }
        Ok(())
    }

    fn data_decl(&mut self) -> Read {
        self.node(Kind::DataDecl, |r| {
            r.advance();
            r.expect_upper()?;
            r.atoms()?;
            if r.at(Token::Colon) {
                r.node(Kind::DataKind, |r| {
                    r.advance();
                    r.term()
                })?;
            }
            if r.at(Token::Eq) {
                r.node(Kind::Ctors, |r| {
                    r.advance();
                    r.ctor()?;
                    while r.at(Token::Bar) {
                        r.advance();
                        r.ctor()?;
                    }
                    Ok(())
                })?;
            } else if r.at(Token::Where) {
                r.node(Kind::CtorSigs, |r| {
                    r.advance();
                    r.block(Self::ctor_sig)
                })?;
            }
            Ok(())
        })
    }

    fn ctor(&mut self) -> Read {
        self.node(Kind::Ctor, |r| {
            r.ctor_attrs()?;
            r.ctor_name()?;
            r.atoms()
        })
    }

    /// `@token("+") @skip`, `@cfg(fast)`, in front of a constructor: each a
    /// `CtorAttr` on the constructor's line, or an `AttrLine` where it is on
    /// a line of its own in a block of signatures (the layout's `;` after it)
    fn ctor_attrs(&mut self) -> Read {
        while self.at(Token::At) && self.nth_lower(1) {
            if self.attr_alone() {
                self.attr_line()?;
                continue;
            }
            self.node(Kind::CtorAttr, |r| {
                r.advance();
                r.advance();
                if r.at(Token::LParen) {
                    r.attr_args()?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Whether the attribute that starts here, `@name` or `@name(..)`, has
    /// a `;` after it, written or the layout's.
    fn attr_alone(&self) -> bool {
        self.after_attr().is_some_and(|i| matches!(self.nth(i), Some(Token::Semi | Token::VSemi)))
    }

    /// Whether the attribute that starts here is the `@pub` of a `use`,
    /// which may be on the line under it, though with no comment between.
    fn at_pub_use(&self) -> bool {
        let publicly = matches!(self.nth(1), Some(Token::LowerIdent(w)) if w == "pub");
        let Some(mut i) = self.after_attr().filter(|_| publicly) else { return false };
        while matches!(self.nth(i), Some(Token::Semi | Token::VSemi)) {
            i += 1;
        }
        let Some(&the_use) = self.tokens.get(self.pos + i).filter(|_| self.nth_is(i, Token::Use)) else { return false };
        !self.lexemes[self.tokens[self.pos]..the_use].iter().any(|l| l.kind == Kind::Comment)
    }

    /// How far on what follows the attribute that starts here is.
    fn after_attr(&self) -> Option<usize> {
        let mut i = 2;
        if self.nth_is(i, Token::LParen) {
            let mut depth = 0;
            loop {
                match self.nth(i) {
                    Some(Token::LParen) => depth += 1,
                    Some(Token::RParen) => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    None => return None,
                    _ => {}
                }
                i += 1;
            }
            i += 1;
        }
        Some(i)
    }

    fn ctor_name(&mut self) -> Read {
        if self.at(Token::LParen) {
            self.node(Kind::ParenCtor, |r| {
                r.advance();
                if !r.nth_upper(0) && !matches!(r.nth(0), Some(Token::ConOpIdent(_))) {
                    return Err(r.stuck());
                }
                r.advance();
                r.expect(Token::RParen)
            })
        } else {
            self.node(Kind::PlainCtor, Self::expect_upper)
        }
    }

    fn ctor_sig(&mut self) -> Read {
        self.node(Kind::CtorSig, |r| {
            r.ctor_attrs()?;
            r.ctor_name()?;
            r.expect(Token::Colon)?;
            r.term()
        })
    }

    fn record_decl(&mut self) -> Read {
        self.node(Kind::RecordDecl, |r| {
            r.advance();
            r.expect_upper()?;
            r.atoms()?;
            r.expect(Token::Eq)?;
            r.expect(Token::LBrace)?;
            if r.nth_lower(0) || r.at_cfg() {
                r.field_decl()?;
                while r.at(Token::Comma) && (r.nth_lower(1) || r.nth_is(1, Token::At)) {
                    r.advance();
                    r.field_decl()?;
                }
                if r.at(Token::Comma) {
                    r.advance();
                }
            }
            r.expect(Token::RBrace)
        })
    }

    fn field_decl(&mut self) -> Read {
        self.node(Kind::FieldDecl, |r| {
            r.cfg_lines()?;
            r.expect_lower()?;
            r.expect(Token::Colon)?;
            r.term()
        })
    }

    fn trait_decl(&mut self) -> Read {
        self.node(Kind::TraitDecl, |r| {
            r.advance();
            r.term()?;
            r.expect(Token::Where)?;
            r.block(Self::line)
        })
    }

    fn instance_decl(&mut self) -> Read {
        self.node(Kind::InstanceDecl, |r| {
            r.advance_as(if r.nth_lower(1) { Kind::InstanceNamed } else { Kind::Instance });
            if r.nth_lower(0) && r.nth_is(1, Token::Colon) {
                r.node(Kind::InstanceName, |r| {
                    r.advance();
                    r.advance();
                    Ok(())
                })?;
            }
            r.term()?;
            r.expect(Token::Where)?;
            r.block(Self::line)
        })
    }

    fn effect_decl(&mut self) -> Read {
        self.node(Kind::EffectDecl, |r| {
            r.advance();
            r.expect_upper()?;
            r.atoms()?;
            if r.at(Token::Where) {
                r.node(Kind::OpBlock, |r| {
                    r.advance();
                    r.block(Self::op_sig)
                })
            } else if r.at(Token::Eq) {
                r.node(Kind::EffectAlias, |r| {
                    r.advance();
                    r.row()
                })
            } else {
                Err(r.stuck())
            }
        })
    }

    fn op_sig(&mut self) -> Read {
        self.node(Kind::OpSig, |r| {
            r.cfg_lines()?;
            if r.at(Token::At) {
                r.node(Kind::OpAttr, |r| {
                    r.advance();
                    r.expect_lower()
                })?;
            }
            r.expect_lower()?;
            r.expect(Token::Colon)?;
            r.term()
        })
    }

    fn use_decl(&mut self) -> Read {
        self.node(Kind::UseDecl, |r| {
            r.advance();
            if !r.nth_upper(0) && !matches!(r.nth(0), Some(Token::QualUpper(_))) {
                return Err(r.stuck());
            }
            r.advance();
            if matches!(r.nth(0), Some(Token::OpIdent(_))) {
                r.advance();
            }
            if r.nth_lower(0) {
                r.node(Kind::UseAlias, |r| {
                    r.advance();
                    r.expect_upper()
                })?;
            }
            if r.at(Token::LParen) {
                r.node(Kind::UseNames, |r| {
                    r.advance();
                    if !r.at(Token::RParen) {
                        r.use_name()?;
                        while r.at(Token::Comma) {
                            r.advance();
                            r.use_name()?;
                        }
                    }
                    r.expect(Token::RParen)
                })?;
            }
            Ok(())
        })
    }

    /// Whether a fixity declaration starts here: `infixl` before a number.
    fn fixity_at(&self) -> bool {
        [Soft::Infixl, Soft::Infixr, Soft::Infix].iter().any(|k| self.at_soft(*k)) && matches!(self.nth(1), Some(Token::Int(_)))
    }

    /// `infixl 6 <+>, (<->)`
    fn fixity_decl(&mut self) -> Read {
        self.node(Kind::FixityDecl, |r| {
            r.advance();
            r.advance();
            r.fixity_op()?;
            while r.at(Token::Comma) {
                r.advance();
                r.fixity_op()?;
            }
            Ok(())
        })
    }

    fn fixity_op(&mut self) -> Read {
        self.node(Kind::FixityOp, |r| {
            if r.at(Token::LParen) {
                r.node(Kind::ParenOp, |r| {
                    r.advance();
                    if !r.nth_op(0) {
                        return Err(r.stuck());
                    }
                    r.advance();
                    r.expect(Token::RParen)
                })
            } else if r.nth_op(0) {
                r.node(Kind::BareOp, |r| Ok(r.advance()))
            } else {
                Err(r.stuck())
            }
        })
    }

    fn use_name(&mut self) -> Read {
        self.node(Kind::UseName, |r| {
            if r.at(Token::LParen) {
                r.advance();
                if !r.nth_op(0) {
                    return Err(r.stuck());
                }
                r.advance();
                r.expect(Token::RParen)
            } else if r.nth_lower(0) || r.nth_upper(0) {
                r.advance();
                Ok(())
            } else {
                Err(r.stuck())
            }
        })
    }

    // --- terms ---

    fn term(&mut self) -> Read {
        match self.nth(0) {
            Some(Token::BackSlash) => self.node(Kind::Lam, |r| {
                r.advance();
                r.atom()?;
                r.atoms()?;
                r.expect(Token::RArrow)?;
                r.term()
            }),
            Some(Token::Let) => self.node(Kind::LetE, |r| {
                r.advance();
                r.block(Self::line)?;
                r.expect(Token::In)?;
                r.term()
            }),
            Some(Token::Case) => self.node(Kind::CaseE, |r| {
                r.advance();
                r.term()?;
                r.expect(Token::Of)?;
                r.block(Self::alt)
            }),
            // (an empty one, `cocase {}`, at the end of a line or of the file:
            // the layout opens no block for it there)
            Some(Token::Cocase) => self.node(Kind::CocaseE, |r| {
                r.advance();
                match r.nth(0) {
                    Some(Token::LBrace | Token::VLBrace) => r.block(Self::alt),
                    _ => Ok(()),
                }
            }),
            Some(Token::If) => self.node(Kind::IfE, |r| {
                r.advance();
                r.term()?;
                r.expect(Token::Then)?;
                r.term()?;
                r.expect(Token::Else)?;
                r.term()
            }),
            Some(Token::Handle) => self.node(Kind::HandleE, |r| {
                r.advance();
                r.term()?;
                r.expect(Token::With)?;
                r.block(Self::clause)
            }),
            _ => self.op(),
        }
    }

    fn alt(&mut self) -> Read {
        self.node(Kind::Alt, |r| {
            r.chain()?;
            if r.at(Token::RArrow) {
                r.node(Kind::AltPlain, |r| {
                    r.advance();
                    r.term()
                })
            } else if r.at(Token::Bar) {
                r.node(Kind::AltGuards, |r| {
                    while r.at(Token::Bar) {
                        r.node(Kind::AltGuard, |r| {
                            r.advance();
                            r.chain()?;
                            r.expect(Token::RArrow)?;
                            r.term()
                        })?;
                    }
                    Ok(())
                })
            } else {
                Ok(())
            }
        })
    }

    fn clause(&mut self) -> Read {
        self.node(Kind::Clause, |r| {
            r.expect_lower()?;
            // a name, `_`, or one annotated, `(x : [0] a)`
            while r.nth_lower(0) || r.at(Token::Underscore) || r.at(Token::LParen) {
                if r.at(Token::LParen) {
                    r.atom()?;
                } else {
                    r.node(Kind::ClauseParam, |r| Ok(r.advance()))?;
                }
            }
            r.expect(Token::RArrow)?;
            r.term()
        })
    }

    /// A chain of operators, then perhaps an annotation or an arrow.
    fn op(&mut self) -> Read {
        self.node(Kind::Op, |r| {
            r.chain()?;
            match r.nth(0) {
                Some(Token::Colon) => r.node(Kind::Annot, |r| {
                    r.advance();
                    r.term()
                }),
                Some(Token::RArrow) => r.arrow(Kind::Arrow),
                Some(Token::RFatArrow) => r.arrow(Kind::Constraint),
                _ => Ok(()),
            }
        })
    }

    fn arrow(&mut self, kind: Kind) -> Read {
        self.node(kind, |r| {
            r.advance();
            r.term()?;
            if r.at(Token::Bang) {
                r.effects()?;
            }
            Ok(())
        })
    }

    fn chain(&mut self) -> Read {
        self.node(Kind::Chain, |r| {
            r.app()?;
            // an operator with nothing to take is not a link: the `:?` of `${x:?}`
            while r.nth_op(0) && r.atom_at(1) {
                r.node(Kind::Link, |r| {
                    r.advance();
                    r.app()
                })?;
            }
            Ok(())
        })
    }

    fn app(&mut self) -> Read {
        self.node(Kind::App, |r| {
            r.atom()?;
            r.atoms()
        })
    }

    /// Whether an atom begins `n` tokens ahead.
    fn atom_at(&self, mut n: usize) -> bool {
        while self.nth_is(n, Token::Period) {
            n += 1;
        }
        match self.nth(n) {
            Some(
                Token::LowerIdent(_)
                | Token::UpperIdent(_)
                | Token::QualUpper(_)
                | Token::QualLower(_)
                | Token::Int(_)
                | Token::Float(_)
                | Token::Str(_)
                | Token::Char(_)
                | Token::Underscore
                | Token::Goal(_)
                | Token::Type
                | Token::Infinity
                | Token::LParen
                | Token::LBracket
                | Token::InterpStart(_),
            ) => true,
            Some(Token::Hash) => self.nth_is(n + 1, Token::LBracket),
            Some(Token::LBrace) => !self.nth_is(n + 1, Token::RBrace),
            Some(Token::At) => self.nth_is(n + 1, Token::LBrace),
            _ => false,
        }
    }

    fn atom(&mut self) -> Read {
        match self.nth(0) {
            _ if self.macro_call_at(0) => self.macro_call(),
            Some(Token::LowerIdent(_) | Token::QualLower(_)) => self.name(),
            Some(Token::UpperIdent(_) | Token::QualUpper(_)) => {
                // `T {}` is a record; `T { x = 1 }` a name and braces, which
                // are read as the record's fields after (as front/ reads them)
                let record = self.nth_is(1, Token::LBrace) && self.nth_is(2, Token::RBrace);
                if record {
                    self.record_lit()
                } else {
                    self.name()
                }
            }
            Some(Token::Int(_) | Token::Float(_)) => self.node(Kind::Number, |r| Ok(r.advance())),
            Some(Token::Str(_)) => self.node(Kind::StrLit, |r| Ok(r.advance())),
            Some(Token::Char(_)) => self.node(Kind::CharLit, |r| Ok(r.advance())),
            Some(Token::Underscore) => self.node(Kind::Hole, |r| Ok(r.advance())),
            Some(Token::Goal(_)) => self.node(Kind::GoalA, |r| Ok(r.advance())),
            Some(Token::Type) => self.node(Kind::TypeA, |r| Ok(r.advance())),
            Some(Token::Infinity) => self.node(Kind::InfA, |r| Ok(r.advance())),
            // `(+)`, or a section, `(+ 1)`
            Some(Token::LParen) if self.nth_op(1) => self.node(Kind::OpName, |r| {
                r.advance();
                r.advance();
                if !r.at(Token::RParen) {
                    r.term()?;
                }
                r.expect(Token::RParen)
            }),
            // `(e)`, a tuple, or a section, `(1 +)`
            Some(Token::LParen) => self.node(Kind::Paren, |r| {
                r.advance();
                if !r.at(Token::RParen) {
                    r.term()?;
                    while r.at(Token::Comma) {
                        r.advance();
                        r.term()?;
                    }
                    if r.nth_op(0) {
                        r.advance();
                    }
                }
                r.expect(Token::RParen)
            }),
            Some(Token::LBracket) => self.node(Kind::BoxA, |r| {
                r.advance();
                if !r.at(Token::RBracket) {
                    r.term()?;
                }
                r.expect(Token::RBracket)
            }),
            Some(Token::Hash) => self.node(Kind::SeqA, |r| {
                r.advance();
                r.expect(Token::LBracket)?;
                if !matches!(r.nth(0), Some(Token::RBracket | Token::Comma | Token::Semi)) {
                    r.term()?;
                }
                while matches!(r.nth(0), Some(Token::Comma | Token::Semi)) {
                    r.node(Kind::SeqRest, |r| {
                        r.advance();
                        if !matches!(r.nth(0), Some(Token::RBracket | Token::Comma | Token::Semi)) {
                            r.term()?;
                        }
                        Ok(())
                    })?;
                }
                r.expect(Token::RBracket)
            }),
            Some(Token::LBrace) => self.node(Kind::Braced, |r| {
                r.advance();
                r.braced_item()?;
                while r.at(Token::Comma) {
                    r.advance();
                    r.braced_item()?;
                }
                // a record update's fields, the first with its `=`, or a pun
                // with more after it; or a row's tail
                if r.at(Token::Bar) {
                    r.node(Kind::BraceRest, |r| {
                        r.advance();
                        if r.nth_lower(0) && r.nth_is(1, Token::Eq) {
                            r.node(Kind::EqField, |r| {
                                r.advance();
                                r.advance();
                                r.term()
                            })?;
                        } else {
                            r.node(Kind::TailTerm, |r| r.term())?;
                        }
                        while r.at(Token::Comma) && r.nth_lower(1) {
                            r.node(Kind::BraceMore, |r| {
                                r.advance();
                                r.field_val()
                            })?;
                        }
                        if r.at(Token::Comma) {
                            r.advance();
                        }
                        Ok(())
                    })?;
                }
                r.expect(Token::RBrace)
            }),
            Some(Token::Period) => self.node(Kind::DotA, |r| {
                r.advance();
                r.atom()
            }),
            Some(Token::At) => self.node(Kind::AutoA, |r| {
                r.advance();
                r.expect(Token::LBrace)?;
                r.term()?;
                r.expect(Token::RBrace)
            }),
            Some(Token::InterpStart(_)) => self.node(Kind::InterpA, |r| {
                r.advance();
                r.interp_hole()?;
                while matches!(r.nth(0), Some(Token::InterpMid(_))) {
                    r.node(Kind::InterpRest, |r| {
                        r.advance();
                        r.interp_hole()
                    })?;
                }
                if matches!(r.nth(0), Some(Token::InterpEnd(_))) {
                    r.advance();
                    Ok(())
                } else {
                    Err(r.stuck())
                }
            }),
            _ => Err(self.stuck()),
        }
    }

    fn interp_hole(&mut self) -> Read {
        self.node(Kind::InterpHole, |r| {
            r.term()?;
            if matches!(r.nth(0), Some(Token::ConOpIdent(_))) {
                r.advance();
            }
            Ok(())
        })
    }

    fn name(&mut self) -> Read {
        self.node(Kind::Name, |r| {
            r.advance();
            // `x@p`, and `f@{d}`, which is told apart after
            if r.at(Token::At) && r.atom_at(1) {
                r.node(Kind::AsTail, |r| {
                    r.advance();
                    r.atom()
                })?;
            }
            Ok(())
        })
    }

    /// `P {}`
    fn record_lit(&mut self) -> Read {
        self.node(Kind::RecordLit, |r| {
            r.advance();
            r.advance();
            r.expect(Token::RBrace)
        })
    }

    /// A term in braces; or, of a record's fields, `x = e`
    fn braced_item(&mut self) -> Read {
        self.node(Kind::BracedItem, |r| {
            r.term()?;
            if r.at(Token::Eq) {
                r.node(Kind::FieldValue, |r| {
                    r.advance();
                    r.term()
                })?;
            }
            Ok(())
        })
    }

    /// `x = e`, or `x` alone, a pun
    fn field_val(&mut self) -> Read {
        self.node(Kind::FieldVal, |r| {
            r.expect_lower()?;
            if r.at(Token::Eq) {
                r.advance();
                r.term()?;
            }
            Ok(())
        })
    }
}

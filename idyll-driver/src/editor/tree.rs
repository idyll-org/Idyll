//! `idyll tree FILE [--json]`: a file as a tree that loses nothing, for an
//! editor to show and edit.
//!
//! The tree is the formatter's (`idyllic_format::tree`), which is front/'s
//! grammar rule for rule, so its nodes are those `idyll tree` gave before
//! front/ went (`Item`, `Line`, `DataDecl`, `Op`, `Chain`, `App`, ...), and an
//! editor that read that reads this. Every token is a leaf, named as front/
//! named it (`LowerIdent`, `Equals`, `Decimal`), and so is every run of spaces
//! and line ends (`Whitespace`) and every comment (`Comment`), where the
//! grammar put them; the layout's virtual braces and semicolons are leaves of
//! no text (`VLBrace`, `VRBrace`, `VSemi`). So the leaves, in order, are the
//! file again, byte for byte, whatever is in it: an item the grammar cannot
//! read is an `Error` node of its tokens as they are, and what the lexer could
//! not read is an `Error` leaf.
//!
//! Only the file is read: nothing is built or checked, and no other file or
//! package is looked at. What is wrong with it, as the lexer, the layout and
//! the parser say, is said before the tree, and never stops the tree being
//! written.
//!
//! Each declaration is given an id, as Mira gives one (`value:main`,
//! `type:Shape/Circle`, `value:f#2`; [`declare`] says how), so that a client
//! reading the JSON need not work them out again.

use idyllic_diagnostics::Diagnostic;
use idyllic_format::tree::{self as lossless, Kind, Syntax};
use idyllic_lexer::Token;
use idyllic_span::LineIndex;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// What the JSON says it is, and which version of it.
pub const FORMAT: &str = "idyll-tree/1";

/// A node of the tree: a rule of the grammar with the nodes it is made of, or
/// a token, whose text is the file's at its span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The rule's name (`DataDecl`), or the token's (`LowerIdent`,
    /// `Whitespace`, `VSemi`).
    pub kind: String,
    /// Where it is in the file: byte offsets, the end not included.
    pub span: (usize, usize),
    /// Whether it is a token, whose text is the file's at its span.
    pub leaf: bool,
    /// Whether it is whitespace, a comment, or a token the layout put in.
    pub trivia: bool,
    /// A declaration's id, which outlasts edits elsewhere in the file.
    pub id: Option<String>,
    /// `definition` or `signature`, for a declaration.
    pub role: Option<&'static str>,
    pub children: Vec<Node>,
}

/// Something wrong with the file, where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub span: (usize, usize),
    pub message: String,
}

/// A declaration of the file: one at the top, in a module written in it, or
/// a member of one (a constructor, a field, an operation, a method).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub id: String,
    pub role: &'static str,
    /// `value`, `type`, `effect`, `trait`, `instance`, `fixity` or `use`; or,
    /// for a member, `constructor`, `field`, `operation` or `method`.
    pub kind: &'static str,
    /// Its name as its id says it, without the `#2` of a second one:
    /// `Inner.f`, `(<+>)`, `Circle`.
    pub name: String,
    /// The whole of it: its item, with any attributes on it (the comments
    /// before it are its file's, or its module's), or the member's node.
    pub span: (usize, usize),
}

/// A file read as a tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree<'s> {
    /// The file, as it was named.
    pub file: String,
    pub source: &'s str,
    pub errors: Vec<Problem>,
    pub declarations: Vec<Declaration>,
    pub root: Node,
}

/// What `idyll tree` writes of `path`: the tree as text, or as JSON. An error
/// only when the file cannot be read, or is not UTF-8 text.
pub fn show(path: &Path, json: bool) -> Result<String, String> {
    let file = path.display().to_string();
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {file}: {e}"))?;
    let source = String::from_utf8(bytes).map_err(|e| {
        format!("cannot read {file}: it is not UTF-8 text (byte {} is not)", e.utf8_error().valid_up_to())
    })?;
    // (a literate file's tree is of its code cells, where they are in it)
    let source = idyllic::literate::code(&file, &source);
    let tree = read(&file, &source);
    Ok(if json { tree.json() } else { tree.text() })
}

/// The tree of `source`, the text of the file named `file`.
pub fn read<'s>(file: &str, source: &'s str) -> Tree<'s> {
    let lexed = idyllic_lexer::tokenize(source);
    let laid = idyllic_layout::layout(&LineIndex::new(source), &lexed.tokens);
    let (syntax, stuck) = lossless::read_lossy(source, &lexed, &laid);
    // the tokens as the tree has them: a negative number, `-1`, is one leaf,
    // as the parser (and so the formatter's tree) reads it, not a `-` and a `1`
    let read = idyllic_parser::negative_literals(&laid.tokens);
    let tokens: HashMap<(usize, usize), &Token> = read
        .iter()
        .filter(|t| !matches!(t.node, Token::VLBrace | Token::VRBrace | Token::VSemi))
        .map(|t| ((t.span.start, t.span.end), &t.node))
        .collect();
    let mut top = Vec::with_capacity(1);
    nodes_of(&syntax, source, &tokens, &mut top);
    let mut root = top.pop().expect("a file is a node");
    // What the lexer and the layout said, then the parser, but for what it
    // says of a token the lexer has already said is wrong.
    let mut errors: Vec<Problem> = lexed.diagnostics.iter().map(problem).collect();
    errors.extend(laid.errors.iter().map(|e| problem(&e.to_diagnostic())));
    let wrong: Vec<(usize, usize)> =
        laid.tokens.iter().filter(|t| t.node == Token::Error).map(|t| (t.span.start, t.span.end)).collect();
    if let Err(parsed) = idyllic_parser::parse(source.len(), &laid.tokens) {
        errors.extend(parsed.iter().map(problem).filter(|p| !wrong.iter().any(|&(a, b)| a <= p.span.0 && p.span.0 <= b && a < b)));
    }
    // Where the tree could not read an item the parser had nothing against:
    // the grammar here lacks a rule the parser has.
    if errors.is_empty() {
        errors.extend(stuck.iter().map(|&at| Problem {
            span: (at, at),
            message: "the parser reads this, but the editor's grammar has no rule for it: it is kept as its tokens".into(),
        }));
    }
    errors.sort_by_key(|p| p.span);
    declare(&mut root, source);
    let mut declarations = Vec::new();
    declarations_in(&root, &mut declarations);
    Tree { file: file.to_owned(), source, errors, declarations, root }
}

/// A diagnostic as a problem: where its first label is (or where it is), and
/// what it says, its label's words after its own if they say more, on one
/// line.
fn problem(d: &Diagnostic) -> Problem {
    let span = d.primary_span();
    let message = match d.labels.first() {
        Some(l) if !l.message.is_empty() && l.message != d.message => format!("{}: {}", d.message, l.message),
        _ => d.message.clone(),
    };
    Problem { span: (span.start, span.end), message: message.split_whitespace().collect::<Vec<_>>().join(" ") }
}

/// The formatter's node, as the nodes of the tree it is (one, but for a
/// node front/'s grammar does not have).
///
/// Its rules are front/'s, and its nodes front/'s, but for two: a data
/// type's `: Type` is front/'s `Kind` (the formatter's `DataKind`), and a
/// fixity's operator, a choice of two rules, is a node of neither in front/'s
/// tree (Lingua makes none for a choice), but only the one chosen.
fn nodes_of(syntax: &Syntax, source: &str, tokens: &HashMap<(usize, usize), &Token>, out: &mut Vec<Node>) {
    match syntax {
        Syntax::Leaf(l) => {
            let (kind, trivia) = match l.kind {
                Kind::Space => ("Whitespace", true),
                Kind::Comment => ("Comment", true),
                Kind::OpenLaid => ("VLBrace", true),
                Kind::CloseLaid => ("VRBrace", true),
                Kind::LaidSep => ("VSemi", true),
                _ => (tokens.get(&(l.from, l.to)).map_or("Error", |t| token_name(t, &source[l.from..l.to])), false),
            };
            out.push(Node { kind: kind.to_owned(), span: (l.from, l.to), leaf: true, trivia, id: None, role: None, children: Vec::new() });
        }
        Syntax::Branch(b) if b.kind == Kind::FixityOp => {
            for k in &b.kids {
                nodes_of(k, source, tokens, out);
            }
        }
        Syntax::Branch(b) => {
            let mut children = Vec::with_capacity(b.kids.len());
            for k in &b.kids {
                nodes_of(k, source, tokens, &mut children);
            }
            let start = children.first().map_or(b.from, |c| c.span.0);
            let end = children.last().map_or(start, |c| c.span.1);
            let kind = match b.kind {
                Kind::DataKind => "Kind".to_owned(),
                kind => format!("{kind:?}"),
            };
            out.push(Node { kind, span: (start, end), leaf: false, trivia: false, id: None, role: None, children });
        }
    }
}

/// A token's name, as front/'s lexer called it: an integer by how it is
/// written (`Decimal`, `Hexadecimal`, a negative one, `-0x1f`, so too), `Type` as `TypeUpper`, `=` as
/// `Equals`, and the infinite grade `Inf` or `Infinity` by its spelling.
fn token_name(token: &Token, text: &str) -> &'static str {
    use Token::*;
    match token {
        Error => "Error",
        Newline => "Whitespace",
        UpperIdent(_) => "UpperIdent",
        QualUpper(_) => "QualUpper",
        QualLower(_) => "QualLower",
        LowerIdent(_) => "LowerIdent",
        OpIdent(_) => "OpIdent",
        BacktickIdent(_) => "BacktickIdent",
        Goal(_) => "Goal",
        ConOpIdent(_) => "ConOpIdent",
        Int(_) if text.trim_start_matches('-').starts_with("0b") => "Binary",
        Int(_) if text.trim_start_matches('-').starts_with("0o") => "Octal",
        Int(_) if text.trim_start_matches('-').starts_with("0x") => "Hexadecimal",
        Int(_) => "Decimal",
        Float(_) => "Float",
        Str(_) => "Str",
        InterpStart(_) => "InterpStart",
        InterpMid(_) => "InterpMid",
        InterpEnd(_) => "InterpEnd",
        Char(_) => "Char",
        LParen => "LParen",
        RParen => "RParen",
        LBrace => "LBrace",
        RBrace => "RBrace",
        LBracket => "LBracket",
        RBracket => "RBracket",
        VLBrace => "VLBrace",
        VRBrace => "VRBrace",
        VSemi => "VSemi",
        Bang => "Bang",
        Hash => "Hash",
        BackSlash => "BackSlash",
        Colon => "Colon",
        Semi => "Semi",
        Comma => "Comma",
        Period => "Period",
        Eq => "Equals",
        LArrow => "LArrow",
        RArrow => "RArrow",
        RFatArrow => "RFatArrow",
        Bar => "Bar",
        Underscore => "Underscore",
        At => "At",
        Infinity if text == "inf" => "Inf",
        Infinity => "Infinity",
        Mod => "Mod",
        Module => "Module",
        Use => "Use",
        Data => "Data",
        Codata => "Codata",
        Type => "TypeUpper",
        Let => "Let",
        In => "In",
        Where => "Where",
        Effect => "Effect",
        Handle => "Handle",
        With => "With",
        Case => "Case",
        Cocase => "Cocase",
        And => "And",
        Or => "Or",
        Of => "Of",
        If => "If",
        Then => "Then",
        Else => "Else",
    }
}

impl Tree<'_> {
    /// The file's length in bytes.
    pub fn bytes(&self) -> usize {
        self.source.len()
    }

    /// A leaf's text.
    pub fn text_of(&self, node: &Node) -> &str {
        if node.leaf { &self.source[node.span.0..node.span.1] } else { "" }
    }

    /// The tree as indented text, as front/'s `idyll tree` wrote it: a line
    /// naming the file, a line for each problem, then a node a line, two
    /// spaces in for each level, a token's text after its kind, quoted as
    /// Rust quotes a string.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.source.len() * 8);
        let _ = writeln!(out, "== {}", self.file);
        for p in &self.errors {
            let _ = writeln!(out, "error at {}: {}", p.span.0, p.message);
        }
        let mut stack = vec![(&self.root, 0usize)];
        while let Some((node, depth)) = stack.pop() {
            for _ in 0..depth {
                out.push_str("  ");
            }
            out.push_str(&node.kind);
            if node.leaf {
                let _ = write!(out, " {:?}", self.text_of(node));
            }
            out.push('\n');
            stack.extend(node.children.iter().rev().map(|c| (c, depth + 1)));
        }
        out
    }

    /// The tree as JSON, on one line (`idyll-tree/1`, docs/EDITOR.md).
    pub fn json(&self) -> String {
        let mut out = String::with_capacity(self.source.len() * 16);
        out.push_str("{\"format\":");
        string(&mut out, FORMAT);
        out.push_str(",\"file\":");
        string(&mut out, &self.file);
        let _ = write!(out, ",\"bytes\":{},\"errors\":[", self.bytes());
        for (i, p) in self.errors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"span\":[{},{}],\"message\":", p.span.0, p.span.1);
            string(&mut out, &p.message);
            out.push('}');
        }
        out.push_str("],\"declarations\":[");
        for (i, d) in self.declarations.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"id\":");
            string(&mut out, &d.id);
            let _ = write!(out, ",\"role\":\"{}\",\"kind\":\"{}\",\"name\":", d.role, d.kind);
            string(&mut out, &d.name);
            let _ = write!(out, ",\"span\":[{},{}]}}", d.span.0, d.span.1);
        }
        out.push_str("],\"tree\":");
        self.node_json(&mut out, &self.root);
        out.push_str("}\n");
        out
    }

    /// A node as JSON, its children after it; by a stack of what is left to
    /// close, as a file can nest deeper than a thread's stack goes.
    fn node_json(&self, out: &mut String, root: &Node) {
        enum Step<'a> {
            Open(&'a Node, bool),
            Close,
        }
        let mut stack = vec![Step::Open(root, true)];
        while let Some(step) = stack.pop() {
            let (node, first) = match step {
                Step::Close => {
                    out.push_str("]}");
                    continue;
                }
                Step::Open(node, first) => (node, first),
            };
            if !first {
                out.push(',');
            }
            out.push_str("{\"kind\":");
            string(out, &node.kind);
            let _ = write!(out, ",\"span\":[{},{}]", node.span.0, node.span.1);
            if let Some(id) = &node.id {
                out.push_str(",\"id\":");
                string(out, id);
            }
            if let Some(role) = node.role {
                let _ = write!(out, ",\"role\":\"{role}\"");
            }
            if node.leaf {
                out.push_str(",\"text\":");
                string(out, self.text_of(node));
                if node.trivia {
                    out.push_str(",\"trivia\":true");
                }
                out.push('}');
                continue;
            }
            out.push_str(",\"children\":[");
            stack.push(Step::Close);
            stack.extend(node.children.iter().enumerate().rev().map(|(i, c)| Step::Open(c, i == 0)));
        }
    }
}

/// `s` as a JSON string, quoted.
fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// --- declarations ---------------------------------------------------------------------------
//
// Mira's scheme, and Mira's way of finding them (mcdearman/mira, src/plugin/syntax.rs), over the
// same tree, so that the ids here are the ids Mira gives.

/// The ids given so far, and what was given last: for telling a definition's
/// next equation from a second definition of its name.
#[derive(Default)]
struct Names {
    /// How many of each id there have been.
    seen: HashMap<String, usize>,
    /// Each value's latest declaration, and whether it has an equation yet.
    open: HashMap<String, (String, bool)>,
    /// The id of the item before, if it had one.
    last: Option<String>,
}

impl Names {
    /// A new declaration's id, from `base` (`type:Shape`): `#2` after it for
    /// a second.
    fn fresh(&mut self, base: &str) -> String {
        let count = self.seen.entry(base.to_owned()).or_insert(0);
        *count += 1;
        match *count {
            1 => base.to_owned(),
            n => format!("{base}#{n}"),
        }
    }

    /// A value's id, for its signature or an equation: an equation goes with
    /// the declaration of its name that has none yet, or with the item just
    /// before (its other equations); anything else is a declaration of its
    /// own.
    fn value(&mut self, base: &str, definition: bool) -> String {
        if definition {
            if let Some((id, defined)) = self.open.get_mut(base) {
                if !*defined || self.last.as_deref() == Some(id.as_str()) {
                    *defined = true;
                    return id.clone();
                }
            }
        }
        let id = self.fresh(base);
        self.open.insert(base.to_owned(), (id.clone(), definition));
        id
    }
}

/// Gives the declarations of a file its ids and roles, as Mira gives them:
///
/// - a definition's signature and its equations share `value:<name>`, with
///   the roles `signature` and `definition` (an operator's name is in
///   parentheses, `value:(<+>)`; a type alias, `Player : Type`, is a value
///   too, `value:Player`, as `idyll names` has it);
/// - a data type or a record is `type:<Name>`, each of its constructors
///   `type:<Name>/<Constructor>` and each of a record's fields
///   `type:<Name>/<field>`;
/// - an effect is `effect:<Name>`, each of its operations
///   `effect:<Name>/<op>`; a trait `trait:<Name>`, each of its methods
///   `trait:<Name>/<method>`; an instance `instance:<its name, or its
///   head>`; a fixity `fixity:<its operators>`;
/// - a `use` is `use:` and what it says after `use`;
/// - the declarations of a module written in the file are found as those at
///   the top are, their names under the module's (`value:Inner.f`);
/// - a second of one name is `#2` after it (`value:f#2`), a third `#3`.
pub fn declare(file: &mut Node, source: &str) {
    declare_items(&mut file.children, "", &mut Names::default(), source);
}

fn declare_items(items: &mut [Node], within: &str, names: &mut Names, source: &str) {
    for item in items {
        if item.kind != "Item" {
            if !item.trivia && !matches!(item.kind.as_str(), "LaidSemi" | "WrittenSemi") {
                names.last = None;
            }
            continue;
        }
        let Some(body) = item.children.iter_mut().rev().find(|child| !child.trivia && !matches!(child.kind.as_str(), "AttrLine" | "UseAttr")) else {
            continue;
        };
        let (id, role) = match body.kind.as_str() {
            "ModuleDecl" => {
                let module = format!("{within}{}.", token(body, "UpperIdent", source).unwrap_or_default());
                declare_items(&mut body.children, &module, names, source);
                names.last = None;
                continue;
            }
            "DataDecl" | "RecordDecl" => {
                let id = names.fresh(&format!("type:{within}{}", token(body, "UpperIdent", source).unwrap_or_default()));
                declare_members(body, &id, &["Ctor", "CtorSig", "FieldDecl"], source);
                (id, "definition")
            }
            "EffectDecl" => {
                let id = names.fresh(&format!("effect:{within}{}", token(body, "UpperIdent", source).unwrap_or_default()));
                declare_members(body, &id, &["OpSig"], source);
                (id, "definition")
            }
            "TraitDecl" => {
                let named = first(body, &["Op"]).and_then(|head| trait_name(head, source)).unwrap_or_default();
                let id = names.fresh(&format!("trait:{within}{named}"));
                // its methods: each signature and default, by its name
                let mut methods = Names::default();
                for line in body.children.iter_mut().filter(|child| child.kind == "Line") {
                    if let Some((name, role)) = line_declares(line, source) {
                        line.id = Some(methods.value(&format!("{id}/{name}"), role == "definition"));
                        line.role = Some(role);
                        methods.last.clone_from(&line.id);
                    }
                }
                (id, "definition")
            }
            "InstanceDecl" => {
                let named = first(body, &["InstanceName"]).and_then(|name| token(name, "LowerIdent", source));
                let head = || {
                    first(body, &["Op", "Lam", "LetE", "CaseE", "IfE", "HandleE"]).map(|n| spelled(n, source)).unwrap_or_default()
                };
                (names.fresh(&format!("instance:{within}{}", named.unwrap_or_else(head))), "definition")
            }
            "UseDecl" => {
                let said = spelled(body, source);
                (names.fresh(&format!("use:{within}{}", said.strip_prefix("use ").unwrap_or(&said))), "definition")
            }
            "FixityDecl" => {
                let ops: Vec<String> = body
                    .children
                    .iter()
                    .filter(|child| matches!(child.kind.as_str(), "BareOp" | "ParenOp"))
                    .map(|n| spelled(n, source))
                    .collect();
                (names.fresh(&format!("fixity:{within}{}", ops.join(", "))), "definition")
            }
            "Line" => match line_declares(body, source) {
                Some((name, role)) => (names.value(&format!("value:{within}{name}"), role == "definition"), role),
                // the program's expression
                None => {
                    names.last = None;
                    continue;
                }
            },
            _ => {
                names.last = None;
                continue;
            }
        };
        names.last = Some(id.clone());
        item.id = Some(id);
        item.role = Some(role);
    }
}

/// Gives each of a declaration's members of the kinds `kinds` (its
/// constructors, fields or operations), under it, the id `<owner>/<name>`.
fn declare_members(owner: &mut Node, id: &str, kinds: &[&str], source: &str) {
    let mut names = Names::default();
    let mut stack: Vec<&mut Node> = owner.children.iter_mut().rev().collect();
    while let Some(node) = stack.pop() {
        if kinds.contains(&node.kind.as_str()) {
            let name = match node.kind.as_str() {
                "FieldDecl" | "OpSig" => token(node, "LowerIdent", source),
                _ => first(node, &["PlainCtor", "ParenCtor"]).map(|name| match name.kind.as_str() {
                    "ParenCtor" => format!(
                        "({})",
                        name.children
                            .iter()
                            .filter(|leaf| leaf.leaf && !leaf.trivia && !matches!(leaf.kind.as_str(), "LParen" | "RParen"))
                            .map(|leaf| &source[leaf.span.0..leaf.span.1])
                            .collect::<String>()
                    ),
                    _ => token(name, "UpperIdent", source).unwrap_or_default(),
                }),
            };
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                node.id = Some(names.fresh(&format!("{id}/{name}")));
                node.role = Some("definition");
            }
            continue;
        }
        stack.extend(node.children.iter_mut().rev());
    }
}

/// What a line (an item's, a trait's) declares: the name it gives a value
/// (`f`, an operator's `(<+>)`) and whether it is its `signature` or a
/// `definition` (an equation); nothing for an expression.
fn line_declares(line: &Node, source: &str) -> Option<(String, &'static str)> {
    let equation = line.children.iter().any(|child| matches!(child.kind.as_str(), "Plain" | "Guards"));
    let lhs = line.children.iter().find(|child| !child.trivia)?;
    if lhs.kind != "Op" {
        return None;
    }
    let chain = first(lhs, &["Chain"])?;
    let annotated = first(lhs, &["Annot"]).is_some();
    if equation {
        return defined_name(chain, source).map(|name| (name, "definition"));
    }
    let apps: Vec<&Node> = chain.children.iter().filter(|child| !child.trivia).collect();
    let atoms = |app: &Node| app.children.iter().filter(|child| !child.trivia).count();
    if annotated {
        return (apps.len() == 1 && atoms(apps[0]) == 1)
            .then(|| defined_name(chain, source))
            .flatten()
            .map(|name| (name, "signature"));
    }
    // `f Nil impossible`: an equation with nothing to say
    let last = apps.last().and_then(|app| app.children.iter().rev().find(|child| !child.trivia));
    if last.is_some_and(|atom| atom.kind == "Name" && token(atom, "LowerIdent", source).as_deref() == Some("impossible")) {
        return defined_name(chain, source).map(|name| (name, "definition"));
    }
    None
}

/// The name an equation's or a signature's left-hand side defines: its first
/// name (upper case for a type alias, `Player`), or the operator it is
/// written with (`a <+> b`, `(<+>) : ...`), in parentheses.
fn defined_name(chain: &Node, source: &str) -> Option<String> {
    let operator = |leaf: &Node| -> Option<String> {
        if !leaf.leaf {
            return None;
        }
        let text = &source[leaf.span.0..leaf.span.1];
        match leaf.kind.as_str() {
            "OpIdent" | "ConOpIdent" => Some(format!("({text})")),
            "BacktickIdent" => Some(text.trim_matches('`').to_owned()),
            _ => None,
        }
    };
    if let Some(link) = first(chain, &["Link"]) {
        return link.children.iter().find(|child| !child.trivia).and_then(operator);
    }
    let atom = first(chain, &["App"])?.children.iter().find(|child| !child.trivia)?;
    match atom.kind.as_str() {
        // a type alias's, `Player : Type`, is a value's whose name is upper case
        "Name" => token(atom, "LowerIdent", source).or_else(|| token(atom, "UpperIdent", source)),
        "OpName" => atom.children.iter().find(|child| !child.trivia && child.kind != "LParen").and_then(operator),
        _ => None,
    }
}

/// A trait's name, from its head (`Show a`, `Eq a => Ord (a : Type)`).
fn trait_name(head: &Node, source: &str) -> Option<String> {
    let head = match first(head, &["Constraint"]) {
        Some(constraint) => first(constraint, &["Op"])?,
        None => head,
    };
    let app = first(first(head, &["Chain"])?, &["App"])?;
    token(app.children.iter().find(|child| !child.trivia)?, "UpperIdent", source)
}

/// The first child of a node of one of `kinds`.
fn first<'a>(node: &'a Node, kinds: &[&str]) -> Option<&'a Node> {
    node.children.iter().find(|child| kinds.contains(&child.kind.as_str()))
}

/// The text of the first leaf of a kind straight under a node.
fn token(node: &Node, kind: &str, source: &str) -> Option<String> {
    node.children.iter().find(|child| child.leaf && child.kind == kind).map(|child| source[child.span.0..child.span.1].to_owned())
}

/// What a node says, its tokens a space apart (but none inside brackets, or
/// before a comma): `Std.Ffi as Ffi (call, Ptr)`.
fn spelled(node: &Node, source: &str) -> String {
    let mut said = String::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        stack.extend(node.children.iter().rev());
        if !node.leaf || node.trivia {
            continue;
        }
        let text = &source[node.span.0..node.span.1];
        let tight = said.is_empty() || said.ends_with(['(', '[', '{']) || matches!(text, ")" | "]" | "}" | ",");
        if !tight {
            said.push(' ');
        }
        said.push_str(text);
    }
    said
}

/// The declarations under `node`, in the order of the file, members after
/// what they are members of.
fn declarations_in(node: &Node, out: &mut Vec<Declaration>) {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let (Some(id), Some(role)) = (&node.id, node.role) {
            let (prefix, rest) = id.split_once(':').unwrap_or(("", id));
            let rest = match rest.rsplit_once('#') {
                Some((name, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => name,
                _ => rest,
            };
            let member = matches!(prefix, "type" | "effect" | "trait").then(|| rest.split_once('/')).flatten();
            let (kind, name) = match (prefix, member) {
                ("type", Some((_, m))) if node.kind == "FieldDecl" => ("field", m),
                ("type", Some((_, m))) => ("constructor", m),
                ("effect", Some((_, m))) => ("operation", m),
                ("trait", Some((_, m))) => ("method", m),
                ("value", _) => ("value", rest),
                ("type", None) => ("type", rest),
                ("effect", None) => ("effect", rest),
                ("trait", None) => ("trait", rest),
                ("instance", _) => ("instance", rest),
                ("fixity", _) => ("fixity", rest),
                _ => ("use", rest),
            };
            out.push(Declaration { id: id.clone(), role, kind, name: name.to_owned(), span: node.span });
        }
        stack.extend(node.children.iter().rev());
    }
}

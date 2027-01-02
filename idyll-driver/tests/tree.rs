//! `idyll tree`: a file as a tree that loses nothing, whatever is in the file;
//! its text form as Mira's Script panel reads it; its JSON; and the ids its
//! declarations are given.

use idyll::editor::tree::{Declaration, Node, Tree, read};
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the driver is in the repository").to_path_buf()
}

/// Every `.idl` file of the repository, but for what is built and hidden:
/// the examples, Std and the prelude, IdyllBoot/, the benchmarks, the tests'.
fn every_source() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&path, out);
                }
            } else if name.ends_with(".idl") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo(), &mut out);
    out
}

/// Whether a file is one of the specification's conformance programs
/// (`spec/conformance/`) that its header says is refused (`-- expect:
/// reject ..`) or names a divergence (`-- divergence: ..`): either may well
/// not parse.
fn refused_by_the_spec(file: &Path, source: &str) -> bool {
    let conformance = repo().join("spec").join("conformance");
    file.starts_with(&conformance)
        && source
            .trim_start_matches('\u{feff}')
            .lines()
            .take_while(|l| l.starts_with("--"))
            .any(|l| l.trim_end() == "-- expect: reject" || l.starts_with("-- expect: reject ") || l.starts_with("-- divergence:"))
}

/// The specification's conformance programs the tree does not read yet,
/// though both compilers do: the tree has no rule for a pattern macro
/// (`macro m where`) or for an item that starts with a macro call
/// (D-13.22 in spec/divergences/13.md). Paths under `spec/conformance/`.
const THE_TREE_CANNOT_READ_YET: &[&str] = &[
    "04-syntax/pattern-macro.idl",
    "13-macros/a-call-starting-an-item-is-not-parenthesised.idl",
    "13-macros/a-macro-called-by-its-path-needs-no-use.idl",
    "13-macros/a-malformed-rule-is-passed-over.idl",
    "13-macros/an-expression-call-is-parenthesised.idl",
    "13-macros/any-function-that-checks-as-a-macro-is-one.idl",
    "13-macros/cfg-what-a-macro-writes-is-read-with-its-cfgs.idl",
    "13-macros/pattern-macro-a-block-is-one-token-tree.idl",
    "13-macros/pattern-macro-called-before-it-is-declared.idl",
    "13-macros/pattern-macro-ident-and-lit.idl",
    "13-macros/pattern-macro-is-unhygienic.idl",
    "13-macros/pattern-macro-pieces-are-put-in-as-written.idl",
    "13-macros/pattern-macro-question-takes-at-most-one.idl",
    "13-macros/pattern-macro-recursive-list.idl",
    "13-macros/pattern-macro-repetitions-in-lockstep.idl",
    "13-macros/pattern-macro-rules-are-tried-in-order.idl",
    "13-macros/pattern-macro-trailing-separator.idl",
    "13-macros/pattern-macro-unknown-kind-is-term.idl",
    "13-macros/pattern-macro-writes-declarations.idl",
    "13-macros/pub-before-a-macro-goes-to-the-next-declaration.idl",
    "13-macros/quote-splices-values.idl",
    "13-macros/quote-writes-tokens.idl",
];

fn cannot_read_yet(file: &Path) -> bool {
    let conformance = repo().join("spec").join("conformance");
    file.strip_prefix(&conformance).is_ok_and(|rel| {
        let rel = rel.to_string_lossy().replace('\\', "/");
        THE_TREE_CANNOT_READ_YET.contains(&rel.as_str())
    })
}

/// The leaves under a node, in order.
fn leaves(node: &Node) -> Vec<&Node> {
    let mut out = Vec::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.leaf {
            out.push(node);
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

/// That `tree` is of `source`: its leaves are the file, byte for byte, each
/// node's span is where its leaves are, the trivia is what it says it is, and
/// its text and its JSON say the same tree.
fn holds(tree: &Tree, source: &str, what: &str) {
    fn spans(node: &Node, at: &mut usize, what: &str) {
        if node.leaf {
            assert!(node.children.is_empty(), "{what}: a leaf has children");
            assert_eq!(node.span.0, *at, "{what}: a leaf of {} is not where the one before ended", node.kind);
            *at = node.span.1;
            return;
        }
        let start = *at;
        for child in &node.children {
            spans(child, at, what);
        }
        if !node.children.is_empty() {
            assert_eq!(node.span, (node.children[0].span.0, *at), "{what}: {} is not where its leaves are", node.kind);
        }
        assert!(node.span.0 >= start || node.children.is_empty(), "{what}: {} starts before its leaves", node.kind);
    }
    let mut at = 0;
    spans(&tree.root, &mut at, what);
    assert_eq!(at, source.len(), "{what}: the leaves stop short");
    let again: String = leaves(&tree.root).iter().map(|l| &source[l.span.0..l.span.1]).collect();
    assert!(again == source, "{what}: the leaves are not the file");
    assert_eq!(tree.root.kind, "File");
    for leaf in leaves(&tree.root) {
        let trivia = matches!(leaf.kind.as_str(), "Whitespace" | "Comment" | "VLBrace" | "VRBrace" | "VSemi");
        assert_eq!(leaf.trivia, trivia, "{what}: {} is trivia or not", leaf.kind);
        assert!(leaf.kind.chars().all(|c| c.is_ascii_alphanumeric()), "{what}: a leaf's kind, {}", leaf.kind);
    }
    for problem in &tree.errors {
        assert!(problem.span.0 <= problem.span.1 && problem.span.1 <= source.len(), "{what}: {problem:?} is in the file");
        assert!(!problem.message.contains('\n'), "{what}: a problem is said on one line");
    }
    // the text, as Mira reads it
    let mira = mira::SyntaxTree::from_tree_text(&tree.file, &tree.text()).unwrap_or_else(|e| panic!("{what}: Mira cannot read it: {e}"));
    assert!(mira.is_of(source), "{what}: Mira's reading is not the file");
    assert_eq!(mira.errors.len(), tree.errors.len(), "{what}: Mira reads each problem");
    assert!(same(&mira.tree, &tree.root, source), "{what}: Mira reads another tree");
    // the JSON, as any reader of JSON reads it
    let json = json::parse(&tree.json()).unwrap_or_else(|e| panic!("{what}: the JSON is not JSON: {e}"));
    assert_eq!(json.get("format").and_then(json::Value::str), Some("idyll-tree/1"));
    assert_eq!(json.get("bytes").and_then(json::Value::num), Some(source.len() as f64));
    let mut text = String::new();
    json_leaves(json.get("tree").expect("a tree"), &mut text);
    assert!(text == source, "{what}: the JSON's leaves are not the file");
}

/// Whether Mira's reading of the text is the tree: kind for kind, text for
/// text, span for span.
fn same(theirs: &mira::Node, ours: &Node, source: &str) -> bool {
    theirs.kind == ours.kind
        && theirs.span == ours.span
        && theirs.text.as_deref() == ours.leaf.then(|| &source[ours.span.0..ours.span.1])
        && theirs.children.len() == ours.children.len()
        && theirs.children.iter().zip(&ours.children).all(|(t, o)| same(t, o, source))
}

fn json_leaves(node: &json::Value, out: &mut String) {
    if let Some(text) = node.get("text").and_then(json::Value::str) {
        out.push_str(text);
    }
    for child in node.get("children").and_then(json::Value::arr).unwrap_or(&[]) {
        json_leaves(child, out);
    }
}

#[test]
fn every_program_here_is_its_tree_and_reads_with_no_error() {
    let files = every_source();
    assert!(files.len() > 100, "the examples, Std and IdyllBoot/ are found: {}", files.len());
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap();
        let what = file.display().to_string();
        let tree = read(&what, &source);
        holds(&tree, &source, &what);
        // a conformance program of the specification that is to be refused,
        // or that names a divergence (as one of a syntax not built yet does),
        // may not parse: its tree is still the file, and that is all asked
        if refused_by_the_spec(file, &source) {
            continue;
        }
        if cannot_read_yet(file) {
            // a known gap (spec/divergences/13.md, D-13.22): when one of these
            // reads, take it off the list
            assert_ne!(tree.errors, vec![], "{what} reads now: take it off THE_TREE_CANNOT_READ_YET");
            continue;
        }
        // each is a program the parser reads, and so is read here rule by rule
        assert_eq!(tree.errors, vec![], "{what}");
        let mut stack = vec![&tree.root];
        while let Some(node) = stack.pop() {
            assert_ne!(node.kind, "Error", "{what}: an item at {} is not read", node.span.0);
            stack.extend(&node.children);
        }
    }
}

/// The kinds docs/EDITOR.md lists: the nodes', after "These are all there
/// are:", and the leaves', in its section on them.
fn documented() -> (Vec<String>, Vec<String>) {
    let doc = std::fs::read_to_string(repo().join("docs/EDITOR.md")).unwrap();
    let names = |text: &str| -> Vec<String> {
        text.split('`')
            .skip(1)
            .step_by(2)
            .filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && w.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(str::to_owned)
            .collect()
    };
    let nodes = doc.split("These are all there are:").nth(1).and_then(|rest| rest.split("\n\n").nth(1)).expect("the nodes' list");
    let leaves = doc.split("### Leaves").nth(1).and_then(|rest| rest.split("### Nodes").next()).expect("the leaves' section");
    (names(nodes), names(leaves))
}

#[test]
fn every_kind_there_is_is_in_docs_editor() {
    let (nodes, leaves) = documented();
    assert!(nodes.len() > 80 && nodes.contains(&"Kind".to_owned()) && nodes.contains(&"Error".to_owned()), "{nodes:?}");
    assert!(leaves.contains(&"VSemi".to_owned()) && leaves.contains(&"Hexadecimal".to_owned()), "{leaves:?}");
    let mut sources: Vec<String> = every_source().iter().map(|f| std::fs::read_to_string(f).unwrap()).collect();
    sources.extend(BROKEN.iter().map(|(_, s)| s.to_string()));
    sources.push(DECLARED.to_owned());
    sources.push("x = 0b101 + 0o17 + 0xff + 1.5 + inf + ∞ + ?goal\ny = `div`\nz = M.T\nw = M.f\n".to_owned());
    sources.push("codata S where\n  Hd : S -> Int\n  Tl : S -> S\n\nones : S\nones = cocase\n  Hd -> 1\n  Tl -> ones\n\n(from n).Hd = n\n".to_owned());
    let mut seen = std::collections::BTreeSet::new();
    for source in &sources {
        let tree = read("kinds", source);
        let mut stack = vec![&tree.root];
        while let Some(node) = stack.pop() {
            let list = if node.leaf { &leaves } else { &nodes };
            assert!(list.contains(&node.kind), "{} is not in docs/EDITOR.md's list of {}", node.kind, if node.leaf { "leaves" } else { "nodes" });
            seen.insert(node.kind.clone());
            stack.extend(&node.children);
        }
    }
    for kind in ["Binary", "Octal", "Hexadecimal", "Inf", "Infinity", "Goal", "BacktickIdent", "QualUpper", "QualLower", "Kind", "BareOp", "ParenOp"] {
        assert!(seen.contains(kind), "{kind} is written somewhere");
    }
}

/// Files being written, and files that are not Idyll at all.
const BROKEN: &[(&str, &str)] = &[
    ("empty", ""),
    ("only space", "  \n\n\t\n"),
    ("only a comment", "-- nothing yet"),
    ("unterminated string", "main = \"hello\nf = 1\n"),
    ("unterminated hole", "main = \"a ${x + \n"),
    ("empty hole", "main = \"a ${} b\"\n"),
    ("unterminated char", "c = 'a\n"),
    ("bad escape", "s = \"\\q\"\n"),
    ("bad indentation", "f x =\n    let a = 1\n  b = 2\n in a\ng = 1\n"),
    ("dedent in a where", "f = x\n  where\n    x = 1\n   y = 2\n"),
    ("garbage", "\u{0}\u{1}\u{7f}§¤¶ ` ~ €€ \u{feff}\u{301}x\n"),
    ("an equals alone", "=\n"),
    ("closers", ") ] } )\n"),
    ("openers", "f = ( [ { #[\n"),
    ("a half declaration", "data\nf = 1\n"),
    ("a broken item between good ones", "f = 1\ng = (1 +\nh = 2\n"),
    ("a broken module", "module M where\n  f = (\ng = 1\n"),
    ("crlf", "f : Int -> Int\r\nf x = x\r\n\r\n-- done\r\nmain = f 1\r\n"),
    ("lone cr", "f = 1\rg = 2\r"),
    ("tabs", "f x =\n\tx\n\t\tg = 1\n"),
    ("form feed", "f = 1\u{c}g = 2\n"),
    ("non-ascii names", "naïve = 1\nπ = 3.14\nmain = naïve\n"),
    ("non-ascii strings", "s = \"héllo wörld ✓ 😀 \\u00e9\"\nc = 'é'\n"),
    ("an attribute alone", "@pub\n"),
    ("a semicolon too many", "f = 1;;\n;g = 2\n"),
    ("no newline at the end", "f = 1"),
    ("a comment at the end", "f = 1 -- the end"),
    ("an operator section", "f = (+ 1)\n"),
];

#[test]
fn a_file_that_does_not_read_is_still_all_there() {
    for (what, source) in BROKEN {
        let tree = read(what, source);
        holds(&tree, source, what);
    }
}

/// Negative numbers, each where the parser reads one: `-1` is a number, one
/// leaf, after a keyword, `=`, `(`, an application's head, an operator, and
/// as a case's pattern.
const NEGATIVE: &str = "\
a x = if x then -1 else -1
b = -1
c = (-1)
d = f -1
e n = case n of
  -1 -> 0
  _ -> 1
g x = x - -1
h = -0x1f
";

#[test]
fn a_negative_number_is_a_number() {
    let tree = read("negative.idl", NEGATIVE);
    holds(&tree, NEGATIVE, "negative.idl");
    assert_eq!(tree.errors, vec![]);
    let mut numbers = Vec::new();
    let mut stack = vec![&tree.root];
    while let Some(node) = stack.pop() {
        assert_ne!(node.kind, "Error", "at {}: {:?}", node.span.0, tree.text_of(node));
        if node.leaf && tree.text_of(node).starts_with('-') && !matches!(node.kind.as_str(), "OpIdent" | "RArrow") {
            numbers.push((node.span.0, node.kind.as_str(), tree.text_of(node)));
        }
        stack.extend(&node.children);
    }
    numbers.sort();
    let kinds: Vec<(&str, &str)> = numbers.iter().map(|&(_, k, t)| (k, t)).collect();
    assert_eq!(kinds, [("Decimal", "-1"); 7].into_iter().chain([("Hexadecimal", "-0x1f")]).collect::<Vec<_>>());
    // and `x - 1`, with a space, is still a subtraction
    let tree = read("minus.idl", "g x = x - 1\n");
    assert_eq!(tree.errors, vec![]);
    let minus: Vec<&str> = leaves(&tree.root).iter().filter(|l| !l.trivia).map(|l| l.kind.as_str()).collect();
    assert_eq!(minus, ["LowerIdent", "LowerIdent", "Equals", "LowerIdent", "OpIdent", "Decimal"]);
}

#[test]
fn what_is_wrong_is_said_and_the_rest_is_read() {
    let tree = read("broken.idl", "f = 1\ng = (1 +\nh = 2\n");
    assert!(!tree.errors.is_empty());
    let items: Vec<&str> = tree.root.children.iter().filter(|c| !c.trivia && c.kind != "LaidSemi").map(|c| c.kind.as_str()).collect();
    assert_eq!(items, ["Item", "Error", "Item"], "the items either side are read");
    let ids: Vec<&str> = tree.declarations.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["value:f", "value:h"]);
    // the lexer's own say, and nothing more about the same token
    let tree = read("string.idl", "main = \"hello\n");
    assert_eq!(tree.errors.len(), 1, "{:?}", tree.errors);
    assert!(tree.errors[0].message.contains("unterminated string"), "{:?}", tree.errors);
    assert_eq!(tree.errors[0].span.0, 7);
}

/// A small generator, the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

/// However deep a file nests, it is read: an item the parser accepts as the
/// tree it is, and one deeper than that as its tokens, as the reader recurses
/// and a stack ends (reading one 300,000 deep overflowed it; FZ2-01, FZ2-05).
#[test]
fn a_deeply_nested_file_is_read() {
    let nested = |(open, close): (&str, &str), n: usize| format!("x = {}1{}\n\ny = 2\n", open.repeat(n), close.repeat(n));
    for brackets in [("(", ")"), ("#[", "]"), ("\"${", "}\""), ("\\a -> ", ""), ("f $ ", ""), ("if c then ", " else 2")] {
        // (a lambda counts twice towards the parser's 24,000)
        let source = nested(brackets, 11_000);
        assert_eq!(read("Deep.idl", &source).errors, [], "{brackets:?}");
    }
    for brackets in [("(", ")"), ("#[", "]"), ("\\a -> ", "")] {
        let source = nested(brackets, 300_000);
        let tree = read("Deep.idl", &source);
        assert!(tree.errors.iter().any(|e| e.message.contains("nests more than 24000 deep")), "{brackets:?}");
        assert!(tree.declarations.iter().any(|d| d.name == "y"), "{brackets:?}: {:?}", tree.declarations);
        assert!(leaves(&tree.root).iter().map(|l| tree.text_of(l)).collect::<String>() == source, "{brackets:?}");
    }
}

#[test]
fn a_program_cut_about_anywhere_is_still_all_there() {
    const BITS: &[&str] = &[
        "\"", "'", "(", ")", "{", "}", "[", "]", "#[", "${", "\n", "\r\n", "\t", " ", "  ", "--", "é", "\u{0}", "\\", "where", "let",
        "in", "of", "=", "|", "->", "@pub\n", ";", "module ", "data ", "`", "?", "\u{1F600}",
    ];
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let files: Vec<PathBuf> = every_source().into_iter().filter(|f| f.starts_with(repo().join("examples"))).collect();
    for file in &files {
        let original = std::fs::read_to_string(file).unwrap();
        for round in 0..12 {
            let mut source = original.clone();
            for _ in 0..1 + rng.next(4) {
                let mut at = rng.next(source.len() + 1);
                while !source.is_char_boundary(at) {
                    at -= 1;
                }
                if rng.next(2) == 0 {
                    let mut to = (at + 1 + rng.next(8)).min(source.len());
                    while !source.is_char_boundary(to) {
                        to += 1;
                    }
                    source.replace_range(at..to, "");
                } else {
                    source.insert_str(at, BITS[rng.next(BITS.len())]);
                }
            }
            let what = format!("{} cut, round {round}", file.display());
            holds(&read(&what, &source), &source, &what);
        }
    }
}

const DECLARED: &str = "\
module Inner where
  f : Int -> Int
  f x = x

use Std.List as L (map)
infixl 6 <+>, (<->)

-- shapes
data Shape = Circle Float | Square Float

data V : Type -> Type where
  Nil : V a
  (:::) : a -> V a -> V a

record Point = { x : Int, y : Int }

effect State (s : Type) where
  get : () -> s
  put : s -> ()

trait Show a where
  show : a -> String
  show x = \"?\"

instance Show Int where
  show x = \"int\"

instance loud : Show Bool where
  show b = \"bool\"

(<+>) : Int -> Int -> Int
a <+> b = a

@pub
f : Int -> Int
f 0 = 1
f n = n

g = 1
f = 2

Player : Type
Player = (String, Int)

data Shape = Other

@native
prim : Int -> Int

main = f 1
";

#[test]
fn each_declaration_has_mira_s_id() {
    let tree = read("Declared.idl", DECLARED);
    holds(&tree, DECLARED, "declared");
    assert_eq!(tree.errors, vec![]);
    let said: Vec<(&str, &str, &str, &str)> =
        tree.declarations.iter().map(|d| (d.id.as_str(), d.role, d.kind, d.name.as_str())).collect();
    assert_eq!(
        said,
        [
            ("value:Inner.f", "signature", "value", "Inner.f"),
            ("value:Inner.f", "definition", "value", "Inner.f"),
            ("use:Std.List as L (map)", "definition", "use", "Std.List as L (map)"),
            ("fixity:<+>, (<->)", "definition", "fixity", "<+>, (<->)"),
            ("type:Shape", "definition", "type", "Shape"),
            ("type:Shape/Circle", "definition", "constructor", "Circle"),
            ("type:Shape/Square", "definition", "constructor", "Square"),
            ("type:V", "definition", "type", "V"),
            ("type:V/Nil", "definition", "constructor", "Nil"),
            ("type:V/(:::)", "definition", "constructor", "(:::)"),
            ("type:Point", "definition", "type", "Point"),
            ("type:Point/x", "definition", "field", "x"),
            ("type:Point/y", "definition", "field", "y"),
            ("effect:State", "definition", "effect", "State"),
            ("effect:State/get", "definition", "operation", "get"),
            ("effect:State/put", "definition", "operation", "put"),
            ("trait:Show", "definition", "trait", "Show"),
            ("trait:Show/show", "signature", "method", "show"),
            ("trait:Show/show", "definition", "method", "show"),
            ("instance:Show Int", "definition", "instance", "Show Int"),
            ("instance:loud", "definition", "instance", "loud"),
            ("value:(<+>)", "signature", "value", "(<+>)"),
            ("value:(<+>)", "definition", "value", "(<+>)"),
            ("value:f", "signature", "value", "f"),
            ("value:f", "definition", "value", "f"),
            ("value:f", "definition", "value", "f"),
            ("value:g", "definition", "value", "g"),
            ("value:f#2", "definition", "value", "f"),
            ("value:Player", "signature", "value", "Player"),
            ("value:Player", "definition", "value", "Player"),
            ("type:Shape#2", "definition", "type", "Shape"),
            ("type:Shape#2/Other", "definition", "constructor", "Other"),
            ("value:prim", "signature", "value", "prim"),
            ("value:main", "definition", "value", "main"),
        ]
    );
    // a declaration's span is its item's, its attributes in it, the comment
    // before it not
    let span = |id: &str| tree.declarations.iter().find(|d| d.id == id).map(|d| &DECLARED[d.span.0..d.span.1]).unwrap();
    assert_eq!(span("type:Shape"), "data Shape = Circle Float | Square Float");
    assert_eq!(span("value:prim"), "@native\nprim : Int -> Int");
    assert_eq!(span("type:Point/y"), "y : Int");
    assert_eq!(span("value:Inner.f"), "f : Int -> Int");
    assert_eq!(span("value:Player"), "Player : Type");
    // and Mira, reading the text, gives the same ids to the same items
    let mira = mira::SyntaxTree::from_tree_text("Declared.idl", &tree.text()).unwrap();
    let top: Vec<&Declaration> = tree.declarations.iter().filter(|d| !d.id.contains('/') || d.kind == "value").collect();
    let theirs: Vec<(String, String, (usize, usize))> = mira.declarations().into_iter().map(|d| (d.id, d.role, d.span)).collect();
    let ours: Vec<(String, String, (usize, usize))> = top.iter().map(|d| (d.id.clone(), d.role.to_string(), d.span)).collect();
    assert_eq!(theirs, ours);
}

#[test]
fn the_text_is_front_s() {
    // front/'s `idyll tree` of this file, as Mira's own tests keep it
    let tree = read("src/Main.idl", "-- greeting\nmain = 1234567\n");
    assert_eq!(
        tree.text(),
        r#"== src/Main.idl
File
  VLBrace ""
  Comment "-- greeting"
  Whitespace "\n"
  LaidSemi
    VSemi ""
  Item
    Line
      Op
        Chain
          App
            Name
              LowerIdent "main"
      Whitespace " "
      Plain
        Equals "="
        Whitespace " "
        Op
          Chain
            App
              Number
                Decimal "1234567"
  VRBrace ""
  Whitespace "\n"
"#
    );
    // a token's text quoted as Rust quotes a string, and the problems first
    let tree = read("q.idl", "s = \"a\\\"b\\t\u{301}\"\nx = (\n");
    let text = tree.text();
    assert!(text.contains(r#"Str "\"a\\\"b\\t\u{301}\"""#), "{text}");
    assert!(text.lines().nth(1).is_some_and(|l| l.starts_with("error at ")), "{text}");
}

#[test]
fn the_json_is_as_docs_editor_says() {
    let source = "-- hi\nf x = x\n";
    let tree = read("A.idl", source);
    let json = tree.json();
    assert!(json.ends_with("}\n") && json.lines().count() == 1);
    let v = json::parse(&json).unwrap();
    assert_eq!(v.get("file").and_then(json::Value::str), Some("A.idl"));
    assert_eq!(v.get("errors").and_then(json::Value::arr).map(<[_]>::len), Some(0));
    let decl = &v.get("declarations").and_then(json::Value::arr).unwrap()[0];
    assert_eq!(decl.get("id").and_then(json::Value::str), Some("value:f"));
    assert_eq!(decl.get("role").and_then(json::Value::str), Some("definition"));
    assert_eq!(decl.get("kind").and_then(json::Value::str), Some("value"));
    assert_eq!(decl.get("name").and_then(json::Value::str), Some("f"));
    let span: Vec<f64> = decl.get("span").and_then(json::Value::arr).unwrap().iter().filter_map(json::Value::num).collect();
    assert_eq!(span, [6.0, 13.0]);
    let root = v.get("tree").unwrap();
    let kids = root.get("children").and_then(json::Value::arr).unwrap();
    let comment = kids.iter().find(|k| k.get("kind").and_then(json::Value::str) == Some("Comment")).unwrap();
    assert_eq!(comment.get("text").and_then(json::Value::str), Some("-- hi"));
    assert_eq!(comment.get("trivia"), Some(&json::Value::Bool(true)));
    let item = kids.iter().find(|k| k.get("kind").and_then(json::Value::str) == Some("Item")).unwrap();
    assert_eq!(item.get("id").and_then(json::Value::str), Some("value:f"));
    assert_eq!(item.get("trivia"), None, "a node is not trivia, and says nothing of it");
    // every character a string can hold
    let source = "s = \"\\u{1}\u{7f}\t\"\n-- \u{1}\r\n";
    holds(&read("odd.idl", source), source, "odd characters");
}

fn idyll(args: &[&str], dir: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_idyll")).args(args).current_dir(dir).env("IDYLL_HOME", dir.join("home")).output().expect("idyll runs")
}

#[test]
fn the_command_reads_a_file_alone() {
    let dir = std::env::temp_dir().join(format!("idyll-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    // in a package that would not build: nothing but the file is read
    std::fs::write(dir.join("Idyll.toml"), "this is not toml [[[").unwrap();
    std::fs::write(dir.join("src/Main.idl"), "main = (\n").unwrap();
    let out = idyll(&["tree", "src/Main.idl"], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("== src/Main.idl\nerror at "), "{text}");
    let out = idyll(&["tree", "--json", "src/Main.idl"], &dir);
    assert!(out.status.success());
    let v = json::parse(&String::from_utf8(out.stdout).unwrap()).unwrap();
    assert_eq!(v.get("file").and_then(json::Value::str), Some("src/Main.idl"));
    assert!(!v.get("errors").and_then(json::Value::arr).unwrap().is_empty());
    // a file that is not there, or not text, is the one failure
    let out = idyll(&["tree", "src/Gone.idl"], &dir);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("src/Gone.idl"));
    std::fs::write(dir.join("bytes.idl"), b"f = \"\xff\xfe\"\n").unwrap();
    let out = idyll(&["tree", "bytes.idl"], &dir);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not UTF-8"));
    assert!(out.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mira's reader of `idyll tree`'s text (mcdearman/mira, src/plugin/syntax.rs,
/// `SyntaxTree::from_tree_text`), as it is there, with what it gives ids by:
/// the client the text form is kept for. One change is ahead of Mira's: a
/// type alias's name, `Player`, is upper case, and `defined_name` reads it.
mod mira {
    use std::collections::HashMap;

    #[derive(Clone, Debug, PartialEq)]
    pub struct Node {
        pub kind: String,
        pub span: (usize, usize),
        pub text: Option<String>,
        pub trivia: bool,
        pub id: Option<String>,
        pub role: Option<String>,
        pub children: Vec<Node>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct SyntaxError {
        pub span: (usize, usize),
        pub message: String,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct SyntaxTree {
        pub errors: Vec<SyntaxError>,
        pub tree: Node,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Declaration {
        pub id: String,
        pub role: String,
        pub span: (usize, usize),
    }

    const DEEPEST: usize = 1024;

    impl SyntaxTree {
        pub fn from_tree_text(file: &str, said: &str) -> Result<Self, String> {
            let mut lines = said.lines().peekable();
            if lines.peek().is_some_and(|line| line.starts_with("== ")) {
                lines.next();
            }
            let mut errors = Vec::new();
            let mut stack: Vec<Node> = Vec::new();
            let mut root: Option<Node> = None;
            let mut at = 0usize;
            let finish = |stack: &mut Vec<Node>, root: &mut Option<Node>, at: usize| {
                let mut done = stack.pop().expect("a node to finish");
                done.span.1 = at;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => *root = Some(done),
                }
            };
            for line in lines {
                if line.is_empty() {
                    continue;
                }
                if root.is_none() && stack.is_empty() {
                    if let Some(error) = line.strip_prefix("error at ") {
                        let (place, message) = error.split_once(": ").ok_or_else(|| format!("not an error: {line}"))?;
                        let place: usize = place.parse().map_err(|_| format!("at no byte: {line}"))?;
                        errors.push(SyntaxError { span: (place, place), message: message.to_owned() });
                        continue;
                    }
                }
                let written = line.trim_start_matches(' ');
                let indent = line.len() - written.len();
                if indent % 2 != 0 {
                    return Err(format!("set {indent} spaces in: {line}"));
                }
                let depth = indent / 2;
                if depth > DEEPEST {
                    return Err("too deep".into());
                }
                if depth > stack.len() {
                    return Err(format!("under nothing: {line}"));
                }
                while stack.len() > depth {
                    finish(&mut stack, &mut root, at);
                }
                if root.is_some() {
                    return Err(format!("more than one root: {line}"));
                }
                if stack.last().is_some_and(|parent| parent.text.is_some()) {
                    return Err(format!("a token has something under it: {line}"));
                }
                let (kind, text) = match written.split_once(' ') {
                    Some((kind, quoted)) => (kind, Some(unquoted(quoted).ok_or_else(|| format!("not quoted: {line}"))?)),
                    None => (written, None),
                };
                if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Err(format!("no kind: {line}"));
                }
                let start = at;
                if let Some(text) = &text {
                    at += text.len();
                }
                let trivia = matches!(kind, "Whitespace" | "Comment") || text.as_deref() == Some("");
                stack.push(Node { kind: kind.to_owned(), span: (start, at), text, trivia, id: None, role: None, children: Vec::new() });
            }
            while !stack.is_empty() {
                finish(&mut stack, &mut root, at);
            }
            let mut tree = root.ok_or_else(|| format!("no tree of {file}"))?;
            declare(&mut tree);
            Ok(Self { errors, tree })
        }

        pub fn is_of(&self, source: &str) -> bool {
            fn spans_hold(node: &Node, at: &mut usize, source: &str) -> bool {
                if node.span.0 != *at && !(node.children.is_empty() && node.text.is_none()) {
                    return false;
                }
                if let Some(text) = &node.text {
                    if source.get(*at..*at + text.len()) != Some(text.as_str()) || node.span != (*at, *at + text.len()) {
                        return false;
                    }
                    *at += text.len();
                    return true;
                }
                node.children.iter().all(|child| spans_hold(child, at, source)) && node.span.1 == *at
            }
            let mut at = 0;
            spans_hold(&self.tree, &mut at, source) && at == source.len()
        }

        pub fn declarations(&self) -> Vec<Declaration> {
            let mut found = Vec::new();
            let mut stack = vec![&self.tree];
            while let Some(node) = stack.pop() {
                match &node.id {
                    Some(id) => found.push(Declaration { id: id.clone(), role: node.role.clone().unwrap_or_default(), span: node.span }),
                    None => stack.extend(node.children.iter().rev()),
                }
            }
            found
        }
    }

    fn unquoted(quoted: &str) -> Option<String> {
        let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
        let mut text = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => text.push(match chars.next()? {
                    '\\' => '\\',
                    '"' => '"',
                    '\'' => '\'',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '0' => '\0',
                    'u' => {
                        if chars.next()? != '{' {
                            return None;
                        }
                        let mut hex = String::new();
                        loop {
                            match chars.next()? {
                                '}' => break,
                                digit if digit.is_ascii_hexdigit() && hex.len() < 6 => hex.push(digit),
                                _ => return None,
                            }
                        }
                        char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
                    }
                    _ => return None,
                }),
                '"' => return None,
                c => text.push(c),
            }
        }
        Some(text)
    }

    #[derive(Default)]
    struct Names {
        seen: HashMap<String, usize>,
        open: HashMap<String, (String, bool)>,
        last: Option<String>,
    }

    impl Names {
        fn fresh(&mut self, base: &str) -> String {
            let count = self.seen.entry(base.to_owned()).or_insert(0);
            *count += 1;
            match *count {
                1 => base.to_owned(),
                n => format!("{base}#{n}"),
            }
        }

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

    fn declare(file: &mut Node) {
        declare_items(&mut file.children, "", &mut Names::default());
    }

    fn declare_items(items: &mut [Node], within: &str, names: &mut Names) {
        for item in items {
            if item.kind != "Item" {
                if !item.trivia && !matches!(item.kind.as_str(), "LaidSemi" | "WrittenSemi") {
                    names.last = None;
                }
                continue;
            }
            let Some(body) = item.children.iter_mut().rev().find(|child| !child.trivia && child.kind != "AttrLine") else { continue };
            let (id, role) = match body.kind.as_str() {
                "ModuleDecl" => {
                    let module = format!("{within}{}.", token(body, "UpperIdent").unwrap_or_default());
                    declare_items(&mut body.children, &module, names);
                    names.last = None;
                    continue;
                }
                "DataDecl" | "RecordDecl" => (names.fresh(&format!("type:{within}{}", token(body, "UpperIdent").unwrap_or_default())), "definition"),
                "EffectDecl" => (names.fresh(&format!("effect:{within}{}", token(body, "UpperIdent").unwrap_or_default())), "definition"),
                "TraitDecl" => (names.fresh(&format!("trait:{within}{}", trait_name(body).unwrap_or_default())), "definition"),
                "InstanceDecl" => {
                    let named = first(body, &["InstanceName"]).and_then(|name| token(name, "LowerIdent"));
                    let head = || first(body, &["Op", "Lam", "LetE", "CaseE", "IfE", "HandleE"]).map(spelled).unwrap_or_default();
                    (names.fresh(&format!("instance:{within}{}", named.unwrap_or_else(head))), "definition")
                }
                "UseDecl" => {
                    let said = spelled(body);
                    (names.fresh(&format!("use:{within}{}", said.strip_prefix("use ").unwrap_or(&said))), "definition")
                }
                "FixityDecl" => {
                    let ops: Vec<String> = body.children.iter().filter(|child| matches!(child.kind.as_str(), "BareOp" | "ParenOp")).map(spelled).collect();
                    (names.fresh(&format!("fixity:{within}{}", ops.join(", "))), "definition")
                }
                "Line" => match line_declares(body) {
                    Some((name, role)) => (names.value(&format!("value:{within}{name}"), role == "definition"), role),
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
            item.role = Some(role.to_owned());
        }
    }

    fn line_declares(line: &Node) -> Option<(String, &'static str)> {
        let equation = line.children.iter().any(|child| matches!(child.kind.as_str(), "Plain" | "Guards"));
        let lhs = line.children.iter().find(|child| !child.trivia)?;
        if lhs.kind != "Op" {
            return None;
        }
        let chain = first(lhs, &["Chain"])?;
        let annotated = first(lhs, &["Annot"]).is_some();
        if equation {
            return defined_name(chain).map(|name| (name, "definition"));
        }
        let apps: Vec<&Node> = chain.children.iter().filter(|child| !child.trivia).collect();
        let atoms = |app: &Node| app.children.iter().filter(|child| !child.trivia).count();
        if annotated {
            return (apps.len() == 1 && atoms(apps[0]) == 1).then(|| defined_name(chain)).flatten().map(|name| (name, "signature"));
        }
        let last = apps.last().and_then(|app| app.children.iter().rev().find(|child| !child.trivia));
        if last.is_some_and(|atom| atom.kind == "Name" && token(atom, "LowerIdent").as_deref() == Some("impossible")) {
            return defined_name(chain).map(|name| (name, "definition"));
        }
        None
    }

    fn defined_name(chain: &Node) -> Option<String> {
        let operator = |leaf: &Node| -> Option<String> {
            let text = leaf.text.as_deref()?;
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
            "Name" => token(atom, "LowerIdent").or_else(|| token(atom, "UpperIdent")),
            "OpName" => atom.children.iter().find(|child| !child.trivia && child.kind != "LParen").and_then(operator),
            _ => None,
        }
    }

    fn trait_name(body: &Node) -> Option<String> {
        let head = first(body, &["Op"])?;
        let head = match first(head, &["Constraint"]) {
            Some(constraint) => first(constraint, &["Op"])?,
            None => head,
        };
        let app = first(first(head, &["Chain"])?, &["App"])?;
        token(app.children.iter().find(|child| !child.trivia)?, "UpperIdent")
    }

    fn first<'a>(node: &'a Node, kinds: &[&str]) -> Option<&'a Node> {
        node.children.iter().find(|child| kinds.contains(&child.kind.as_str()))
    }

    fn token(node: &Node, kind: &str) -> Option<String> {
        node.children.iter().find(|child| child.kind == kind).and_then(|child| child.text.clone())
    }

    fn spelled(node: &Node) -> String {
        let mut said = String::new();
        let mut stack = vec![node];
        while let Some(node) = stack.pop() {
            stack.extend(node.children.iter().rev());
            let Some(text) = node.text.as_deref().filter(|_| !node.trivia) else { continue };
            let tight = said.is_empty() || said.ends_with(['(', '[', '{']) || matches!(text, ")" | "]" | "}" | ",");
            if !tight {
                said.push(' ');
            }
            said.push_str(text);
        }
        said
    }
}

/// Enough of a JSON reader to check what `--json` writes is JSON, and says
/// what it should.
mod json {
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<Value>),
        Obj(Vec<(String, Value)>),
    }

    impl Value {
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn str(&self) -> Option<&str> {
            match self {
                Value::Str(s) => Some(s),
                _ => None,
            }
        }

        pub fn num(&self) -> Option<f64> {
            match self {
                Value::Num(n) => Some(*n),
                _ => None,
            }
        }

        pub fn arr(&self) -> Option<&[Value]> {
            match self {
                Value::Arr(a) => Some(a),
                _ => None,
            }
        }
    }

    pub fn parse(text: &str) -> Result<Value, String> {
        let mut p = Parser { s: text.as_bytes(), i: 0, text };
        let v = p.value()?;
        p.space();
        if p.i != p.s.len() {
            return Err(format!("more after the value, at {}", p.i));
        }
        Ok(v)
    }

    struct Parser<'a> {
        s: &'a [u8],
        i: usize,
        text: &'a str,
    }

    impl Parser<'_> {
        fn space(&mut self) {
            while self.s.get(self.i).is_some_and(|b| b" \t\r\n".contains(b)) {
                self.i += 1;
            }
        }

        fn eat(&mut self, b: u8) -> Result<(), String> {
            self.space();
            if self.s.get(self.i) == Some(&b) {
                self.i += 1;
                Ok(())
            } else {
                Err(format!("wanted {:?} at {}", b as char, self.i))
            }
        }

        fn value(&mut self) -> Result<Value, String> {
            self.space();
            match self.s.get(self.i) {
                Some(b'{') => {
                    self.i += 1;
                    let mut fields = Vec::new();
                    self.space();
                    if self.s.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(Value::Obj(fields));
                    }
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.eat(b':')?;
                        fields.push((key, self.value()?));
                        self.space();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(Value::Obj(fields));
                            }
                            _ => return Err(format!("an object goes on at {}", self.i)),
                        }
                    }
                }
                Some(b'[') => {
                    self.i += 1;
                    let mut items = Vec::new();
                    self.space();
                    if self.s.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(Value::Arr(items));
                    }
                    loop {
                        items.push(self.value()?);
                        self.space();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                return Ok(Value::Arr(items));
                            }
                            _ => return Err(format!("an array goes on at {}", self.i)),
                        }
                    }
                }
                Some(b'"') => Ok(Value::Str(self.string()?)),
                Some(b't') if self.s[self.i..].starts_with(b"true") => {
                    self.i += 4;
                    Ok(Value::Bool(true))
                }
                Some(b'f') if self.s[self.i..].starts_with(b"false") => {
                    self.i += 5;
                    Ok(Value::Bool(false))
                }
                Some(b'n') if self.s[self.i..].starts_with(b"null") => {
                    self.i += 4;
                    Ok(Value::Null)
                }
                Some(b'-' | b'0'..=b'9') => {
                    let start = self.i;
                    while self.s.get(self.i).is_some_and(|b| b"-+.eE0123456789".contains(b)) {
                        self.i += 1;
                    }
                    self.text[start..self.i].parse().map(Value::Num).map_err(|_| format!("a number at {start}"))
                }
                _ => Err(format!("no value at {}", self.i)),
            }
        }

        fn string(&mut self) -> Result<String, String> {
            if self.s.get(self.i) != Some(&b'"') {
                return Err(format!("no string at {}", self.i));
            }
            self.i += 1;
            let mut out = String::new();
            loop {
                let rest = &self.text[self.i..];
                let c = rest.chars().next().ok_or("a string runs off the end")?;
                self.i += c.len_utf8();
                match c {
                    '"' => return Ok(out),
                    '\\' => {
                        let e = self.s.get(self.i).copied().ok_or("an escape runs off the end")?;
                        self.i += 1;
                        out.push(match e {
                            b'"' => '"',
                            b'\\' => '\\',
                            b'/' => '/',
                            b'n' => '\n',
                            b'r' => '\r',
                            b't' => '\t',
                            b'b' => '\u{8}',
                            b'f' => '\u{c}',
                            b'u' => {
                                let hex = self.text.get(self.i..self.i + 4).ok_or("a short \\u")?;
                                self.i += 4;
                                char::from_u32(u32::from_str_radix(hex, 16).map_err(|_| "a bad \\u")?).ok_or("a surrogate")?
                            }
                            _ => return Err(format!("a bad escape at {}", self.i)),
                        });
                    }
                    c if (c as u32) < 0x20 => return Err(format!("a control character in a string at {}", self.i)),
                    c => out.push(c),
                }
            }
        }
    }
}

/// A trait is named past what it wants, one superclass or a list of them.
#[test]
fn a_trait_with_superclasses_has_its_own_name() {
    let src = "trait Eq a => Ord a where\n  le : a -> a -> Bool\n\ntrait (Eq a, Show a) => Key a where\n  key : a -> Int\n";
    let tree = read("Supers.idl", src);
    assert_eq!(tree.errors, vec![]);
    let ids: Vec<&str> = tree.declarations.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["trait:Ord", "trait:Ord/le", "trait:Key", "trait:Key/key"]);
}

//! How Idyll is set out: `idyll fmt`, within 100 columns, a level two spaces.
//!
//! Idyll's layout is part of its meaning: a block's items start at its
//! column, a line further right goes on with the line before. So a block's
//! items each start a line of their own, after what opens the block or under
//! it a level in; a body that does not fit after its `=` or `->` goes under it
//! a level in, and guards a line each. What formatting changes is the space
//! between tokens, and nothing else: the tokens, comments among them, are the
//! source's, in its order, and one blank line is kept where there were any. A
//! line that goes on with the one before keeps how far further in it was.
//!
//! A signature that fits on one line stays on one; one that does not is set
//! out an entry a line, its name alone, the colon three spaces in and each
//! arrow two, so that every type starts in one column (ROADMAP's principles).
//! A data type's constructors, a constructor's fields, a record's fields and
//! the fields given a record's or a constructor's value are on one line if
//! they fit, and a line each if not: what is broken is broken between
//! fields, and a field, `(Int -> Int)` or `\k -> k + 1`, is broken only if it
//! does not fit on a line of its own.
//!
//! A block laid out by its lines -- a `case`'s alternatives, a `where`'s
//! declarations -- that something else follows, as `else` follows the
//! `case` in `if c then case x of Just y -> y else 1`, ends its line: only
//! the start of a line to its left, or a bracket closing around it, ends it,
//! and anything else on its line would be read as part of its last item.
//!
//! Some things are kept exactly as they were written: a string with holes
//! (`"${x}"`), which a break anywhere in would end; and a macro's call
//! (`name!(..)`) and a pattern macro's declaration (`macro name where`),
//! whose tokens are the macro's, not a term (docs/MACROS.md). A call's lines
//! after its first move with the line it starts on. And what is set out is
//! read again, and has to be laid out into the source's tokens: where it is
//! not, the item is kept as it was written ([`format_keeping`]).
//!
//! front/'s `Idyll fmt` is the same formatter, written with Lingua's `format!`
//! over front/'s grammar. This is that, in Rust: a lossless tree ([`tree`]),
//! the rules and what lays them out ([`style`]), and Wadler's printer
//! ([`doc`]). Each says what it follows, and the two are compared on every
//! program of the corpus.

mod doc;
mod style;
/// The tree is the formatter's, and an editor's too: `idyll tree` shows it
/// (with [`tree::read_lossy`], which reads a file being written).
pub mod tree;

use idyllic_diagnostics::Diagnostic;
use idyllic_lexer::keyword::Soft;
use idyllic_lexer::token::Token;
use idyllic_span::{LineIndex, Span, Spanned};
use std::collections::HashSet;

/// `src` set out, or what is wrong with it: a program with errors is not set
/// out, as what it means may not be what it says.
pub fn format(src: &str) -> Result<String, Vec<Diagnostic>> {
    format_keeping(src).map(|(text, _)| text)
}

/// `src` set out, and where each item starts that is kept as it was written
/// because setting it out would have changed what it means.
///
/// What is set out is read again, and its tokens, the layout's among them,
/// have to be the source's, one for one: that is what the parser and the
/// macros are given, so it is the same program. If they are not, the item
/// (of the file's) where they first differ is kept as it was written, and the
/// file set out again; formatting never changes what a program means, and
/// where the formatter has no safe way to set something out, it leaves it.
/// (The corpus's tests ask that no item is ever kept.)
pub fn format_keeping(src: &str) -> Result<(String, Vec<usize>), Vec<Diagnostic>> {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    let mut problems = lexed.diagnostics.clone();
    problems.extend(laid.errors.iter().map(|e| e.to_diagnostic()));
    if !problems.is_empty() {
        return Err(problems);
    }
    idyllic_parser::parse(src.len(), &without_macros(&laid.tokens))?;
    let tree = tree::read(src, &lexed, &laid).map_err(|at| {
        vec![Diagnostic::error("this cannot be set out").label(
            Span::at(at),
            "the parser reads this, but the formatter's grammar has no rule for it",
        )]
    })?;
    let items = items_of(&tree);
    let mut kept = HashSet::new();
    loop {
        let text = style::layout(src, &tree, &kept);
        let Some(at) = first_change(src, &laid.tokens, &text) else {
            let mut kept: Vec<usize> = kept.into_iter().collect();
            kept.sort();
            return Ok((text, kept));
        };
        // the item it is in, or the last before it
        let item = items.iter().rev().find(|&&from| from <= at).copied().unwrap_or(0);
        if !kept.insert(item) {
            return Err(vec![Diagnostic::error("this cannot be set out").label(
                Span::at(at),
                "set out, this would be read as something else, and kept as it is written it still is",
            )]);
        }
    }
}

/// `src` as the lossless tree, or what is wrong with it: what `idyll lint`
/// reads (`idyllic-lint`). Like [`format`], it reads only a program the
/// parser accepts.
pub fn tree_of(src: &str) -> Result<tree::Syntax, Vec<Diagnostic>> {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    let mut problems = lexed.diagnostics.clone();
    problems.extend(laid.errors.iter().map(|e| e.to_diagnostic()));
    if !problems.is_empty() {
        return Err(problems);
    }
    idyllic_parser::parse(src.len(), &without_macros(&laid.tokens))?;
    tree::read(src, &lexed, &laid).map_err(|at| {
        vec![Diagnostic::error("this cannot be read as a tree").label(
            Span::at(at),
            "the parser reads this, but the formatter's grammar has no rule for it",
        )]
    })
}

/// Where each of the file's items starts.
fn items_of(tree: &tree::Syntax) -> Vec<usize> {
    match tree {
        tree::Syntax::Branch(file) => file
            .kids
            .iter()
            .filter_map(|k| match k {
                tree::Syntax::Branch(b) if b.kind == tree::Kind::Item => Some(b.from),
                _ => None,
            })
            .collect(),
        tree::Syntax::Leaf(_) => Vec::new(),
    }
}

/// Where in `src` the program `text` is first another: the first of the
/// source's laid-out tokens that is not `text`'s, or the last real token
/// before it if it is one of the layout's. `None` if they are the same.
fn first_change(src: &str, before: &[Spanned<Token>], text: &str) -> Option<usize> {
    let lexed = idyllic_lexer::tokenize(text);
    let after = read_alike(idyllic_layout::layout(&LineIndex::new(text), &lexed.tokens).tokens);
    let before = &read_alike(before.to_vec());
    let differ = (0..before.len().max(after.len())).find(|&i| match (before.get(i), after.get(i)) {
        (Some(a), Some(b)) => a.node != b.node,
        _ => true,
    })?;
    let real = |t: &Spanned<Token>| !matches!(t.node, Token::VLBrace | Token::VSemi | Token::VRBrace);
    let at = before[..(differ + 1).min(before.len())].iter().rev().find(|t| real(t)).map_or(0, |t| t.span.start);
    Some(at.min(src.len()))
}

/// Laid-out tokens without what the parser reads the same with or without:
/// the layout's `;` after an attribute, which an attribute on a line of its
/// own has and one on its item's line does not; and the layout's `;` right
/// before the layout's close of a block, which a block has when what closes
/// it starts a line (`in` under a `let`) and not when it is on the line.
fn read_alike(tokens: Vec<Spanned<Token>>) -> Vec<Spanned<Token>> {
    let mut out: Vec<Spanned<Token>> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].node == Token::At && matches!(tokens.get(i + 1).map(|t| &t.node), Some(Token::LowerIdent(_))) {
            // `@name`, and its arguments
            let mut end = i + 2;
            if tokens.get(end).is_some_and(|t| t.node == Token::LParen) {
                let mut depth = 0usize;
                while let Some(t) = tokens.get(end) {
                    match t.node {
                        Token::LParen => depth += 1,
                        Token::RParen => depth -= 1,
                        _ => {}
                    }
                    end += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            out.extend(tokens[i..end.min(tokens.len())].iter().cloned());
            i = end;
            if tokens.get(i).is_some_and(|t| t.node == Token::VSemi) {
                i += 1;
            }
            continue;
        }
        if tokens[i].node == Token::VSemi && tokens.get(i + 1).is_some_and(|t| t.node == Token::VRBrace) {
            i += 1;
            continue;
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out
}

/// The laid-out tokens with every macro's call and every pattern macro's
/// declaration taken out, as the compiler takes them out before it parses
/// (`compiler/idyllic/src/macros.rs`): what the parser is given to say
/// whether the rest of a program is one. A call that is the whole of an item
/// is taken out with the `;` after it, as one that wrote nothing is; and one
/// elsewhere is `()`, as what a call writes there is put in parentheses.
fn without_macros(tokens: &[Spanned<Token>]) -> Vec<Spanned<Token>> {
    let opens = |t: &Token| matches!(t, Token::LParen | Token::LBracket | Token::LBrace);
    let closes = |t: &Token| matches!(t, Token::RParen | Token::RBracket | Token::RBrace);
    let lower = |t: Option<&Spanned<Token>>| matches!(t.map(|t| &t.node), Some(Token::LowerIdent(_)));
    let mut out: Vec<Spanned<Token>> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let starts = out.last().is_none_or(|t| matches!(t.node, Token::VSemi | Token::Semi | Token::VLBrace));
        let is_macro = matches!(&tokens[i].node, Token::LowerIdent(m) if m == Soft::Macro.word());
        let declared = is_macro
            && lower(tokens.get(i + 1))
            && tokens.get(i + 2).is_some_and(|t| t.node == Token::Where)
            && tokens.get(i + 3).is_some_and(|t| t.node == Token::VLBrace);
        // the declaration, to the close of its block
        let end = if starts && declared {
            let mut depth = 0usize;
            (i + 3..tokens.len()).find(|&j| {
                match tokens[j].node {
                    Token::VLBrace => depth += 1,
                    Token::VRBrace => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
        } else {
            None
        };
        // or a call, to the bracket that closes the one after its `!`
        let called = matches!(tokens[i].node, Token::LowerIdent(_) | Token::QualLower(_))
            && tokens.get(i + 1).is_some_and(|t| t.node == Token::Bang && t.span.start == tokens[i].span.end)
            && tokens.get(i + 2).is_some_and(|t| opens(&t.node));
        let call_end = if called && end.is_none() {
            let mut depth = 0usize;
            (i + 2..tokens.len()).find(|&j| {
                if opens(&tokens[j].node) {
                    depth += 1;
                } else if closes(&tokens[j].node) {
                    depth -= 1;
                }
                depth == 0
            })
        } else {
            None
        };
        let whole = |last: usize| {
            starts && tokens.get(last + 1).is_none_or(|t| matches!(t.node, Token::VSemi | Token::Semi | Token::VRBrace | Token::RBrace))
        };
        match (end, call_end) {
            (Some(last), _) => {
                i = last + 1;
                if tokens.get(i).is_some_and(|t| matches!(t.node, Token::VSemi | Token::Semi)) {
                    i += 1;
                }
            }
            (None, Some(last)) if whole(last) => {
                i = last + 1;
                if tokens.get(i).is_some_and(|t| matches!(t.node, Token::VSemi | Token::Semi)) {
                    i += 1;
                }
            }
            (None, Some(last)) => {
                out.push(Spanned::new(Token::LParen, Span::at(tokens[i].span.start)));
                out.push(Spanned::new(Token::RParen, Span::at(tokens[last].span.end)));
                i = last + 1;
            }
            _ => {
                out.push(tokens[i].clone());
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::format;

    fn set(text: &str) -> String {
        format(text).unwrap_or_else(|_| "(error)".to_string())
    }

    /// Set out, and set out again the same.
    fn once(text: &str) -> String {
        let out = set(text);
        assert_eq!(set(&out), out, "formatting twice is formatting once");
        out
    }

    #[test]
    fn a_lets_bindings_start_on_its_line_and_line_up() {
        // the first binding on the `let`'s line, the rest under it, at its
        // column, and the `in` under the `let`
        let block = "x =\n  let a = 1\n      b = 2\n  in a + b\n";
        assert_eq!(once(block), block);
        assert_eq!(once("x =\n  let\n    a = 1\n    b = 2\n  in a + b\n"), block);
        // one binding is one line
        assert_eq!(once("x =\n  let\n    a = 1\n  in a + a + a\n"), "x = let a = 1 in a + a + a\n");
        // wherever the `let` is
        let inner = "f c =\n  if c\n    then let a = 1\n             b = 2\n         in a + b\n    else 0\n";
        assert_eq!(once(inner), inner);
        // a chain of them, which STYLE.md says to write as one: each `in`
        // under the first
        let chain = "j =\n  let a = someFunction 1 2 3\n  in let b = someFunction a a a\n  in someOtherFunction a b + someOtherFunction b a + more + evenMoreOfIt\n";
        assert_eq!(once(chain), chain);
    }

    #[test]
    fn a_case_s_alternatives_are_each_a_line_under_it() {
        // only a `let` lines its block up after the keyword
        assert_eq!(
            once("f x = case x of\n  Just y -> y\n  Nothing -> 0\n"),
            "f x =\n  case x of\n    Just y -> y\n    Nothing -> 0\n"
        );
    }

    /// A byte order mark, as some editors begin a file with, is read past,
    /// and kept.
    #[test]
    fn a_byte_order_mark_is_read_past() {
        assert_eq!(once("\u{feff}x  =  1\n"), "\u{feff}x = 1\n");
    }

    #[test]
    fn a_block_that_fits_stays_on_a_line() {
        assert_eq!(once("x = let a = 1 in a\n"), "x = let a = 1 in a\n");
    }

    #[test]
    fn guards_are_a_line_each_a_level_in() {
        assert_eq!(once("abs n | n < 0 = 0 - n\n  | otherwise = n\n"), "abs n\n  | n < 0 = 0 - n\n  | otherwise = n\n");
    }

    #[test]
    fn comments_and_one_blank_line_are_kept() {
        assert_eq!(
            once("-- a\nx = 1\n\n\n\n-- b\ny = case x of\n  1 -> 2\n  _ -> 3  -- c\n"),
            "-- a\nx = 1\n\n-- b\ny =\n  case x of\n    1 -> 2\n    _ -> 3 -- c\n"
        );
    }

    #[test]
    fn a_file_may_open_with_lines_of_comment() {
        assert_eq!(once("-- one\n-- two\n\n-- three\nx = 1\n"), "-- one\n-- two\n\n-- three\nx = 1\n");
    }

    #[test]
    fn of_and_handle_as_names_open_no_block() {
        let src = "handle : Int -> Int\nhandle of = of\n\ny = case of x of\n  z -> handle z\n\nw = handle (handle 1) with\n  op k -> k 1\n";
        let out = "handle : Int -> Int\nhandle of = of\n\ny = case of x of z -> handle z\n\nw = handle (handle 1) with op k -> k 1\n";
        assert_eq!(once(src), out);
        assert_eq!(once(out), out);
    }

    #[test]
    fn a_clauses_annotated_parameters_are_kept() {
        let src = "w = handle act () with
  return (r : a) -> r
  put   (_ : [0] Int)  k -> k ()
  say (s t : String) (k : [0..1] _) -> k ()
";
        let out = "w =
  handle act () with
    return (r : a) -> r
    put (_ : [0] Int) k -> k ()
    say (s t : String) (k : [0..1] _) -> k ()
";
        assert_eq!(once(src), out);
        assert_eq!(once(out), out);
    }

    #[test]
    fn a_withs_equations_are_a_line_each_a_level_in() {
        let src = "half n with parity n\n  ... | Even k = k\n  half .(double k) | Odd k = k\n\n\
                   nested a b with isZero a\n  ... | True with isZero b\n    nested a b | True | True = 1\n    ... | False = 2\n  ... | False\n    | b = 3\n    | otherwise = 4\n";
        assert_eq!(once(src), src);
        assert_eq!(once("f n with g n\n      ... | Z = 0\n      ... | S m = 1\n"), "f n with g n\n  ... | Z = 0\n  ... | S m = 1\n");
    }

    #[test]
    fn a_declaration_block_is_under_what_opens_it() {
        assert_eq!(once("effect Ask where ask : Int\n"), "effect Ask where\n  ask : Int\n");
    }

    #[test]
    fn a_long_signature_is_an_entry_a_line() {
        let long = "compose : {a b c : Type} -> {r s : Grade} -> (f : (y : [s] b) -> c ! e) -> (g : [s] ((x : [r] a) -> b ! e)) -> (x : [s * r] a) -> c ! e\ncompose f g x = f (g x)\n";
        assert_eq!(
            once(long),
            "compose\n   : {a b c : Type}\n  -> {r s : Grade}\n  -> (f : (y : [s] b) -> c ! e)\n  -> (g : [s] ((x : [r] a) -> b ! e))\n  -> (x : [s * r] a)\n  -> c ! e\ncompose f g x = f (g x)\n"
        );
        assert_eq!(once("id : a -> a\nid x = x\n"), "id : a -> a\nid x = x\n");
    }

    #[test]
    fn a_list_of_traits_is_one_entry_of_its_signature() {
        assert_eq!(once("f : (Eq a, Show a)=>a -> a\n"), "f : (Eq a, Show a) => a -> a\n");
        let long = "promptUntil : {a b c : Type} -> (Display a, Display b) => a -> b -> (String -> Maybe c ! Console) -> Maybe c ! {Console, Div}\n";
        assert_eq!(
            once(long),
            "promptUntil\n   : {a b c : Type}\n  -> (Display a, Display b)\n  => a\n  -> b\n  -> (String -> Maybe c ! Console)\n  -> Maybe c ! {Console, Div}\n"
        );
    }

    #[test]
    fn an_instance_and_a_trait_may_start_with_a_list_of_traits() {
        // (their blocks set out as any other's: they are read as what they are)
        assert_eq!(
            once("instance (PartialEq k, PartialEq v)=>PartialEq (P k v) where\n     a == b = True\n"),
            "instance (PartialEq k, PartialEq v) => PartialEq (P k v) where\n  a == b = True\n"
        );
        assert_eq!(once("instance (Eq a) => Eq (List a) where\n     eq a b = True\n"), "instance (Eq a) => Eq (List a) where\n  eq a b = True\n");
        assert_eq!(
            once("trait (Eq a, Show a)=>Key a where\n     key : a -> Int\n"),
            "trait (Eq a, Show a) => Key a where\n  key : a -> Int\n"
        );
        // and functions of those names are still functions
        for f in ["trait (Just x) = y\n  where\n    y = x\n", "instance (a, b)\n  | a = b\n  | otherwise = c\n  where\n    c = a\n", "trait (a, b) = a\n"] {
            assert_eq!(once(f), f);
        }
    }

    #[test]
    fn a_long_pipe_chain_is_a_step_a_line() {
        let long = "long xs = xs |> filter (\\x -> x % 2 == 0) |> map (\\x -> x * x * x * x + 1) |> map (\\x -> x + 1000000) |> map (\\x -> x + 1) |> sum\n";
        assert_eq!(
            once(long),
            "long xs =\n  xs\n    |> filter (\\x -> x % 2 == 0)\n    |> map (\\x -> x * x * x * x + 1)\n    |> map (\\x -> x + 1000000)\n    |> map (\\x -> x + 1)\n    |> sum\n"
        );
        // one that fits is one line, however it was written
        assert_eq!(once("short xs =\n  xs |> map f\n     |> sum\n"), "short xs = xs |> map f |> sum\n");
    }

    #[test]
    fn a_long_backward_pipe_chain_is_a_step_a_line() {
        let long = "back = sum <| map (\\x -> x * x * x * x + 1) <| filter (\\x -> x % 2 == 0) <| range 0 1000000000 <| fromIntegerLiteral 7\n";
        assert_eq!(
            once(long),
            "back =\n  sum\n    <| map (\\x -> x * x * x * x + 1)\n    <| filter (\\x -> x % 2 == 0)\n    <| range 0 1000000000\n    <| fromIntegerLiteral 7\n"
        );
    }

    #[test]
    fn a_pipe_chain_inside_brackets_is_kept_as_written() {
        // an argument, and an operand, on lines too long for one: a step a
        // line would read as the steps of what is around it
        let arg = "x = paint (prColors printer) (plain |> cyan |> dim |> bold) (padLeft 5 (showInt count)) (rest of the stuff)\n";
        let operand = "y = quote ++ (text |> S.toCharArray |> concatMap escapeChar |> S.fromCharArray |> concatAll) ++ quote ++ more\n";
        for long in [arg, operand] {
            let out = once(long);
            assert!(out.contains("|> cyan |> dim |> bold") || out.contains("|> S.toCharArray |> concatMap"), "{out}");
            assert!(!out.contains("\n    |>"), "{out}");
        }
        // the same chain as a whole body is a step a line
        assert!(once("z = plain |> cyan |> dim |> bold |> underline |> blink |> reverse |> hidden |> strike |> italic |> done\n").contains("\n    |> cyan"));
    }

    #[test]
    fn a_chain_of_other_operators_is_not_a_pipe() {
        assert_eq!(once("x = xs |> sum + 1\n"), "x = xs |> sum + 1\n");
        assert_eq!(once("y = a |> f <| b\n"), "y = a |> f <| b\n");
    }

    #[test]
    fn a_long_constructors_type_is_a_level_in() {
        // no line of it at the column of the next constructor, which it
        // would be read as
        let long = "data T : Type where\n  MkT : {a : Type} -> {b : a -> Type} -> {c : (x : a) -> b x -> Type} -> (x : a) -> (y : b x) -> c x y -> T\n";
        assert_eq!(
            once(long),
            "data T : Type where\n  MkT : {a : Type}\n    -> {b : a -> Type}\n    -> {c : (x : a) -> b x -> Type}\n    -> (x : a)\n    -> (y : b x)\n    -> c x y\n    -> T\n"
        );
    }

    #[test]
    fn a_continuation_line_keeps_its_place() {
        assert_eq!(once("x = foo 1\n  2\n"), "x =\n  foo 1\n    2\n");
    }

    #[test]
    fn a_written_semicolon_keeps_its_line() {
        assert_eq!(once("x = let a = 1; b = 2 in b\n"), "x = let a = 1; b = 2 in b\n");
    }

    #[test]
    fn a_local_definitions_attribute_is_a_line_of_its_own() {
        let fib = "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n";
        assert_eq!(once(fib), fib);
        assert_eq!(once(&fib.replace("    @terminating\n    loop :", "    @terminating loop :")), fib);
        let two = "f n = g n\n  where\n    @cfg(fast)\n    @allow(\"guards\")\n    g k = k\n";
        assert_eq!(once(two), two);
        let block = "f n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n\n";
        assert_eq!(once(block), block);
        // (a written `;` keeps what is after it on its line, as it does anywhere)
        let one = "f n = let @terminating down : Int -> Int; down k = if k == 0 then 0 else down (k - 1) in down n\n";
        assert_eq!(once(one), "f n =\n  let @terminating\n      down : Int -> Int; down k = if k == 0 then 0 else down (k - 1)\n  in down n\n");
    }

    #[test]
    fn an_attribute_is_a_line_of_its_own() {
        assert_eq!(once("@pub\nx = 1\n"), "@pub\nx = 1\n");
        assert_eq!(once("@pub x = 1\n"), "@pub\nx = 1\n");
        assert_eq!(once("@pub @derive_macro(Lexer)\nf : Int\nf = 1\n"), "@pub\n@derive_macro(Lexer)\nf : Int\nf = 1\n");
        assert_eq!(once("@derive(Scythe.Lexer, Debug)\ndata T = A\n"), "@derive(Scythe.Lexer, Debug)\ndata T = A\n");
        assert_eq!(once("@pub(pkg)\n@terminating\nx : Int\nx = 1\n"), "@pub(pkg)\n@terminating\nx : Int\nx = 1\n");
    }

    #[test]
    fn a_use_given_on_is_written_pub_use() {
        assert_eq!(once("@pub use M (x)\n@pub\nuse N.*\n"), "@pub use M (x)\n@pub use N.*\n");
        assert_eq!(once("@cfg(fast)\n@pub\nuse M (x)\n"), "@cfg(fast)\n@pub use M (x)\n");
        assert_eq!(once("module M where\n  @pub\n  use N\n"), "module M where\n  @pub use N\n");
        // but not over a comment
        assert_eq!(once("@pub\n-- why\nuse M\n"), "@pub\n-- why\nuse M\n");
        assert_eq!(once("@pub -- why\nuse M\n"), "@pub -- why\nuse M\n");
        // and names on lines of their own stay on them
        assert_eq!(once("@pub\nuse M (\n  a,\n  b\n)\n"), "@pub use M (\n  a,\n  b\n  )\n");
    }

    #[test]
    fn a_constructors_attributes_stay_in_front_of_it() {
        // what a derive reads (docs/ELAB.md)
        let fields = "@derive(Lexer)\n@skip(\"--\")\ndata T = @token(\"+\") Plus | @regex(\"[0-9]+\") @skip Number String\n";
        assert_eq!(once(fields), "@derive(Lexer)\n@skip(\"--\")\ndata T = @token(\"+\") Plus | @regex(\"[0-9]+\") @skip Number String\n");
        let sigs = "@derive(Lexer)\ndata T : Type where\n  @token(\"x\")   A : T\n  @skip B : T\n";
        assert_eq!(once(sigs), "@derive(Lexer)\ndata T : Type where\n  @token(\"x\") A : T\n  @skip B : T\n");
    }

    #[test]
    fn a_sequence_fits_or_is_an_item_a_line() {
        assert_eq!(once("x = #[\n  1,\n  2\n]\n"), "x = #[1, 2]\n");
        assert_eq!(once("x = #[]\n"), "x = #[]\n");
        let a = "a".repeat(40);
        let long = format!("x = #[\"{a}\", \"{a}\", \"{a}\"]\n");
        assert_eq!(once(&long), format!("x =\n  #[\n    \"{a}\",\n    \"{a}\",\n    \"{a}\"\n  ]\n"));
    }

    #[test]
    fn an_arrays_last_semicolon_closes_up_to_its_bracket() {
        // nothing between a last `;` and the `]`: `#[;]` and `#[r;]`
        assert_eq!(once("x = #[; ]\n"), "x = #[;]\n");
        assert_eq!(once("x = #[;]\n"), "x = #[;]\n");
        assert_eq!(once("x = #[1; ]\n"), "x = #[1;]\n");
        assert_eq!(once("x = #[1 ;   ]\n"), "x = #[1;]\n");
        assert_eq!(once("x = #[1; 2; 3]\n"), "x = #[1; 2; 3]\n");
        assert_eq!(once("x = #[1;2;3]\n"), "x = #[1; 2; 3]\n");
        assert_eq!(once("x = #[1, 2]\n"), "x = #[1, 2]\n");
        assert_eq!(once("f : Int -> Array Int\nf r = g #[r; ] #[; ]\n"), "f : Int -> Array Int\nf r = g #[r;] #[;]\n");
        // broken over lines, the `]` still on a line of its own
        let a = "a".repeat(40);
        let long = format!("x = #[\"{a}\"; \"{a}\"; \"{a}\"]\n");
        assert_eq!(once(&long), format!("x =\n  #[\n    \"{a}\";\n    \"{a}\";\n    \"{a}\"\n  ]\n"));
    }

    #[test]
    fn no_array_keeps_a_space_before_its_bracket() {
        // every array of up to four elements, with and without a last `;`,
        // with any spacing: never `; ]`, every `;` but a last one followed
        // by a space, and set out the same twice
        let gaps = ["", " ", "  "];
        for n in 0..=4usize {
            for last in [false, true] {
                if n == 0 && !last {
                    continue;
                }
                for g in gaps {
                    let mut text = String::from("x = #[");
                    for i in 0..n {
                        text.push_str(&format!("{g}{}{g}", i + 1));
                        if i + 1 < n || last {
                            text.push(';');
                        }
                    }
                    if n == 0 {
                        text.push(';');
                    }
                    text.push_str(&format!("{g}]\n"));
                    let out = once(&text);
                    assert!(!out.contains("; ]"), "{text:?} set out as {out:?}");
                    let want: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
                    let want = format!("x = #[{}{}]\n", want.join("; "), if last { ";" } else { "" });
                    assert_eq!(out, want, "{text:?}");
                }
            }
        }
    }

    #[test]
    fn a_layout_block_ends_its_line_where_more_follows() {
        // a `case` of one alternative fits, but the `else` after it on its
        // line would be the alternative's
        let then = "f : Bool -> Maybe Int -> Int\nf c x = if c then case x of\n    Just y -> y\n  else 1\n";
        assert_eq!(once(then), "f : Bool -> Maybe Int -> Int\nf c x =\n  if c\n    then case x of Just y -> y\n    else 1\n");
        let cond = "f : Maybe Bool -> Int\nf x = if case x of\n    Just y -> y\n  then 1 else 2\n";
        assert_eq!(once(cond), "f : Maybe Bool -> Int\nf x =\n  if case x of Just y -> y\n    then 1\n    else 2\n");
        // a `let`'s `in` closes the `let`'s block, and not one inside it
        let bound = "f : Maybe Int -> Int\nf x = let y = case x of\n            Just z -> z\n  in y\n";
        assert_eq!(once(bound), "f : Maybe Int -> Int\nf x =\n  let y = case x of Just z -> z\n  in y\n");
        assert_eq!(once("f : Int -> Int\nf x = let y = x in y\n"), "f : Int -> Int\nf x = let y = x in y\n");
        // a bracket closing around it closes it, and a comma in one
        assert_eq!(once("f : Maybe Int -> Int\nf x = (case x of\n    Just y -> y) + 1\n"), "f : Maybe Int -> Int\nf x = (case x of Just y -> y) + 1\n");
        assert_eq!(once("f : Maybe Int -> List Int\nf x = #[case x of\n    Just y -> y, 2]\n"), "f : Maybe Int -> List Int\nf x = #[case x of Just y -> y, 2]\n");
        let nested = "f : Bool -> Bool -> Maybe Int -> Int\nf b c x = if b then if c then case x of\n      Just y -> y\n    else 2\n  else 3\n";
        assert_eq!(
            once(nested),
            "f : Bool -> Bool -> Maybe Int -> Int\nf b c x =\n  if b\n    then if c\n      then case x of Just y -> y\n      else 2\n    else 3\n"
        );
    }

    #[test]
    fn a_constructors_fields_are_broken_between_them() {
        // a function field is one field, not a line break where its arrow is
        assert_eq!(once("data H = MkH (Int -> Int) (String -> Bool)\n"), "data H = MkH (Int -> Int) (String -> Bool)\n");
        assert_eq!(once("data Dec (p : Type) = Yes p | No (p -> Void)\n"), "data Dec (p : Type) = Yes p | No (p -> Void)\n");
        let many = format!("data H = MkH (Int -> Int) | Other (String -> Bool) (Int -> Int -> Int) (List (Int -> String)) {}\n", "Int ".repeat(6).trim_end());
        assert_eq!(
            once(&many),
            format!("data H\n  = MkH (Int -> Int)\n  | Other (String -> Bool) (Int -> Int -> Int) (List (Int -> String)) {}\n", "Int ".repeat(6).trim_end())
        );
        let long = format!("data H = MkH (Int -> Int) (String -> Bool) (Int -> Int -> Int) (List (Int -> String)) {}\n", "Int ".repeat(14).trim_end());
        assert_eq!(
            once(&long),
            format!("data H\n  = MkH\n    (Int -> Int)\n    (String -> Bool)\n    (Int -> Int -> Int)\n    (List (Int -> String))\n{}", "    Int\n".repeat(14))
        );
        // constructors broken in the text stay a line each, a comment among them
        let written = "data T -- the type\n  = A\n  -- the other\n  | B Int\n";
        assert_eq!(once(written), written);
    }

    #[test]
    fn a_records_fields_are_a_line_each_if_they_do_not_fit() {
        assert_eq!(once("record P = { x : Int, f : Int -> Int }\n"), "record P = { x : Int, f : Int -> Int }\n");
        let long = "record H = { onKey : Int -> Int, onMouse : String -> Bool, onSomethingElse : (Int -> Int -> Int) -> List (Int -> String) }\n";
        assert_eq!(
            once(long),
            "record H = {\n  onKey : Int -> Int,\n  onMouse : String -> Bool,\n  onSomethingElse : (Int -> Int -> Int) -> List (Int -> String)\n}\n"
        );
        let value = "h = H { onKey = \\k -> k + 1, onMouse = \\s -> s == \"left button pressed\", name = \"a handler with a long name here\" }\n";
        assert_eq!(
            once(value),
            "h =\n  H {\n    onKey = \\k -> k + 1,\n    onMouse = \\s -> s == \"left button pressed\",\n    name = \"a handler with a long name here\"\n  }\n"
        );
        assert_eq!(once("p = P { x = 1, f = \\y -> y }\n"), "p = P { x = 1, f = \\y -> y }\n");
    }

    #[test]
    fn a_constructors_value_is_broken_between_its_fields() {
        let long = "h = MkH (\\k -> k + 100000000000000000) (\\s -> s == \"left button pressed and the mouse moved a long way\")\n";
        assert_eq!(
            once(long),
            "h =\n  MkH\n    (\\k -> k + 100000000000000000)\n    (\\s -> s == \"left button pressed and the mouse moved a long way\")\n"
        );
        // a field of a field is not a field of the constructor
        assert_eq!(once("x = Just r.field\n"), "x = Just r.field\n");
    }

    #[test]
    fn a_cfg_is_set_out_where_it_is_written() {
        let src = "@cfg(all(unix, not(feature = \"gpu\")))\n@pub\nx : Int\nx = 1\n\n\
                   @cfg(test)\nmodule Tests where\n  y : Int\n  y = 2\n\n\
                   data Op : Type where\n  Add : Op\n  @cfg(fast)\n  Mul : Op\n\n\
                   effect Ask where\n  ask : Int\n  @cfg(windows)\n  reg : Int\n\n\
                   data Mode = Plain | @cfg(fast) Turbo\n";
        assert_eq!(once(src), src);
        let record = "record S = {\n  name : String,\n  @cfg(windows)\n  key : String,\n}\n";
        assert_ne!(set(record), "(error)");
        // beside the attributes a derive reads, in either order, with
        // nested conditions and values
        let mixed = "@derive(Lexer)\ndata T = @cfg(all(unix, not(test))) @token(\"+\") Plus | @token(\"-\") @cfg(os = \"linux\") Minus\n";
        assert_eq!(once(mixed), mixed);
        let sigs = "@derive(Lexer)\ndata T : Type where\n  @cfg(fast)\n  @token(\"x\") A : T\n  @token(\"y\")   @cfg(any(windows, feature = \"gpu\")) B : T\n";
        assert_eq!(once(sigs), "@derive(Lexer)\ndata T : Type where\n  @cfg(fast)\n  @token(\"x\") A : T\n  @token(\"y\") @cfg(any(windows, feature = \"gpu\")) B : T\n");
    }

    #[test]
    fn a_string_with_holes_is_never_broken() {
        // a hole's term is written as it was, on the string's line, however
        // long the line is: a break in a string ends it
        let a = "a".repeat(40);
        let src = format!("x = \"{a} ${{if c then \"yes\" else \"no\"}} {a} ${{f (g  y) z}} ${{\\k -> k + 1}}\"\n");
        let out = format!("x =\n  \"{a} ${{if c then \"yes\" else \"no\"}} {a} ${{f (g  y) z}} ${{\\k -> k + 1}}\"\n");
        assert_eq!(once(&src), out);
        // one beside others in an application is one of its operands
        let call = format!("y = assertEq (render x) \"{a}${{showInt (fst n)}}{a}${{x.name}}\"\n");
        assert_eq!(once(&call), format!("y =\n  assertEq (render x) \"{a}${{showInt (fst n)}}{a}${{x.name}}\"\n"));
        assert_eq!(once("z = \"${a}-${b :? }\"\n"), "z = \"${a}-${b :? }\"\n");
    }

    #[test]
    fn a_macros_call_is_kept_as_it_was_written() {
        // its body is the macro's tokens, not a term
        assert_eq!(once("x = same!(a,   b)\n"), "x = same!(a,   b)\n");
        assert_eq!(once("x = f (q![ 1 +  2 ]) y\n"), "x = f (q![ 1 +  2 ]) y\n");
        let item = "cli! {\n  pub Tool \"tool\"   \"A compiler\"\n    | build \"Build\" { path : Maybe String }\n}\n\ny = 1\n";
        assert_eq!(once(item), item);
        // its lines after the first keep their places to the line it starts
        // on, wherever that goes
        let moved = "x =\n      suite! {\n        case a of\n          B -> c\n      }\n";
        assert_eq!(once(moved), "x = suite! {\n  case a of\n    B -> c\n}\n");
        let nested = "module M where\n    pass! {\n      a\n    }\n    y = 1\n";
        assert_eq!(once(nested), "module M where\n  pass! {\n    a\n  }\n  y = 1\n");
        // with the rest of its line set out around it
        let around = "f x =\n    g (h! { a\n      b }) x\n";
        assert_eq!(once(around), "f x = g (h! { a\n  b }) x\n");
    }

    #[test]
    fn a_pattern_macro_is_kept_as_it_was_written() {
        let src = "macro one where\n  ($x:pat)   => Just ($x)\n\nfirstOr : Int -> Maybe Int -> Int\nfirstOr d m = case m of\n  one!{x} -> x\n  _ -> d\n";
        let out = "macro one where\n  ($x:pat)   => Just ($x)\n\nfirstOr : Int -> Maybe Int -> Int\nfirstOr d m =\n  case m of\n    one!{x} -> x\n    _ -> d\n";
        assert_eq!(once(src), out);
    }

    #[test]
    fn a_macros_call_is_not_an_effect_row() {
        // `name!` touching its bracket is a call, as the compiler reads it,
        // and `t ! {E}` with a space, or an upper name, is a row
        assert_eq!(once("f : Int ->  Int ! {Ask}\nf x = x\n"), "f : Int -> Int ! {Ask}\nf x = x\n");
        assert_eq!(once("g = s!{Ask,  x}\n"), "g = s!{Ask,  x}\n");
    }

    #[test]
    fn an_item_that_would_be_read_otherwise_is_kept() {
        // what keeps an item as it is written: here the second, as if setting
        // it out had changed it
        let src = "x  =  1\ny  =  case a of\n      B -> c\nz  =  2\n";
        let lexed = idyllic_lexer::tokenize(src);
        let laid = idyllic_layout::layout(&idyllic_span::LineIndex::new(src), &lexed.tokens);
        let tree = crate::tree::read(src, &lexed, &laid).expect("read");
        let kept = [src.find("y").unwrap()].into_iter().collect();
        assert_eq!(crate::style::layout(src, &tree, &kept), "x = 1\ny  =  case a of\n      B -> c\nz = 2\n");
        // and where a text set out is first read as another
        let at = super::first_change(src, &laid.tokens, "x = 1\ny = case a of\nB -> c\nz = 2\n");
        assert_eq!(at, Some(src.find("B").unwrap()));
        assert_eq!(super::first_change(src, &laid.tokens, "x = 1\ny = case a of B -> c\nz = 2\n"), None);
        assert_eq!(super::format_keeping(src).map(|(_, kept)| kept), Ok(Vec::new()));
    }

    #[test]
    fn a_negative_number_keeps_its_sign() {
        // `-1` is one number wherever the parser reads one, and is set out as
        // one: never `- 1`, which is a subtraction or a section
        let src = "a x = if x then -1 else -1\nb = -1\nc = (-1)\nd = f -1\ne n =\n  case n of\n    -1 -> 0\n    _ -> 1\ng x = x - -1\n";
        assert_eq!(once(src), src);
        assert_eq!(super::format_keeping(src).map(|(_, kept)| kept), Ok(Vec::new()), "no item is kept as written");
        // with spaces about it, set out as a positive number is (a term's
        // spaces are kept as written: `c = ( 1)` stays so)
        let loose = "a x = if x then  -1 else  -1\nb =  -1\nc = ( -1)\nd = f  -1\ne n = case n of\n  -1 -> 0\n  _ -> 1\ng x = x -  -1\n";
        assert_eq!(once("c = ( 1)\nd = f  1\ng x = x -  1\n"), "c = ( 1)\nd = f  1\ng x = x -  1\n");
        assert_eq!(
            once(loose),
            "a x = if x then -1 else -1\nb = -1\nc = ( -1)\nd = f  -1\ne n =\n  case n of\n    -1 -> 0\n    _ -> 1\ng x = x -  -1\n"
        );
        assert_eq!(super::format_keeping(loose).map(|(_, kept)| kept), Ok(Vec::new()), "no item is kept as written");
        // and a `-` right after an operand is a subtraction, and one with a
        // space after it a section, both kept so
        assert_eq!(once("g x = x-1\nh = (- 1)\n"), "g x = x-1\nh = (- 1)\n");
    }

    #[test]
    fn a_program_with_errors_is_left_alone() {
        assert_eq!(set("x = (1 +\n"), "(error)");
    }
}

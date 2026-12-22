//! `of` and `handle`, which are keywords only where they do a keyword's
//! work, and names everywhere else: a function `handle`, a field `of`.
//!
//! The lexer makes them [`Token::Of`] and [`Token::Handle`] wherever they are
//! written, and this pass makes the ones that are names [`Token::LowerIdent`]
//! again, so that the layout pass and the parser see only what each one is.
//!
//! * `of` is the keyword when it ends a `case`'s scrutinee: the first `of`
//!   after a `case`, in the same parentheses, brackets or braces as it, that
//!   does not come straight after the `case` or after a `.`. So
//!   `case of x of` and `case r.of of` read as they should; a name `of`
//!   anywhere else in a scrutinee goes in parentheses, `case f (of x) of`.
//!   This is decided before layout, since only the keyword opens a block.
//! * `handle` is the keyword when it starts a handler: it stands where a
//!   term starts (after `=`, `->`, an opening bracket, `;`, `,`, `in`,
//!   `then`, `else` and the like, not after a name, a literal, an operator
//!   or another `handle`), something that can start an expression follows
//!   it, and a `with` follows in the same block, before that block's next
//!   item (a `;` or a `,`) or its end. The `with` of nested handlers is the
//!   innermost's. Anything else, `handle x` included, is a name: there, the
//!   function `handle` applied to `x`. So `handle handle x + handle with ..`
//!   handles the expression `handle x + handle`; a handler written directly
//!   inside another's expression goes in parentheses. This is decided after
//!   layout, whose virtual braces and semicolons say where a block's items
//!   end.
//!
//! `with` stays a keyword everywhere.

use idyllic_lexer::token::Token;
use idyllic_span::Spanned;

fn name(t: &mut Spanned<Token>, text: &str) {
    t.node = Token::LowerIdent(text.to_string());
}

fn opens(t: &Token) -> bool {
    matches!(t, Token::LParen | Token::LBracket | Token::LBrace | Token::VLBrace)
}

fn closes(t: &Token) -> bool {
    matches!(t, Token::RParen | Token::RBracket | Token::RBrace | Token::VRBrace)
}

/// The `of`s that are names made names. `tokens` are the lexer's, newlines
/// and all.
pub fn names_of(tokens: &[Spanned<Token>]) -> Vec<Spanned<Token>> {
    let mut out = tokens.to_vec();
    let mut depth = 0usize;
    // the depth of each `case` still waiting for its `of`, innermost last
    let mut waiting: Vec<usize> = Vec::new();
    let mut prev: Option<Token> = None;
    for t in out.iter_mut() {
        match &t.node {
            Token::Newline => continue,
            Token::Case => waiting.push(depth),
            Token::Of => {
                let after = matches!(prev, Some(Token::Case | Token::Period));
                if !after && waiting.last() == Some(&depth) {
                    waiting.pop();
                } else {
                    name(t, "of");
                }
            }
            n if opens(n) => depth += 1,
            n if closes(n) => {
                depth = depth.saturating_sub(1);
                // a `case` in brackets just closed waits no more
                while waiting.last().is_some_and(|&d| d > depth) {
                    waiting.pop();
                }
            }
            _ => {}
        }
        prev = Some(t.node.clone());
    }
    out
}

/// Whether a term can start after `t`, and so a handler: after `=`, `->`,
/// `<-`, an opening bracket, an item's end (`;`, `,`, a block's start), or
/// `in`, `then`, `else`, `if` or `case`. Anywhere else (after a name, a
/// literal, an operator, another `handle`) a `handle` is an argument or a
/// name being defined, never a handler.
fn term_starts_after(t: &Token) -> bool {
    matches!(
        t,
        Token::Eq
            | Token::RArrow
            | Token::LArrow
            | Token::LParen
            | Token::LBracket
            | Token::LBrace
            | Token::VLBrace
            | Token::Semi
            | Token::VSemi
            | Token::Comma
            | Token::In
            | Token::Then
            | Token::Else
            | Token::If
            | Token::Case
    )
}

/// Whether `t`, after a `handle`, cannot start the expression a handler
/// handles, and so makes the `handle` a name: `handle = ..`,
/// `handle : ..`, `(handle)`, `handle + 1`, `handle {Int} x`.
fn starts_no_expression(t: &Token) -> bool {
    matches!(
        t,
        Token::With
            | Token::Then
            | Token::Else
            | Token::In
            | Token::Of
            | Token::Where
            | Token::And
            | Token::Or
            | Token::RArrow
            | Token::LArrow
            | Token::RFatArrow
            | Token::Eq
            | Token::Colon
            | Token::Bar
            | Token::Bang
            | Token::At
            | Token::Comma
            | Token::Semi
            | Token::Period
            | Token::LBrace
            | Token::VSemi
            | Token::VRBrace
            | Token::RParen
            | Token::RBracket
            | Token::RBrace
            | Token::OpIdent(_)
            | Token::ConOpIdent(_)
            | Token::BacktickIdent(_)
    )
}

/// The `handle`s that are names made names, in laid-out tokens.
pub fn names_handle(tokens: &mut [Spanned<Token>]) {
    let mut depth = 0usize;
    // each `handle` that may yet be a handler's, and its depth, innermost
    // last; the rest are names
    let mut maybe: Vec<(usize, usize)> = Vec::new();
    let mut keyword = vec![false; tokens.len()];
    for i in 0..tokens.len() {
        match &tokens[i].node {
            Token::Handle => {
                let argument = i > 0 && !term_starts_after(&tokens[i - 1].node);
                let empty = tokens.get(i + 1).is_none_or(|n| starts_no_expression(&n.node));
                if !argument && !empty {
                    maybe.push((i, depth));
                }
            }
            Token::With => {
                if let Some(&(h, d)) = maybe.last() {
                    if d == depth {
                        keyword[h] = true;
                        maybe.pop();
                    }
                }
            }
            // the end of an item: a handler in it has had its `with`
            Token::Semi | Token::VSemi | Token::Comma => {
                while maybe.last().is_some_and(|&(_, d)| d >= depth) {
                    maybe.pop();
                }
            }
            n if opens(n) => depth += 1,
            n if closes(n) => {
                depth = depth.saturating_sub(1);
                while maybe.last().is_some_and(|&(_, d)| d > depth) {
                    maybe.pop();
                }
            }
            _ => {}
        }
    }
    for (t, k) in tokens.iter_mut().zip(keyword) {
        if t.node == Token::Handle && !k {
            name(t, "handle");
        }
    }
}

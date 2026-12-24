//! The token vocabulary the layout pass and the parser work over, and — via
//! the [`Logos`] derive — the lexical grammar that produces it.
//!
//! Tie-breaking: logos prefers the longest match, then the highest priority.
//! The generic patterns (identifiers, operators) are given `priority = 1` so
//! that keywords and specific punctuation win ties (`let`, `_`, `->`), while a
//! longer run still wins on length (`letter`, `_x`, `->>`).

use logos::Logos;
use num_bigint::BigInt;
use std::fmt;

/// A token, with any literal payload already decoded (escapes resolved,
/// integers parsed).  The three `V*` variants are *virtual*: they are never
/// produced by the lexer, only inserted by the layout pass.
#[derive(Logos, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[logos(extras = crate::Extras)]
#[logos(skip r"[ \t\x05\x0b]+")]
#[logos(skip r"--[^\n\r\x0c]*")]
pub enum Token {
    /// Something the lexer could not make sense of; a diagnostic has already
    /// been reported for it.  Malformed literals are recognised here so they
    /// can be reported precisely rather than as stray characters.
    #[regex(r#""([^"\\\n\r\x0c]|\\[^\n\r\x0c])*"#, crate::unterminated_string)]
    #[regex(r"'([^'\\\n\r\x0c]|\\[^\n\r\x0c]|\\[xuU][0-9A-Fa-f{}]+)", crate::unterminated_char)]
    #[token("'", crate::unterminated_char)]
    #[token("''", crate::empty_char)]
    Error,

    /// `\r\n` is one newline, so CRLF sources lay out the same as LF ones.
    #[regex(r"\r\n|\n|\r|\x0c")]
    Newline,

    #[regex(r"[A-Z][A-Za-z0-9_']*", crate::text, priority = 1)]
    UpperIdent(String),
    /// A qualified name ending in an upper-case one, written with no spaces:
    /// `Nat.Z`, `App.Syntax.Expr`.  One token, as in Haskell, so that it is
    /// never mistaken for a dot pattern, `.e`.
    #[regex(r"[A-Z][A-Za-z0-9_']*(\.[A-Z][A-Za-z0-9_']*)+", crate::text)]
    QualUpper(String),
    /// A qualified name ending in a lower-case one: `M.double`.
    #[regex(r"[A-Z][A-Za-z0-9_']*(\.[A-Z][A-Za-z0-9_']*)*\.[_a-z][A-Za-z0-9_']*", crate::text)]
    QualLower(String),
    #[regex(r"[_a-z][A-Za-z0-9_']*", crate::text, priority = 1)]
    LowerIdent(String),
    #[regex(r"[!$%&*+./<=>?@|\\~:^\-]+", crate::text, priority = 1)]
    OpIdent(String),
    /// A name in backticks, `` `div` ``, written between its arguments as an
    /// operator is. Its name, without the backticks.
    #[regex(r"`[A-Za-z_][A-Za-z0-9_']*(\.[A-Za-z_][A-Za-z0-9_']*)*`", crate::backticked)]
    BacktickIdent(String),
    /// A named hole, `?name`: a goal left for later. Its name, without the
    /// `?`. (Longer than the `?` an operator would take, so it wins.)
    #[regex(r"\?[_a-z][A-Za-z0-9_']*", crate::goal)]
    Goal(String),
    /// A `:`-headed operator is a constructor operator; the priority breaks
    /// the tie with `OpIdent` on inputs like `::`.
    #[regex(r":[!$%&*+./<=>?@|\\~:^\-]+", crate::text, priority = 3)]
    ConOpIdent(String),

    #[regex(r"0b[01]+", crate::binary)]
    #[regex(r"0o[0-7]+", crate::octal)]
    #[regex(r"0x[0-9A-Fa-f]+", crate::hexadecimal)]
    #[regex(r"[1-9][0-9]*|0", crate::decimal)]
    /// Any size: whether it fits an `Int` is the parser's to say.
    Int(BigInt),

    /// A number with a point in it, `1.5`, as its IEEE-754 bits: digits on
    /// both sides, so that `0..1` is a range.
    #[regex(r"[0-9]+\.[0-9]+", crate::float)]
    Float(u64),

    /// A backslash always pairs with the next character, so an escaped quote
    /// never terminates the literal; the escape itself is validated by the
    /// callback.
    #[regex(r#""([^"\\\n\r\x0c]|\\[^\n\r\x0c])*""#, crate::string)]
    Str(String),
    /// The three pieces of a string with holes, `"a ${x} b ${y} c"`, which
    /// the lexer reads by hand ([`crate::tokenize`]): the text up to the
    /// first `${` (`"a ${`), the text between two holes (`} b ${`), and the
    /// text after the last (`} c"`), each unquoted and unescaped. The tokens
    /// of each hole come between them.
    InterpStart(String),
    InterpMid(String),
    InterpEnd(String),
    /// One character, or one escape: `'a'`, `'\n'`, and the escapes with
    /// digits, `'\x41'`, `'\u00E9'`, `'\u{1F600}'`, `'\U0001F600'`, whose
    /// digits (and braces) are read to the closing quote and checked by the
    /// callback.
    #[regex(r"'([^'\\\n\r\x0c]|\\[^\n\r\x0c]|\\[xuU][0-9A-Fa-f{}]+)'", crate::character)]
    Char(char),

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,
    VLBrace,
    VRBrace,
    VSemi,
    #[token("!")]
    Bang,
    #[token("#")]
    Hash,
    #[token("\\")]
    BackSlash,
    #[token(":")]
    Colon,
    #[token(";")]
    Semi,
    #[token(",")]
    Comma,
    #[token(".")]
    Period,
    #[token("=")]
    Eq,
    #[token("<-")]
    LArrow,
    #[token("->")]
    RArrow,
    #[token("=>")]
    RFatArrow,
    #[token("|")]
    Bar,
    #[token("_")]
    Underscore,
    #[token("@")]
    At,
    /// The infinite grade, as in `1..∞`.
    #[token("∞")]
    #[token("inf")]
    Infinity,
    #[token("mod")]
    Mod,
    #[token("module")]
    Module,
    #[token("use")]
    Use,
    #[token("data")]
    Data,
    /// `codata T where D : T -> a`: a type known by what can be observed of
    /// it, its destructors (docs/CODATA.md)
    #[token("codata")]
    Codata,
    #[token("Type")]
    Type,
    #[token("let")]
    Let,
    #[token("in")]
    In,
    #[token("where")]
    Where,
    #[token("effect")]
    Effect,
    #[token("handle")]
    Handle,
    #[token("with")]
    With,
    #[token("case")]
    Case,
    /// `cocase` and a block of `D x -> e`: a value of a codata type, by
    /// what each of its destructors gives
    #[token("cocase")]
    Cocase,
    /// `a and b`, `a or b`: short-circuiting, and so not operators a program
    /// can define
    #[token("and")]
    And,
    #[token("or")]
    Or,
    #[token("of")]
    Of,
    #[token("if")]
    If,
    #[token("then")]
    Then,
    #[token("else")]
    Else,
}

impl fmt::Display for Token {
    /// A short, human-facing rendering, used in parse error messages.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Token::*;
        match self {
            Error => write!(f, "<lex-error>"),
            Newline => write!(f, "<newline>"),
            UpperIdent(s) | LowerIdent(s) | QualUpper(s) | QualLower(s) | OpIdent(s) | ConOpIdent(s) => write!(f, "{s}"),
            Goal(s) => write!(f, "?{s}"),
            BacktickIdent(s) => write!(f, "`{s}`"),
            And => write!(f, "and"),
            Or => write!(f, "or"),
            Int(n) => write!(f, "{n}"),
            Float(x) => write!(f, "{}", f64::from_bits(*x)),
            Str(s) => write!(f, "{s:?}"),
            InterpStart(_) | InterpMid(_) | InterpEnd(_) => write!(f, "<string piece>"),
            Char(c) => write!(f, "{c:?}"),
            LParen => write!(f, "("),
            RParen => write!(f, ")"),
            LBrace => write!(f, "{{"),
            RBrace => write!(f, "}}"),
            LBracket => write!(f, "["),
            RBracket => write!(f, "]"),
            VLBrace => write!(f, "{{ (virtual)"),
            VRBrace => write!(f, "}} (virtual)"),
            VSemi => write!(f, "; (virtual)"),
            Bang => write!(f, "!"),
            Hash => write!(f, "#"),
            BackSlash => write!(f, "\\"),
            Colon => write!(f, ":"),
            Semi => write!(f, ";"),
            Comma => write!(f, ","),
            Period => write!(f, "."),
            Eq => write!(f, "="),
            LArrow => write!(f, "<-"),
            RArrow => write!(f, "->"),
            RFatArrow => write!(f, "=>"),
            Bar => write!(f, "|"),
            Underscore => write!(f, "_"),
            At => write!(f, "@"),
            Infinity => write!(f, "∞"),
            Mod => write!(f, "mod"),
            Module => write!(f, "module"),
            Use => write!(f, "use"),
            Data => write!(f, "data"),
            Codata => write!(f, "codata"),
            Type => write!(f, "Type"),
            Let => write!(f, "let"),
            In => write!(f, "in"),
            Where => write!(f, "where"),
            Effect => write!(f, "effect"),
            Handle => write!(f, "handle"),
            With => write!(f, "with"),
            Case => write!(f, "case"),
            Cocase => write!(f, "cocase"),
            Of => write!(f, "of"),
            If => write!(f, "if"),
            Then => write!(f, "then"),
            Else => write!(f, "else"),
        }
    }
}

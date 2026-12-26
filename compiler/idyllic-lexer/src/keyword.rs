//! The language's keywords, in one list: what the parser reads as one, an
//! editor colours as one, completion offers and a rename refuses are all
//! told from here, so that a new keyword is one everywhere.
//!
//! There are two sorts. A *reserved* word ([`RESERVED`]) is a token of its
//! own (`#[token("case")]` in [`crate::token`]) and never a name, but for
//! `of` and `handle`, which the layout pass gives back as names where they
//! do no keyword's work. A *soft* one ([`Soft`]) is lexed as a name, and is
//! a keyword only where the parser looks for it: `record` before a type's
//! name, `return` first in a handler's clause.
//!
//! `otherwise` is in neither list: it is a value of the prelude's, and is
//! coloured as one.

/// The words the lexer has a token for, and the infinite grade's sign.
pub const RESERVED: &[&str] = &[
    "module", "mod", "use", "data", "codata", "effect", "Type", "where", "let", "in", "case", "cocase", "of", "handle", "with", "if", "then",
    "else", "and", "or", "inf", "∞",
];

macro_rules! soft {
    ($($(#[$doc:meta])* $name:ident = $word:literal,)*) => {
        /// A word that is a keyword only where it stands, and a name
        /// anywhere else.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Soft {
            $($(#[$doc])* $name,)*
        }

        impl Soft {
            pub const ALL: &[Soft] = &[$(Soft::$name,)*];

            pub fn word(self) -> &'static str {
                match self {
                    $(Soft::$name => $word,)*
                }
            }
        }
    };
}

soft! {
    /// `record P = { x : Int }`
    Record = "record",
    /// `trait Show a where`
    Trait = "trait",
    /// `instance Show Int where`, `instance showInt : Show Int where`
    Instance = "instance",
    /// `macro twice where`
    Macro = "macro",
    /// `infixl 6 <+>`
    Infixl = "infixl",
    /// `infixr 5 <+>`
    Infixr = "infixr",
    /// `infix 4 <+>`
    Infix = "infix",
    /// `use M as N`
    As = "as",
    /// `{auto o : Ord a}`
    Auto = "auto",
    /// `return x -> e`, a clause of a `handle`'s
    Return = "return",
    /// `f Nil impossible`
    Impossible = "impossible",
}

impl Soft {
    pub fn of(word: &str) -> Option<Soft> {
        Soft::ALL.iter().copied().find(|k| k.word() == word)
    }
}

/// Every keyword that is a word, reserved and soft: what completion offers
/// (and so not `mod`, which is reserved and has no use yet).
pub fn words() -> impl Iterator<Item = &'static str> {
    RESERVED.iter().copied().filter(|w| *w != "mod" && w.is_ascii()).chain(Soft::ALL.iter().map(|k| k.word()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Token;
    use std::collections::BTreeSet;

    /// Every `#[token("...")]` that is a word (or the infinite grade) is
    /// listed, and nothing else is: a keyword given a token and not listed
    /// here would be coloured by nothing.
    #[test]
    fn every_word_with_a_token_is_listed() {
        let source = include_str!("token.rs");
        let tokens: BTreeSet<&str> = source
            .split("#[token(\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .filter(|t| t.chars().all(|c| c.is_alphabetic() || c == '∞') && !t.is_empty())
            .collect();
        assert_eq!(tokens, RESERVED.iter().copied().collect::<BTreeSet<_>>());
    }

    #[test]
    fn a_reserved_word_is_no_name_and_a_soft_one_is() {
        for w in RESERVED {
            let lexed = crate::tokenize(w);
            assert_eq!(lexed.tokens.len(), 1, "{w}");
            assert!(!matches!(lexed.tokens[0].node, Token::LowerIdent(_) | Token::UpperIdent(_) | Token::Error), "{w}");
        }
        for k in Soft::ALL {
            assert_eq!(crate::tokenize(k.word()).tokens[0].node, Token::LowerIdent(k.word().into()));
            assert_eq!(Soft::of(k.word()), Some(*k));
        }
        assert_eq!(Soft::of("otherwise"), None);
    }
}

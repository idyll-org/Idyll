//! A guided tour of the language: its steps, taken at the line REPL's prompt
//! (`:tour`) or in the notebook (see [`crate::notebook::tour`]).
//!
//! At the line REPL, `:tour` shows a step and then gets out of the way: the prompt afterwards
//! is the ordinary one, so anything can be typed, run and changed before
//! `:next` moves on.  A tutorial you read teaches you what someone else
//! typed; this is the thing itself, with the explanation beside it.
//!
//! Each step carries examples, and `:try` puts the next one *on the prompt*
//! rather than running it, so it can be read, edited, and then run.
//!
//! The tour grows with the language: each feature that lands gets a step,
//! in the section it belongs to (see ROADMAP.md).  The tests below replay
//! every example through the same session the REPL uses, in order, so a
//! step may build on the ones before it and no step can quietly go stale.

/// Which part of the tour a step belongs to.  Each is one stretch of the
/// tour, in this order, so that `:tour grades` means "start there".
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Section {
    /// Enough to write something.
    Basics,
    /// Grades: how many times things are used, and saying so.
    Grades,
    /// Types as values: universes, polymorphism, implicit arguments.
    Dependent,
    /// Equations, indexed families, and matching that teaches the types.
    Matching,
    /// Rows on arrows, divergence, and the program's own effects.
    Effects,
    /// Namespaces: constructors under their types, `use`, packages.
    Modules,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::Basics,
        Section::Grades,
        Section::Dependent,
        Section::Matching,
        Section::Effects,
        Section::Modules,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Basics => "the basics",
            Section::Grades => "grades",
            Section::Dependent => "dependent types",
            Section::Matching => "pattern matching",
            Section::Effects => "effects",
            Section::Modules => "modules",
        }
    }

    /// What `:tour <word>` answers to.  (Numbers are steps, not sections.)
    pub fn named(word: &str) -> Option<Section> {
        match word {
            "basics" | "basic" => Some(Section::Basics),
            "grades" | "grade" | "linearity" => Some(Section::Grades),
            "dependent" | "types" => Some(Section::Dependent),
            "matching" | "patterns" | "match" => Some(Section::Matching),
            "effects" | "effect" | "handlers" => Some(Section::Effects),
            "modules" | "module" | "use" | "packages" => Some(Section::Modules),
            _ => None,
        }
    }

    /// Where this section starts, if it has any steps yet.
    pub fn first(self) -> Option<usize> {
        STEPS.iter().position(|s| s.section == self)
    }
}

/// One step: what it is about, what it says, and what to type.
pub struct Step {
    pub title: &'static str,
    pub section: Section,
    /// Lines, already wrapped: a paragraph rewrapped by the terminal reads
    /// worse than one broken where it means to break.
    pub text: &'static [&'static str],
    /// What to type, in order; `:try` offers the next one each time.
    pub examples: &'static [Example],
}

/// Something to type.  An entry can span several lines, as at the prompt.
pub struct Example {
    pub source: &'static str,
    /// The headline of the error it is there to show, for an example that
    /// is meant to be rejected.  The tests hold it to exactly that error.
    pub rejected_with: Option<&'static str>,
}

const fn ok(source: &'static str) -> Example {
    Example { source, rejected_with: None }
}

const fn rejected(source: &'static str, headline: &'static str) -> Example {
    Example { source, rejected_with: Some(headline) }
}

pub const STEPS: &[Step] = &[
    // -----------------------------------------------------------------------
    // The basics
    // -----------------------------------------------------------------------
    Step {
        title: "Expressions",
        section: Section::Basics,
        text: &[
            "The prompt checks what you type, runs it, and answers with its",
            "value and its type, as `value : type`.",
            "",
            "Enter runs an entry of one line once it is whole. One that is not",
            "goes on to the next line, and an entry of several lines ends with",
            "an empty one. Alt-Enter or Ctrl-J starts a new line.",
        ],
        examples: &[ok("1 + 2 * 3"), ok("\"hello\""), ok("10 - 3 < 5")],
    },
    Step {
        title: "Asking the REPL",
        section: Section::Basics,
        text: &[
            "`:t` checks an entry without running it. `:find` looks for a",
            "declaration by name, or by a type as Hoogle does: `:find Int -> String`",
            "finds `showInt`. Ctrl-F opens the same search over the prompt.",
            "",
            "`:prove` looks for a term of a type, and shows only what the checker",
            "accepts: `:prove {a : Type} -> a -> a` finds `\\x -> x`.",
            "",
            "`:ir` shows what a block of code is at every stage of the compiler,",
            "from tokens to Cut, which Idyll's runtimes run. Run one of",
            "these, then `:ir`.",
        ],
        examples: &[ok("showInt (6 * 7)"), ok("\\(x : Int) -> x + 1")],
    },
    Step {
        title: "Strings",
        section: Section::Basics,
        text: &[
            "`++` joins strings, and `showInt` writes an `Int` as one: the",
            "runtime prints only strings, so a number is shown by the",
            "program before it is printed.",
        ],
        examples: &[ok("\"forty\" ++ \"-\" ++ \"two\""), ok("\"n = \" ++ showInt (40 + 2)")],
    },
    Step {
        title: "Characters",
        section: Section::Basics,
        text: &[
            "A `Char`, `'a'`, is one Unicode character. A string is UTF-8:",
            "`Std.String.byteLength` and `Std.String.slice` count its bytes,",
            "and `Std.String.chars` gives its characters. `Std.String` and",
            "`Std.Char` have the rest: splitting, trimming, `toInt`, `isDigit`.",
        ],
        examples: &[ok("Std.Char.code 'A'"), ok("Std.String.chars \"héllo\""), ok("Std.String.slice \"hello\" 1 3")],
    },
    Step {
        title: "Sized numbers and floats",
        section: Section::Basics,
        text: &[
            "Besides `Int` there are `Int8` .. `Int32` and `UInt8` .. `UInt64`,",
            "which wrap at their width, and `Float` and `Float32`. A literal",
            "is read at the type wanted: an `Int`, or with a point a `Float`,",
            "if nothing says. Types never mix; `toInt`, `toFloat`, `toInt8`",
            "and `floor` convert.",
        ],
        examples: &[ok("(127 : Int8) + 1"), ok("1.5 * 2.0"), ok("toUInt8 300"), ok("floor 2.75")],
    },
    Step {
        title: "Functions",
        section: Section::Basics,
        text: &[
            "A function is written `\\x -> body`, with the parameter's type in",
            "parentheses. Application is juxtaposition: `f x`, no brackets.",
            "",
            "A function has no value worth printing, so the prompt shows just",
            "its type.",
        ],
        examples: &[ok("(\\(x : Int) -> x * 2) 21"), ok("\\(x : Int) (y : Int) -> x + y")],
    },
    Step {
        title: "Definitions",
        section: Section::Basics,
        text: &[
            "At the top level, a definition is an equation with no keyword,",
            "as in Haskell, and its signature goes on a line of its own. A",
            "definition stays in scope for the entries after it, until",
            "`:reset`.",
        ],
        examples: &[
            ok("inc : Int -> Int\ninc n = n + 1"),
            ok("add : Int -> Int -> Int\nadd x y = x + y"),
            ok("add (inc 1) 40"),
        ],
    },
    Step {
        title: "Operators and sections",
        section: Section::Basics,
        text: &[
            "An operator is defined as a function is, written between its",
            "arguments, and `infixl 6 <+>` says how it groups: to the left,",
            "as tightly as `+`. A name in backticks is an operator too.",
            "",
            "A section is an operator waiting for one of its operands: `(+ 1)`",
            "adds one, and `(10 -)` takes from ten.",
        ],
        examples: &[
            ok("infixl 6 <+>
(<+>) : Int -> Int -> Int
a <+> b = a * 10 + b"),
            ok("(1 <+> 2 <+> 3, 1 <+> 2 * 3)"),
            ok("((+ 1) 2, (10 -) 3)"),
        ],
    },
    Step {
        title: "Let and layout",
        section: Section::Basics,
        text: &[
            "`let` binds local names. Layout is significant, as in Haskell:",
            "the bindings of a `let` line up in a column, and `in` ends them.",
            "",
            "Only the first line shows the prompt, so a continuation line",
            "looks two columns further left than it is.",
        ],
        examples: &[ok("let x = 5 in x * 2"), ok("let x = 1\n    y = 2\n in x + y")],
    },
    Step {
        title: "Data types",
        section: Section::Basics,
        text: &[
            "`data` declares a type and its constructors, and `case` takes a",
            "value apart, one alternative per constructor. The alternatives",
            "line up, like a `let`'s bindings.",
            "",
            "A constructor lives under its type, `Op.Add`; `use Op.*` brings",
            "them all into scope bare.",
        ],
        examples: &[
            ok("data Op = Add | Sub
use Op.*"),
            ok("apply : Op -> Int -> Int -> Int\napply op x y = case op of\n  Add -> x + y\n  Sub -> x - y"),
            ok("apply Sub 10 3"),
            ok("if apply Add 1 1 == 2 then \"yes\" else \"no\""),
        ],
    },
    Step {
        title: "A constructor named for its type",
        section: Section::Basics,
        text: &[
            "A type with one constructor gives it the type's name. The bare",
            "name is then the type where a type is written, and the",
            "constructor in an expression or a pattern; `Point.Point` is always",
            "the constructor.",
        ],
        examples: &[
            ok("data Point = Point Int Int
use Point.*"),
            ok("mirror : Point -> Point\nmirror (Point x y) = Point y x"),
            ok("mirror (Point 1 2)"),
        ],
    },
    Step {
        title: "Lists and recursion",
        section: Section::Basics,
        text: &[
            "Lists are an ordinary data type; only the spelling is built in.",
            "`::` is infix, in expressions and in patterns.",
            "",
            "A recursive definition needs its signature, since there is",
            "nothing else to check its recursive calls against.",
        ],
        examples: &[
            ok("1 :: 2 :: 3 :: Nil"),
            ok("sum : List Int -> Int\nsum xs = case xs of\n  Nil -> 0\n  y :: ys -> y + sum ys"),
            ok("sum (1 :: 2 :: 3 :: Nil)"),
        ],
    },
    Step {
        title: "Pipes",
        section: Section::Basics,
        text: &[
            "`x |> f` is `f x`. When a value goes through one function after",
            "another, a chain of pipes says so in the order it happens. Each",
            "step is given the value as its last argument, and a pipe costs",
            "nothing when the program runs.",
        ],
        examples: &[
            ok("3 |> (* 2) |> (+ 1)"),
            ok("use Std.Collections.List (filter, map)"),
            ok("#[1, 2, 3, 4] |> filter (\\x -> x % 2 == 0) |> map (\\x -> x * x) |> sum"),
        ],
    },
    Step {
        title: "Tuples",
        section: Section::Basics,
        text: &[
            "`(1, True)` is a pair, the prelude's `Pair`, in a term, a pattern",
            "or a type. A longer tuple nests to the right: `(a, b, c)` is",
            "`(a, (b, c))`.",
        ],
        examples: &[
            ok("swap : (Int, Bool) -> (Bool, Int)\nswap (n, b) = (b, n)"),
            ok("swap (1, True)"),
        ],
    },
    Step {
        title: "Records",
        section: Section::Basics,
        text: &[
            "`record` declares a type with named fields: built with them in any",
            "order, read with `.`, updated with `{ p | x = .. }`, and matched by",
            "name. A field's type may mention the fields before it.",
        ],
        examples: &[
            ok("record Size = { width : Int, height : Int }"),
            ok("area : Size -> Int\narea s = s.width * s.height"),
            ok("taller : Size -> Size\ntaller s = { s | height = s.height * 2 }"),
            ok("area (taller (Size { width = 3, height = 4 }))"),
        ],
    },
    Step {
        title: "Field puns",
        section: Section::Basics,
        text: &[
            "A field set to a variable of its own name can be written as the",
            "name alone: the pattern `Size { width, height }` binds both, and",
            "`Size { width, height }` builds one from them.",
        ],
        examples: &[
            ok("turned : Size -> Size
turned (Size { width, height }) = Size { width = height, height = width }"),
            ok("(turned (Size { width = 3, height = 4 })).width"),
        ],
    },
    Step {
        title: "Arrays",
        section: Section::Basics,
        text: &[
            "`#[10; 20; 30]`, with semicolons, is an array: any element in",
            "constant time. `Array.length`, `Array.set`, `Array.push` and the",
            "rest are `Std.Collections.Array`'s. An array is persistent,",
            "setting an element gives a new one, and is changed in place when",
            "nothing else holds it. `Array.get` answers `Nothing` for an index",
            "outside it; `Array.atProved` cannot fail, given `Array.inBounds`'s",
            "proof it is inside.",
        ],
        examples: &[
            ok("#[10; 20; 30]"),
            ok("use Std.Collections.Array as Array"),
            ok("Array.set #[10; 20; 30] 1 99"),
            ok("Array.length (Array.push #[1; 2] 3)"),
        ],
    },
    // -----------------------------------------------------------------------
    // Linearity and grades
    // -----------------------------------------------------------------------
    Step {
        title: "Grades",
        section: Section::Grades,
        text: &[
            "Every binder has a grade: how many times the body uses it. It is",
            "written in brackets before the binder's type, so `(x : [2] Int)`",
            "says the function uses `x` exactly twice. A bare number is exact:",
            "`[2]` is not \"up to twice\", and using `x` once is as wrong as",
            "using it three times.",
            "",
            "`[1]` is exactly once, or linear. That is what lets a type",
            "describe a resource, such as memory that must be freed once, and",
            "not just data. `[0]` is never: the argument is erased before the",
            "program runs, which is what a type passed to a function wants.",
        ],
        examples: &[
            ok("\\(x : [2] Int) -> x + x"),
            rejected("\\(x : [1] Int) -> x + x", "usage mismatch"),
            rejected("\\(x : [2] Int) -> x", "usage mismatch"),
            ok("\\(x : [0] Int) -> 5"),
        ],
    },
    Step {
        title: "Ranges",
        section: Section::Grades,
        text: &[
            "A grade can be a range. `0..1` is \"at most once\" (affine), and",
            "`1..inf` is \"at least once\" (relevant). Empty brackets, `[]`,",
            "are `0..inf`: any number of times.",
            "",
            "A usage fits a grade when every count it might be is allowed:",
            "`1` fits `0..1`, but `0..1` does not fit `1`. Only one way of an",
            "`if` or a `case` runs, so a variable used on one way and not the",
            "other is used `0..1` times.",
        ],
        examples: &[
            ok("\\(x : [0..1] Int) -> 7"),
            rejected("\\(x : [0..1] Int) -> x + x", "usage mismatch"),
            ok("\\(x : [0..1] Int) (b : Bool) -> if b then x else 0"),
            rejected("\\(x : [1] Int) (b : Bool) -> if b then x else 0", "usage mismatch"),
            ok("\\(x : [] Int) -> x + x + x"),
        ],
    },
    Step {
        title: "Grades nobody wrote",
        section: Section::Grades,
        text: &[
            "Most binders say nothing, and get a grade anyway. A lambda's",
            "binder gets `[]`, so ordinary code reads as in any functional",
            "language. A definition's parameter gets the tightest grade its",
            "body allows, of `1`, `0..1` and `[]` (never `0`, which would",
            "erase it: write `[0]` for that). The prompt shows what it found,",
            "as `(_ : [1] Int)`; `[]` it leaves out.",
            "",
            "`withDefault` uses `d` on one of its two equations, so `d` is",
            "`[0..1]`. The grade sits on the binder and is part of the type,",
            "so a caller sees it, and passes a plain value.",
        ],
        examples: &[
            ok("inc : Int -> Int\ninc n = n + 1"),
            ok("double : Int -> Int\ndouble n = n + n"),
            ok("data Maybe a = Nothing | Just a\nuse Maybe.*"),
            ok("withDefault : {a : Type} -> a -> Maybe a -> a\nwithDefault d Nothing = d\nwithDefault d (Just x) = x"),
            ok("withDefault 0 (Just 42)"),
        ],
    },
    Step {
        title: "Grades flow through calls",
        section: Section::Grades,
        text: &[
            "Handing something to a parameter of grade `s` uses it `s` times,",
            "and so everything in it. `inc` uses its argument once, so a",
            "linear `y` may go to it; `double` uses its own any number of",
            "times, so `y` may not. Applying `f` twice needs `f` twice, and",
            "the inner `f x` is used as often as `f` uses its argument.",
        ],
        examples: &[
            ok("\\(y : [1] Int) -> inc y"),
            rejected("\\(y : [1] Int) -> double y", "usage mismatch"),
            ok("\\(f : [2] (x : [1] Int) -> Int) (x : [1] Int) -> f (f x)"),
        ],
    },
    Step {
        title: "Linear modules",
        section: Section::Grades,
        text: &[
            "A module that starts with `@linear` makes `1` the default: every",
            "binder in it that says nothing is linear, and nothing is worked",
            "out. A type printed there says `(x : [] Int)` for one that is",
            "not. At the prompt, an entry may start with it.",
        ],
        examples: &[
            rejected("@linear\n\\(x : Int) -> x + x", "usage mismatch"),
            ok("@linear\n\\(x : Int) -> x"),
        ],
    },
    Step {
        title: "Brackets in three places",
        section: Section::Grades,
        text: &[
            "Brackets mean three things, told apart by where they stand:",
            "",
            "- before a binder's type, `(x : [2] Int)`: the binder's grade,",
            "  how often the function uses `x`;",
            "- after a type, `Int [2]`: a box type, a value that carries a",
            "  grade with it, an `Int` its opener may use twice;",
            "- around an expression or a pattern, `[e]` and `[x]`: building",
            "  a box, and opening one.",
            "",
            "(After a function, `f [x]` is `f` applied to the box `[x]`.)",
            "",
            "So `(x : [1] Int [2])` has both: `x` is a box of an `Int` that",
            "may be used twice, and the function uses the box itself once.",
            "The grade before the type counts uses of the binder; the one",
            "after counts uses of what is in the box. A box type comes after",
            "because it is part of the type, as `List` is: it can stand where",
            "there is no binder, in a result or inside another type.",
        ],
        examples: &[
            ok("Int [2]"),
            ok("\\(x : [1] Int [2]) -> x"),
            ok("\\(x : [2] Int) -> [x]"),
        ],
    },
    Step {
        title: "Why boxes",
        section: Section::Grades,
        text: &[
            "A grade on a binder describes that binder, and some values have",
            "none: a result, a constructor's field, a list's element. A field",
            "is linear, `[1]`, in every module, so that a pair or a `Maybe`",
            "can hold anything, even a mutable array, and what comes out of a",
            "value has its grade. So both halves of a linear pair are used",
            "once at most. A box in the field says otherwise, since a box",
            "carries its grade wherever it goes: open it, and its grade is",
            "the one that counts.",
        ],
        examples: &[
            rejected("\\(p : [1] (Int, Int)) -> case p of (a, b) -> a + a + b", "usage mismatch"),
            ok("\\(p : [1] (Int [], Int)) -> case p of (box, b) -> let [a] = box in a + a + b"),
        ],
    },
    Step {
        title: "Building a box",
        section: Section::Grades,
        text: &[
            "`[e]` builds a box. Whoever opens an `Int [3]` may use it three",
            "times, so to build one, everything `e` uses is used three times",
            "over: boxing multiplies. That is why boxes are sound: a box never",
            "lets anything be used more often than it was given. `foo`'s",
            "result mentions `x` once and `y` twice, and must be good for 3",
            "uses, so it needs `x` 3 times and `y` 6 times.",
            "",
            "With no type to say, a box's grade is worked out from how it is",
            "opened, and is an error if nothing says.",
        ],
        examples: &[
            ok("foo : Int [3] -> Int [6] -> Int [3]\nfoo [x] [y] = [x + y + y]"),
            rejected("foo : Int [3] -> Int [5] -> Int [3]\nfoo [x] [y] = [x + y + y]", "usage mismatch"),
            rejected("\\(y : [1] Int) -> ([y] : Int [2])", "usage mismatch"),
            ok("let [n] = [3] in n + n"),
            rejected("[3]", "unsolved metavariable"),
        ],
    },
    Step {
        title: "Opening a box",
        section: Section::Grades,
        text: &[
            "The pattern `[x]` opens a box, in a `let`, a lambda, or in place",
            "of a parameter. Inside, `x` has the box's grade, exactly. The box",
            "itself is used once, by being opened: that is the `[1]` the",
            "prompt shows before `copy`'s `Int [2]`.",
            "",
            "A box pattern may not stand among patterns being matched yet, so",
            "a function that matches too opens its box in an equation of",
            "variables only, then matches with `case`.",
        ],
        examples: &[
            ok("copy : Int [2] -> Int\ncopy [x] = x + x"),
            ok("copy [21]"),
            rejected("\\(b : Int [2]) -> let [x] = b in x", "usage mismatch"),
            ok("fromMaybe : Int [0..1] -> Maybe Int -> Int\nfromMaybe [d] m = case m of\n  Nothing -> d\n  Just x -> x"),
            ok("fromMaybe [0] Nothing"),
        ],
    },
    Step {
        title: "Nothing is boxed for you",
        section: Section::Grades,
        text: &[
            "`Int [2]` and `Int` are different types, and so are `Int [1]`",
            "and `Int [0..1]`: there is no conversion between them. So a",
            "caller writes the brackets, `copy [21]`, which says at the call",
            "that it hands over something to be used twice, and lets the",
            "checker charge what is in it. To change a box's grade, open it",
            "and build a new one, if what it had allows the new one.",
            "",
            "A grade on a binder is usually simpler: `withDefault` needs no",
            "box where `fromMaybe` does. Reach for a box where there is no",
            "binder to put the grade on.",
        ],
        examples: &[
            rejected("copy 21", "type mismatch"),
            rejected("\\(b : Int [1]) -> fromMaybe b Nothing", "type mismatch"),
            ok("\\(b : Int []) -> let [x] = b in fromMaybe [x] Nothing"),
            ok("withDefault 0 Nothing"),
        ],
    },
    Step {
        title: "Boxes and Linear Haskell",
        section: Section::Grades,
        text: &[
            "Linear Haskell's arrow is linear or not, `a %1 -> b` or `a -> b`,",
            "and `Ur a` is a value that may be used freely even where it is",
            "met in linear code. `a []` is Idyll's `Ur a`: `[e]` builds it",
            "where Haskell writes `Ur e`, and `[x]` opens it where Haskell",
            "matches `Ur x`. Idyll's box takes any grade, `Int [2]` or",
            "`Int [0..1]`, as Granule's does, and so does a binder.",
        ],
        examples: &[
            ok("ur : {a : Type} -> (x : [] a) -> a []\nur x = [x]"),
            ok("unur : {a : Type} -> a [] -> a\nunur [x] = x"),
            ok("unur (ur 5)"),
        ],
    },
    Step {
        title: "Linear types",
        section: Section::Grades,
        text: &[
            "Some values must never be shared, whatever binder holds them:",
            "a mutable array is written in place, and would be seen changing",
            "through another name. So `MArray` is a linear type, as is any",
            "data type holding one: a value of it is used at most once, in",
            "every module, never boxed, and never given to something that",
            "might use it twice. Each write gives the array back.",
        ],
        examples: &[
            ok("use Std.Collections.Mut.Array (MArray, new, write, freeze, readOr)"),
            rejected(
                "twice : MArray Int -> (Array Int, Array Int)\ntwice m = (freeze (write m 0 1), freeze m)",
                "a linear value used more than once",
            ),
            rejected("\\(m : MArray Int) -> [m]", "a linear value boxed"),
            ok("freeze (write (write (new 3 0) 0 7) 2 9)"),
        ],
    },
    Step {
        title: "Reading what is linear",
        section: Section::Grades,
        text: &[
            "A read gives the array back beside what it read, in a pair. The",
            "pair holds a linear array, so it is linear, and what comes out of",
            "it would be used once. So the element comes boxed, `Int []`, and",
            "once opened may be used freely. That is sound because the array",
            "was given it at `[]`: `write` takes `(x : [] a)`.",
            "",
            "That is why `Std.Collections.Mut`'s reads answer `(a [], ..)`,",
            "and its vector's `get` answers `(Maybe a [], Vector a)`. A box",
            "type takes in the whole application before it, so `Maybe a []`",
            "is a box of a whole `Maybe a`, and `Maybe (a [])` would be a",
            "`Maybe` of a box.",
        ],
        examples: &[ok(
            "case readOr 0 (write (new 3 0) 1 7) 1 of\n  (b, m) -> let [x] = b in (x + x, freeze m)",
        )],
    },
    Step {
        title: "Grade polymorphism",
        section: Section::Grades,
        text: &[
            "Grades are terms of type `Grade`, so a function can take one, in",
            "braces (the next section explains those). Read `app`'s type from",
            "the inside out: `a [r]` is a box good for `r` uses, and",
            "`(x : [1] a [r])` is a parameter that takes such a box and uses",
            "the box once. So `f` is any function handed a box of `r` that",
            "it opens once, and `app` is handed a box to match.",
            "",
            "`app f [x] = f [x]` opens its box, so `x` has grade `r`, and",
            "builds a new one for `f`. Boxing multiplies: `[x]` for an `r`",
            "box uses `x` `r` times, which is what `x` has.",
            "",
            "Grades are compared up to arithmetic: calling `f` twice on `[x]`",
            "uses `x` `r + r` times, which is `2 * r`.",
        ],
        examples: &[
            ok("app : {a b : Type} {r : Grade} -> ((x : [1] a [r]) -> b) -> a [r] -> b\napp f [x] = f [x]"),
            ok("app copy [4]"),
            rejected("\\(y : [1] Int) -> app copy [y]", "usage mismatch"),
            ok("both : {r : Grade} -> ((x : [1] Int [r]) -> Int) [2] -> Int [r + r] -> Int\nboth [f] [x] = f [x] + f [x]"),
            rejected("once : {r : Grade} -> ((x : [1] Int [r]) -> Int) [2] -> Int [r] -> Int\nonce [f] [x] = f [x] + f [x]", "usage mismatch"),
            ok("both [copy] [3]"),
        ],
    },
    // -----------------------------------------------------------------------
    // Dependent types
    // -----------------------------------------------------------------------
    Step {
        title: "Types are values",
        section: Section::Dependent,
        text: &[
            "Types are ordinary terms, so they have types too. `Int` is a",
            "`Type`, but `Type` can't be one: that would let a program loop",
            "with no recursion in it (Girard's paradox). So universes form",
            "a tower, each in the next, and a type in one universe fits in",
            "every larger one.",
        ],
        examples: &[
            ok("Int"),
            ok("Type"),
            ok("(Int : Type 1)"),
            rejected("(Type : Type)", "type mismatch"),
        ],
    },
    Step {
        title: "Polymorphism",
        section: Section::Dependent,
        text: &[
            "Since types are values, a function can take one. The type is",
            "only used in other types, never computed with, so its grade is",
            "`0` and it is erased before the program runs.",
            "",
            "A function type over `Type` lives a universe up, in `Type 1`.",
        ],
        examples: &[
            ok("(a : [0] Type) -> a -> a"),
            ok("identity : (a : [0] Type) -> a -> a\nidentity a x = x"),
            ok("identity Int 3"),
            ok("identity Bool True"),
        ],
    },
    Step {
        title: "Implicit arguments",
        section: Section::Dependent,
        text: &[
            "An argument in braces is implicit: it is worked out from the",
            "others, so it isn't written at the call. Implicit arguments are",
            "erased unless they say otherwise. To say one yourself, write it",
            "in braces at the call: `id {Int} 3`.",
        ],
        examples: &[
            ok("id : {a : Type} -> a -> a\nid x = x"),
            ok("id 3"),
            ok("id \"implicitly a String\""),
            ok("id {Int} 3"),
        ],
    },
    Step {
        title: "Auto arguments",
        section: Section::Dependent,
        text: &[
            "`{auto d : t}` is an argument found by searching for something of",
            "type `t`: the auto binders in scope, then the definitions marked",
            "`@hint`. `t => ..` is one with no name. A record of functions,",
            "found by its type, is what a trait is: see the next step.",
        ],
        examples: &[
            ok("record Describe (a : Type) = { describe : a -> String }"),
            ok("@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = showInt }"),
            ok("say : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x"),
            ok("say 42"),
        ],
    },
    Step {
        title: "Traits",
        section: Section::Dependent,
        text: &[
            "A trait is that record, written as what it means: methods, some",
            "with defaults, and instances that give them for a type. Each",
            "method is found by the type it is used at, and an instance may",
            "want instances of its own, `Measure a => Measure (List a)`. Two of one",
            "trait for types that unify are an error, so a search never has",
            "two to choose from; a named one, `instance big : ..`, is only",
            "ever given by hand, `measure @{big} 3`.",
        ],
        examples: &[
            ok("trait Measure (a : Type) where\n  measure : a -> Int\n  big : a -> Bool\n  big x = 10 < measure x"),
            ok("instance Measure Int where\n  measure n = n"),
            ok("instance Measure a => Measure (List a) where\n  measure Nil = 0\n  measure (x :: xs) = measure x + measure xs"),
            ok("(measure (3 :: 4 :: Nil), big 12)"),
        ],
    },
    Step {
        title: "Literals in generic code",
        section: Section::Dependent,
        text: &[
            "A number literal takes the type wanted. Where that is a type",
            "variable, it is read through the variable's `Integer` instance,",
            "`fromInt` (`Floating`'s `fromFloat`, for one with a point), so",
            "code written once for every integer type may still say `2`. What",
            "wants several traits lists them, `(Integer n, Display n) =>`.",
        ],
        examples: &[
            ok("double : {n : Type} -> Integer n => n -> n
double k = 2 * k"),
            ok("(double 21, double (toUInt8 200), double (toInt16 4))"),
        ],
    },
    Step {
        title: "Naming what was implicit",
        section: Section::Dependent,
        text: &[
            "In a pattern, `{n}` names the implicit argument the type binds",
            "next, and `@{d}` the auto one: as a lambda's binder or among an",
            "equation's patterns, where `{p}` may match it too. It is still",
            "erased unless its binder gives it a grade. A type can keep the",
            "instance it was made with this way: `SortedBy a @{o} = Sorted a o`.",
        ],
        examples: &[
            ok("doubled : {n : [] Int} -> Int\ndoubled = \\{n} -> n * 2"),
            ok("doubled {21}"),
            ok("loud : {auto d : Measure Int} -> Int -> Int\nloud @{m} x = m.measure x * 10"),
            ok("loud 4"),
        ],
    },
    Step {
        title: "Associated types",
        section: Section::Dependent,
        text: &[
            "A trait's field may be a type, `Elem : Type`, as a record's may:",
            "each instance says what it is, `Elem = Int`, and `Elem c` is the",
            "one of the instance found for `c`. A type that is a function of",
            "another is said that way, rather than with functional",
            "dependencies.",
        ],
        examples: &[
            ok("trait Collection (c : Type) where\n  Elem : Type\n  none : c\n  put : Elem -> c -> c\n  elems : c -> List Elem"),
            ok("instance Collection (List Int) where\n  Elem = Int\n  none = Nil\n  put x xs = x :: xs\n  elems xs = xs"),
            ok("elems (put 1 (put 2 (none : List Int)))"),
            ok("(7 : Elem (List Int))"),
        ],
    },
    Step {
        title: "Holes",
        section: Section::Dependent,
        text: &[
            "Write `_` to have the checker work something out. It says what",
            "it found, as a warning; if nothing determines a hole, that is",
            "an error, and it tells you the type the hole needs.",
        ],
        examples: &[ok("identity _ 3"), rejected("let n : Int = _ in n", "unsolved hole")],
    },
    Step {
        title: "Goals",
        section: Section::Dependent,
        text: &[
            "Write `?name` for a goal you mean to come back to. The checker",
            "says the type wanted there and what is in scope, as a warning,",
            "and the rest of the program still checks and runs; reaching the",
            "goal stops the program, saying so. `:goals` lists those left.",
        ],
        examples: &[ok("triple : Int -> Int\ntriple n = ?todo"), ok("1 + 2")],
    },
    Step {
        title: "Grades in types",
        section: Section::Dependent,
        text: &[
            "A term isn't charged for its types: they are erased before the",
            "program runs. So `(a : [0] Type) -> (x : a) -> a` mentions `a`",
            "twice and uses it never. Computing with a type is a use, though:",
            "a function that returns `a` needs it at run time.",
            "",
            "Types are checked all the same, and a type that mentions a",
            "binder uses it there. So a binder has two grades,",
            "`(x : (s, r) a)`: `s` for the program, `r` for the types after",
            "it. `[s]` leaves the second at its default, any number, which is",
            "why it is rarely written. Below, `x`'s type and the result's each",
            "mention `a`, so the types use it twice.",
        ],
        examples: &[
            ok("(a : [0] Type) -> (x : a) -> a"),
            rejected("\\(a : [0] Type) -> a", "usage mismatch"),
            ok("(a : (0, 2) Type) -> (x : a) -> a"),
            rejected("(a : (0, 1) Type) -> (x : a) -> a", "usage mismatch"),
        ],
    },
    Step {
        title: "What a data type may hold",
        section: Section::Dependent,
        text: &[
            "A data type lives in `Type`, so its fields must be types in",
            "`Type`: one holding a `Type` would be a type of all types.",
            "",
            "And a type may appear in its own fields only to the right of",
            "every arrow. With `Bad (Bad -> Int)` you could apply what is",
            "inside a `Bad` to the `Bad` itself, and loop with no recursion",
            "anywhere. Inside another positive type, such as `List`, is fine.",
        ],
        examples: &[
            rejected("data U = U Type", "field too large for its data type"),
            rejected("data Bad = Bad (Bad -> Int)", "Bad is not strictly positive"),
            ok("data Rose a = Node a (List (Rose a))
use Rose.*"),
            ok("Node 1 (Node 2 Nil :: Nil)"),
        ],
    },
    // -----------------------------------------------------------------------
    // Pattern matching
    // -----------------------------------------------------------------------
    Step {
        title: "Equations",
        section: Section::Matching,
        text: &[
            "A function can be defined by several equations, tried in order.",
            "A pattern can be a literal, a variable, or `_` for anything.",
        ],
        examples: &[ok("name : Int -> String
name 0 = \"none\"
name 1 = \"one\"
name _ = \"many\""), ok("name 1")],
    },
    Step {
        title: "Constructors, nested",
        section: Section::Matching,
        text: &[
            "Constructor patterns nest, and take their fields apart as deep",
            "as you like. An argument pattern with fields is parenthesised,",
            "as in Haskell.",
        ],
        examples: &[
            ok("data Nat = Z | S Nat
use Nat.*"),
            ok("half : Nat -> Nat
half (S (S n)) = S (half n)
half _ = Z"),
            ok("half (S (S (S (S (S Z)))))"),
        ],
    },
    Step {
        title: "Guards",
        section: Section::Matching,
        text: &[
            "`| condition = result` picks the first condition that holds;",
            "`otherwise` always does. If none holds, matching goes on to",
            "the next equation.",
        ],
        examples: &[
            ok("sign : Int -> Int
sign n
  | n < 0 = 0 - 1
  | n == 0 = 0
  | otherwise = 1"),
            ok("sign (0 - 5) + 10 * sign 7"),
        ],
    },
    Step {
        title: "Where",
        section: Section::Matching,
        text: &[
            "`where` after an equation defines what its right-hand side uses,",
            "as a `let` does, but after it. With guards, what it defines is in",
            "scope in each guard and in what the guard chooses.",
        ],
        examples: &[
            ok("thrice : Int -> Int
thrice n
  | tripled < 0 = 0 - 1
  | tripled == 0 = 0
  | otherwise = 1
  where tripled = n * 3"),
            ok("thrice (0 - 2) + 10 * thrice 5"),
        ],
    },
    Step {
        title: "Coverage",
        section: Section::Matching,
        text: &[
            "Every case must be covered. What is missing is said as the",
            "patterns you would write for it; an equation nothing can reach",
            "is pointed out too.",
        ],
        examples: &[rejected(
            "both : Bool -> Bool -> Int
both True True = 1
both False _ = 0",
            "the patterns do not cover every case",
        )],
    },
    Step {
        title: "Fields keep their grade",
        section: Section::Matching,
        text: &[
            "What comes out of a value has its grade. A linear `Nat` gives a",
            "linear field, which may not be dropped; one that says nothing",
            "gives fields you may use or not. (A field that is a box keeps",
            "its own grade once opened: see the grades section's \"Why",
            "boxes\".)",
        ],
        examples: &[
            rejected("isZero : (m : [1] Nat) -> Bool
isZero Z = True
isZero (S n) = False", "usage mismatch"),
            ok("isZero : Nat -> Bool
isZero Z = True
isZero (S n) = False"),
            ok("isZero (S Z)"),
        ],
    },
    Step {
        title: "Sequences",
        section: Section::Matching,
        text: &[
            "`#[1, 2, 3]` is a list written out: `1 :: 2 :: 3 :: Nil`. (The",
            "`#` is because bare brackets are the grades'.) The same form is",
            "a pattern, of exactly that many elements.",
        ],
        examples: &[
            ok("#[1, 2, 3]"),
            ok("second : List Int -> Int
second #[_, y] = y
second _ = 0"),
            ok("second #[10, 20]"),
        ],
    },
    Step {
        title: "Indexed families",
        section: Section::Matching,
        text: &[
            "`data T : kind where` gives each constructor its whole type, so",
            "each can say which `T` it builds: a vector's length is in its",
            "type. A variable a signature mentions but does not bind, like",
            "`n` and `a`, is bound for you, implicitly.",
            "",
            "`@seq` names the constructors a literal `#[..]` of the type is",
            "built with, so a literal gets its length into its type too.",
        ],
        examples: &[
            ok("@seq(nil = VNil, cons = VCons)
data Vec : Nat -> Type -> Type where
  VNil : Vec Z a
  VCons : a -> Vec n a -> Vec (S n) a
use Vec.*"),
            ok("VCons 1 (VCons 2 VNil)"),
            ok("(#[1, 2, 3] : Vec (S (S (S Z))) Int)"),
        ],
    },
    Step {
        title: "Matching teaches the types",
        section: Section::Matching,
        text: &[
            "Matching a vector of length `S n` against `VNil` would need",
            "`S n` to be `Z`, which it cannot be: so there is no `VNil` case",
            "to write. In the `VCons` case, the checker knows the length.",
        ],
        examples: &[
            ok("vhead : Vec (S n) a -> a
vhead (VCons x xs) = x"),
            ok("vhead (VCons 7 VNil)"),
        ],
    },
    Step {
        title: "Computing in types",
        section: Section::Matching,
        text: &[
            "A recursive function that is sure to finish can compute in a",
            "type. `plus` recurs on a smaller `Nat` each time, so appending",
            "gives a vector as long as both.",
        ],
        examples: &[
            ok("plus : Nat -> Nat -> Nat
plus Z m = m
plus (S n) m = S (plus n m)"),
            ok("append : Vec n a -> Vec m a -> Vec (plus n m) a
append VNil ys = ys
append (VCons x xs) ys = VCons x (append xs ys)"),
            ok("append (VCons 1 VNil) (VCons 2 (VCons 3 VNil))"),
        ],
    },
    Step {
        title: "Proofs",
        section: Section::Matching,
        text: &[
            "An equality is a data type with one constructor, `Refl`, that",
            "only fits when both sides are the same. Matching on it teaches",
            "the checker they are, and a recursive function over proofs is",
            "a proof by induction.",
        ],
        examples: &[
            ok("data Eq : Nat -> Nat -> Type where
  Refl : Eq x x
use Eq.*"),
            ok("cong : Eq x y -> Eq (S x) (S y)
cong Refl = Refl"),
            ok("plusZero : (n : Nat) -> Eq (plus n Z) n
plusZero Z = Refl
plusZero (S k) = cong (plusZero k)"),
            ok("(Refl : Eq (plus (S Z) (S Z)) (S (S Z)))"),
        ],
    },
    Step {
        title: "Erased proofs",
        section: Section::Matching,
        text: &[
            "A proof is usually only there for the checker: given at grade",
            "`0`, it is erased. It can still be matched on when its type",
            "leaves it one constructor, since then there is nothing to look",
            "at. (That it really is `Refl` is safe to assume because erased",
            "code must be total: see the effects section.)",
            "",
            "A value with two constructors is different: telling `Z` from",
            "`S k` looks at it, which is a use, and so is returning it. What",
            "is erased is not there to look at.",
        ],
        examples: &[
            ok("cast : (p : [0] Eq n m) -> Vec n a -> Vec m a
cast Refl v = v"),
            rejected("peek : (n : [0] Nat) -> Bool
peek Z = True
peek (S k) = False", "usage mismatch"),
            ok("cast Refl (VCons 1 VNil)"),
        ],
    },
    Step {
        title: "Impossible",
        section: Section::Matching,
        text: &[
            "`Fin n` is the numbers below `n`, so there is no `Fin Z`. An",
            "equation can say a case cannot happen with `impossible`, and",
            "the checker makes sure it is right.",
        ],
        examples: &[
            ok("data Fin : Nat -> Type where
  FZ : Fin (S n)
  FS : Fin n -> Fin (S n)
use Fin.*"),
            ok("noFin : Fin Z -> Int
noFin i impossible"),
            rejected("nope : Nat -> Int
nope n impossible", "not impossible"),
        ],
    },
    Step {
        title: "Views and with",
        section: Section::Matching,
        text: &[
            "A view says something about a value in a type: `Parity n` says",
            "`n` is twice some `k`, or one more. `f n with e` matches on what",
            "`e` is, in equations of its own; `...` is the equation's own",
            "patterns again. Matching `Even k` teaches the checker that `n`",
            "is `dbl k`, as matching a vector teaches it the length.",
        ],
        examples: &[
            ok("dbl : Nat -> Nat
dbl Z = Z
dbl (S k) = S (S (dbl k))"),
            ok("data Parity : Nat -> Type where
  Even : (k : Nat) -> Parity (dbl k)
  Odd : (k : Nat) -> Parity (S (dbl k))
use Parity.*"),
            ok("parity : (n : Nat) -> Parity n
parity Z = Even Z
parity (S Z) = Odd Z
parity (S (S n)) with parity n
  ... | Even k = Even (S k)
  ... | Odd k = Odd (S k)"),
            ok("halveNat : Nat -> Nat
halveNat n with parity n
  ... | Even k = k
  ... | Odd k = k"),
            ok("halveNat (S (S (S (S (S Z)))))"),
        ],
    },
    Step {
        title: "Patterns by name",
        section: Section::Matching,
        text: &[
            "A definition marked `@match_pattern` can be named in a pattern:",
            "matching unfolds it to its constructors, so the pattern is",
            "checked, and covers its cases, as if it were written out.",
        ],
        examples: &[
            ok("@match_pattern
two : Nat
two = S (S Z)"),
            rejected("label : Nat -> String
label Z = \"zero\"
label two = \"two\"", "the patterns do not cover every case"),
            ok("label : Nat -> String
label Z = \"zero\"
label two = \"two\"
label _ = \"some\""),
            ok("label (S (S Z))"),
        ],
    },
    Step {
        title: "Codata",
        section: Section::Matching,
        text: &[
            "`data` says how a value is built; `codata` says how one is",
            "observed, by its destructors, upper case and applied with a dot.",
            "A definition gives what each observation answers, an equation",
            "for each, or a `cocase` with an alternative for each. Nothing is",
            "worked out until it is asked for, so a stream may go on for ever.",
        ],
        examples: &[
            ok("codata Stream (a : Type) where
  Head : Stream a -> a
  Tail : Stream a -> Stream a"),
            ok("nats : Int -> Stream Int
(nats n).Head = n
(nats n).Tail = nats (n + 1)"),
            ok("(nats 5).Tail.Tail.Head"),
            ok("evens : Int -> Stream Int
evens n = cocase
  Head -> n
  Tail -> evens (n + 2)"),
            ok("(evens 0).Tail.Tail.Head"),
        ],
    },
    // -----------------------------------------------------------------------
    // Effects
    // -----------------------------------------------------------------------
    Step {
        title: "Rows",
        section: Section::Effects,
        text: &[
            "What a function does besides give a result goes after its type:",
            "`a -> b ! e`. The row `e` is the effects it may have: one, `Div`,",
            "or several in braces, `{Div, Abort}`. `{}` is none, and so is",
            "leaving the row off: a function type with no row is a promise",
            "that calling it does nothing but compute.",
            "",
            "A lambda's row is whatever its body does, and a signature has to",
            "allow what its equations do. A function with fewer effects fits",
            "where more are allowed. A row can be a variable, `e`: whatever",
            "effects the function it is given has.",
        ],
        examples: &[
            ok("Int -> Int ! Div"),
            ok("Int -> Int ! {Div, Abort}"),
            ok("{e : Effect} -> (Int -> Int ! e) -> Int ! e"),
        ],
    },
    Step {
        title: "Div",
        section: Section::Effects,
        text: &[
            "`Div` is the effect of maybe never finishing. A recursion whose",
            "argument does not get smaller each time round, as the checker",
            "sees it, has to say `! Div`. It runs all the same.",
            "",
            "Or `@terminating`, on the line before the signature, vouches that",
            "it ends: a promise nothing checks.",
        ],
        examples: &[
            rejected(
                "count : Int -> Int
count n
  | n == 0 = 0
  | otherwise = count (n - 1)",
                "count may not terminate",
            ),
            ok("count : Int -> Int ! Div
count n
  | n == 0 = 0
  | otherwise = count (n - 1)"),
            ok("count 3"),
            ok("@terminating
countdown : Int -> Int
countdown n
  | n < 1 = 0
  | otherwise = countdown (n - 1)"),
            ok("countdown 3"),
        ],
    },
    Step {
        title: "Types are total",
        section: Section::Effects,
        text: &[
            "Nothing with effects gets into a type, where it could not keep",
            "its promise: a `count 1` in a type might never be finished.",
            "Nor into an erased argument, which is never run.",
        ],
        examples: &[
            ok("data IEq : Int -> Int -> Type where
  IRefl : IEq x x
use IEq.*"),
            rejected("(IRefl : IEq (count 1) 0)", "a type must be pure"),
            rejected("(\\(n : [0] Int) -> 1) (count 5)", "an erased argument must be pure"),
        ],
    },
    Step {
        title: "Your own effects",
        section: Section::Effects,
        text: &[
            "`effect` declares an effect and its operations, each with what",
            "it takes and what it gives. Calling an operation performs it,",
            "and that is all: what it does is up to a handler. At the top of",
            "a program only the runtime's effects are handled, so `sum3 ()`",
            "alone has an `Ask` nothing answers. And a signature with no row",
            "allows no effects, so one that asks has to say `! Ask`.",
            "",
            "`handle e with` has a clause for each operation, `op x k -> ..`:",
            "`x` is what the operation was given, and `k` is the rest of the",
            "computation from the operation on, waiting for its answer.",
            "`k 10` answers `ask ()` with `10` and goes on. The handler stays",
            "in force for the rest, so each of the three asks comes to it, and",
            "the `handle` as a whole no longer has `Ask` in its row.",
        ],
        examples: &[
            ok("effect Ask where
  ask : () -> Int"),
            ok("sum3 : () -> Int ! Ask
sum3 () = ask () + ask () + ask ()"),
            rejected("sum3 ()", "unhandled effects"),
            rejected("quiet : () -> Int
quiet () = ask ()", "effects not allowed"),
            ok("handle sum3 () with
  ask _ k -> k 10"),
        ],
    },
    Step {
        title: "What operations take",
        section: Section::Effects,
        text: &[
            "An operation takes as many arguments as its type has arrows, and",
            "its clause names each before `k`: `emit x k -> ..`. An argument",
            "comes to the clause at the grade the operation takes it at, so",
            "the clause must use it that often, `_` included. `emit` takes",
            "its `x` at `[1]`, so a clause for it uses `x` exactly once; to",
            "let a handler ignore an argument, or use it twice, the operation",
            "says so in its type, as `note` does with `[]`.",
        ],
        examples: &[
            ok("effect Sink where
  emit : (x : [1] Int) -> Int
  note : (s : [] String) -> ()"),
            rejected("handle emit 1 with
  emit _ k -> k 0
  note s k -> k ()", "usage mismatch"),
            ok("handle emit 20 + emit 1 with
  emit x k -> k (x * 2)
  note s k -> k ()"),
        ],
    },
    Step {
        title: "Not going on",
        section: Section::Effects,
        text: &[
            "A clause that never uses `k` is an exception: what it gives is",
            "what the whole `handle` gives, and the rest of the computation",
            "is dropped. `return` says what becomes of the value when the",
            "computation finishes instead. `Std.Exn` has this ready made:",
            "`throw`, and `catch` and `toResult` to handle it.",
        ],
        examples: &[
            ok("effect Fail where
  fail : () -> Int"),
            ok("safeDiv : Int -> Int -> Int ! Fail
safeDiv a b
  | b == 0 = fail ()
  | otherwise = a / b"),
            ok("handle safeDiv 7 0 with
  return x -> x
  fail _ k -> 0"),
        ],
    },
    Step {
        title: "Going on twice",
        section: Section::Effects,
        text: &[
            "`k` can be used more than once: here, to try both answers. How",
            "often a clause resumes is `k`'s grade, worked out from the",
            "clause itself. More than once needs the operation to allow it,",
            "with `@many`. Unmarked, an operation is resumed at most once,",
            "which is what lets it run on a stack.",
            "",
            "The mark is on the operation, not the handler, because the code",
            "that performs it is compiled knowing nothing of the handler that",
            "will take it. `Coin`'s `toss` is unmarked, so a handler may not",
            "resume it twice.",
        ],
        examples: &[
            ok("effect Choose where
  @many flip : () -> Bool"),
            ok("pick : () -> Int ! Choose
pick ()
  | flip () = 1
  | otherwise = 10"),
            ok("handle pick () with
  flip _ k -> k True + k False"),
            ok("effect Coin where
  toss : () -> Bool"),
            rejected("handle (if toss () then 1 else 2) with
  toss _ k -> k True + k False", "toss is resumed more than once"),
        ],
    },
    Step {
        title: "State, threaded by a handler",
        section: Section::Effects,
        text: &[
            "A clause's answer is the whole `handle`'s, so a handler that",
            "answers with a function can thread a value through: each clause",
            "takes the state so far, `\\s -> ..`, and calls `k` with what the",
            "operation gives back and the state to go on with. `return` ends",
            "it, here dropping the state, and the `handle` is applied to the",
            "state to start from. `tick` reads the count and adds one, so two",
            "ticks from `10` give `10 + 11`.",
            "",
            "`Std.State` is this effect, `get` and `put`, with `run`.",
        ],
        examples: &[
            ok("effect Counter where
  current : () -> Int
  set : Int -> ()"),
            ok("tick : () -> Int ! Counter
tick () =
  let n = current ()
      _ = set (n + 1)
  in n"),
            ok("(handle tick () + tick () with
  return x -> \\s -> x
  current _ k -> \\s -> k s s
  set s2 k -> \\s -> k () s2) 10"),
            ok("use Std.State as St"),
            ok("St.run 10 (\\() ->
  let n = St.get ()
      _ = St.put (n * 2)
  in n + 1)"),
        ],
    },
    Step {
        title: "Polymorphic effects",
        section: Section::Effects,
        text: &[
            "A row variable, bound for you like any other, lets a function",
            "take whatever effects the functions it is given have.",
        ],
        examples: &[
            ok("twice : (() -> Int ! e) -> Int ! e
twice f = f () + f ()"),
            ok("handle twice sum3 with
  ask _ k -> k 1"),
        ],
    },
    Step {
        title: "Different effects, one row",
        section: Section::Effects,
        text: &[
            "One row variable is enough for a function that runs two others:",
            "`compose f g` does what each does, and a function with fewer",
            "effects fits where more are allowed. `sum3` asks and `noisy`",
            "logs, so composing them is at `{Ask, Log}`.",
        ],
        examples: &[
            ok("effect Log where
  log : () -> ()"),
            ok("noisy : Int -> Int ! Log
noisy n = let _ = log () in n"),
            ok("compose : (b -> c ! e) -> (a -> b ! e) -> a -> c ! e
compose f g x = f (g x)"),
            ok("both () = compose noisy sum3 ()"),
            ok("handle (handle both () with { ask _ k -> k 1 }) with { log _ k -> k () }"),
        ],
    },
    Step {
        title: "Handling one effect of several",
        section: Section::Effects,
        text: &[
            "A row can end in a variable beside effects it names,",
            "`{Ask | e}`: `Ask`, and whatever else. A handler takes out the",
            "effect it handles and leaves the rest, so `runAsk` answers the",
            "asks of what it is given and gives back the rest of its row.",
            "`both` asks and logs, so `runAsk 10 both` still logs, and needs",
            "a handler of `Log` around it.",
        ],
        examples: &[
            ok("runAsk : Int -> (() -> a ! {Ask | e}) -> a ! e
runAsk n f = handle f () with
  ask _ k -> k n"),
            rejected("runAsk 10 both", "unhandled effects"),
            ok("handle runAsk 10 both with
  log _ k -> k ()"),
        ],
    },
    Step {
        title: "Resumed more than once",
        section: Section::Effects,
        text: &[
            "A row variable's kind is `Effect`: effects resumed at most once,",
            "which lets code polymorphic in it keep its continuations on a",
            "stack. `Choose`, with an `@many` operation, is `Effect []`, so",
            "`twice` refuses it. A function that takes such effects binds",
            "its row variable at `Effect []`, and takes the others too.",
        ],
        examples: &[
            rejected(
                "handle twice pick with
  flip _ k -> k True + k False",
                "these effects may be resumed more than once",
            ),
            ok("twiceM : {e : Effect []} -> (() -> Int ! e) -> Int ! e
twiceM f = f () + f ()"),
            ok("handle twiceM pick with
  flip _ k -> k True + k False"),
        ],
    },
    Step {
        title: "Naming a row",
        section: Section::Effects,
        text: &[
            "`effect Asking = {Ask, Div}` names a row, to use wherever an",
            "effect goes. It is a definition like any other, of a term of",
            "type `Effect`.",
        ],
        examples: &[
            ok("effect Asking = {Ask, Div}"),
            ok("sum6 : () -> Int ! Asking
sum6 () = sum3 () + sum3 ()"),
            ok("handle sum6 () with
  ask _ k -> k 2"),
        ],
    },
    Step {
        title: "The world",
        section: Section::Effects,
        text: &[
            "The runtime handles the effects in `Eff`: `Console`, `Fs`,",
            "`Process`, `Net`, `Random`, `Time`, `Thread`, `Div` and more. An",
            "operation of theirs nothing else handles, it does. (The tutorial",
            "lists them all.)",
            "",
            "`Console` only writes strings, with `writeOutput`; `writeLine` and",
            "`println` are prelude functions over it.",
        ],
        examples: &[
            ok("writeLine \"hello\""),
            ok("intBetween 1 7"),
            ok("exists \"README.md\""),
        ],
    },
    Step {
        title: "Loaded dice",
        section: Section::Effects,
        text: &[
            "The world's effects are effects like any other, so a handler of",
            "your own can take one: here, to test code that rolls dice with",
            "dice that always land in the middle. An operation takes as many",
            "arguments as its type has arrows, and `intBetween` takes two.",
        ],
        examples: &[
            ok("dice : () -> Int ! Random
dice () = intBetween 1 7"),
            ok("handle dice () + dice () with
  nextInt _ k -> k 4
  intBetween lo hi k -> k ((lo + hi) / 2)
  nextSeed _ k -> k 0"),
        ],
    },
    Step {
        title: "Giving up",
        section: Section::Effects,
        text: &[
            "`abort` gives up, with a message. It is an effect, `Abort`, so",
            "a function that may give up says so, and a handler can carry",
            "on instead. Unhandled, it writes the message to standard error",
            "and exits with status 1.",
        ],
        examples: &[
            ok("halve : Int -> Int ! Abort
halve n
  | n % 2 == 0 = n / 2
  | otherwise = abort \"odd\""),
            ok("handle halve 7 with
  abort m k -> let _ = writeError m in 0"),
        ],
    },
    Step {
        title: "Cells",
        section: Section::Effects,
        text: &[
            "A `Ref` is a cell that may be shared: held in many places, and",
            "changed through any of them. Making, reading and writing one is",
            "the effect `Mut`, which the runtime does itself, with no",
            "operations a handler could take. A union-find of type",
            "variables, or a function tied to itself through a cell, wants",
            "one; `Std.Ref` has `modify`, `swap` and the rest.",
        ],
        examples: &[
            ok("counter : () -> Int ! Mut
counter () =
  let r = Std.Ref.new 0
      _ = Std.Ref.set r 41
  in Std.Ref.get r + 1"),
            ok("counter ()"),
        ],
    },
    Step {
        title: "main",
        section: Section::Effects,
        text: &[
            "A program with a `main` runs it: `main : () -> () ! Eff` may do",
            "what the runtime handles, and nothing else, which is checked",
            "before it runs. Defining one here doesn't run it; `main ()`",
            "does.",
        ],
        examples: &[
            ok("main : () -> () ! Eff
main () = let _ = writeLine \"Hello, Idyll!\" in println (6 * 7)"),
            ok("main ()"),
        ],
    },
    // -----------------------------------------------------------------------
    // Modules
    // -----------------------------------------------------------------------
    Step {
        title: "Under their types",
        section: Section::Modules,
        text: &[
            "A constructor lives under its type, `Suit.Hearts`, even in the",
            "module that declares it, so two types may share a constructor's",
            "name. `use Suit.*` brings them all into scope bare, and",
            "`use Suit (Spades)` just the ones named.",
        ],
        examples: &[
            ok("data Suit = Hearts | Spades"),
            rejected("Hearts", "name not in scope: Hearts"),
            ok("Suit.Hearts"),
            ok("use Suit (Spades)"),
            ok("Spades"),
        ],
    },
    Step {
        title: "One name, several meanings",
        section: Section::Modules,
        text: &[
            "What a module defines and what its `use`s bring are one layer, so",
            "two things of one name there are no clash: the name is overloaded,",
            "and the type wanted where it is used says which is meant. A local",
            "name shadows instead, and so does your own name the prelude also",
            "has. When nothing settles it, the error lists every meaning.",
        ],
        examples: &[
            ok("use Std.Collections.List (length)"),
            ok("use Std.Collections.Array (length)"),
            ok("(length (1 :: 2 :: Nil), length #[4; 5])"),
        ],
    },
    Step {
        title: "Modules in a file",
        section: Section::Modules,
        text: &[
            "A module is a namespace: what it declares is its own, and reaches",
            "another module only through a `use`. Most modules are files, but",
            "a small one can be written inside another's file, indented under",
            "`module M where`. It is then the module `M` under the file's,",
            "exactly as if it were a file beside it, and needs a `use` like",
            "any other. Even inside, its constructors are under their type,",
            "so it says `use Shape.*` too.",
            "",
            "At the prompt a module block lasts for its own entry, so each",
            "example here is one entry, the block and its uses together.",
        ],
        examples: &[ok("module Shapes where
  data Shape = Circle Int | Square Int

  use Shape.*

  area : Shape -> Int
  area (Circle r) = 3 * r * r
  area (Square w) = w * w

use Shapes (Shape, area)
use Shapes.Shape.*

area (Circle 2)")],
    },
    Step {
        title: "What a use brings",
        section: Section::Modules,
        text: &[
            "- `use M`: every name `M` gives, bare; constructors stay under",
            "  their types.",
            "- `use M as C`: `C.x` for each, and nothing bare.",
            "- `use M (a, T)`: just those, bare. `use M as C (a)` does both.",
            "- `use M.T (K)` and `use M.T.*`: constructors of `T`, bare.",
            "",
            "A name can also be written in full with no `use` at all. What a",
            "`use` brings is for the module it is in: the next one says what",
            "it wants for itself.",
        ],
        examples: &[ok("module Shapes where
  data Shape = Circle Int | Square Int

  use Shape.*

  area : Shape -> Int
  area (Circle r) = 3 * r * r
  area (Square w) = w * w

use Shapes as S

(S.area (S.Shape.Square 3), Shapes.area (Shapes.Shape.Circle 1))")],
    },
    Step {
        title: "Visibility",
        section: Section::Modules,
        text: &[
            "A name is seen by its own module and the modules inside it, until",
            "it says more: `@pub(super)` for its parent's too, `@pub(pkg)` for",
            "the whole package, `@pub` for everyone who depends on it. A",
            "type's constructors and fields go with the type, a trait's",
            "methods with the trait.",
            "",
            "A package that never mentions visibility has none, so small",
            "programs need no marks. The moment one declaration is marked,",
            "the rules hold for all of them: once `balance` is `@pub`,",
            "`secret` is `Bank`'s own.",
        ],
        examples: &[
            ok("module Bank where
  balance : Int
  balance = secret + 1

  secret : Int
  secret = 41

Bank.secret"),
            rejected("module Bank where
  @pub
  balance : Int
  balance = secret + 1

  secret : Int
  secret = 41

Bank.secret", "secret is private to Bank"),
            ok("module Bank where
  @pub
  balance : Int
  balance = secret + 1

  secret : Int
  secret = 41

Bank.balance"),
        ],
    },
    Step {
        title: "Passing names on",
        section: Section::Modules,
        text: &[
            "A plain `use` keeps what it brings to itself. `@pub use` gives it",
            "on to whoever uses this module, which is how a library's root",
            "gathers its surface from its modules, and how Std's prelude is",
            "made. A path inside a file starts at the file's top, so `Outer`",
            "reaches its own `Inner` as `Outer.Inner`.",
        ],
        examples: &[
            rejected("module Outer where
  module Inner where
    @pub
    deep : Int
    deep = 7

  use Outer.Inner (deep)

Outer.deep", "Outer has no deep"),
            ok("module Outer where
  module Inner where
    @pub
    deep : Int
    deep = 7

  @pub use Outer.Inner (deep)

Outer.deep"),
        ],
    },
    Step {
        title: "Packages",
        section: Section::Modules,
        text: &[
            "A package is a directory with `src/`: `src/Main.idl` is its root,",
            "and `src/Math.idl` is the module `Math`, which another module",
            "reaches with `use App.Math (double)`, `use Math as M` (then",
            "`M.double`), or `App.Math.double` written in full. A name is",
            "private to its module until it says `@pub(pkg)`, or `@pub` for",
            "other packages too. In a package's directory, `idyll run` builds",
            "and runs it, and `idyll repl` has its definitions in scope. Here,",
            "the prelude's own `List`, in full:",
        ],
        examples: &[ok("List.Nil : List Int"), ok("Maybe.Just (List.Nil : List Int)")],
    },
    Step {
        title: "Dependencies",
        section: Section::Modules,
        text: &[
            "`idyll new Hello` makes a package and `idyll test` runs its tests.",
            "Its `Idyll.toml` names what it depends on, `Util = { path =",
            "\"../Util\" }` or `Json = { git = \"...\", version = \"1.2.0\" }`,",
            "and `Idyll.lock` pins each git dependency's commit until",
            "`idyll update`. A package is checked against the compiled ones it",
            "uses, and only what they make `@pub` crosses, bodies and all: a",
            "library's function computes in your types as your own would.",
            "Unchanged packages are not compiled again. A library offers:",
        ],
        examples: &[ok("@pub\nquadruple : Int -> Int\nquadruple n = n * 4"), ok("quadruple 10")],
    },
    Step {
        title: "The standard library",
        section: Section::Modules,
        text: &[
            "Every package has `Std`, the standard library, and needs no line in",
            "`Idyll.toml` for it; nothing of it is in scope until a `use` brings",
            "it. `Std.Collections` has lists, `Vec`s whose length is in their",
            "type, arrays, mutable arrays, an RRB `Vector`, and maps and sets, in",
            "order (`Map`, `Set`) or hashed (`HashMap`); `Std.Num` has integers,",
            "naturals with proofs about them, and `Fin` indices; and there are",
            "equality, `Maybe`, `Result`, `Either`, pairs and dependent pairs,",
            "sorting, strings, parsers, JSON, files, HTTP, threads, and effects",
            "for exceptions, state and generators. `:find Std.` lists it all.",
        ],
        examples: &[
            ok("use Std.Collections.List (map, reverse)"),
            ok("reverse (map (\\(x : Int) -> x * 2) #[1, 2, 3])"),
            // (under a name of its own: the tour has a `Vec` already)
            ok("use Std.Collections.Vec as Indexed\nuse Std.Num.Fin.Fin.*"),
            ok("Indexed.index (FS FZ) (Indexed.fromList #[10, 20, 30])"),
            ok("use Std.Collections.Vector (Vector, pushBack, pushFront, empty, toList)"),
            ok("toList (pushFront (pushBack (pushBack empty 2) 3) 1)"),
            ok("use Std.Collections.HashMap as HashMap"),
            ok("HashMap.lookup \"ada\" (HashMap.insert \"ada\" 36 HashMap.empty)"),
        ],
    },
];

/// Where a step is in the tour, for its heading.
pub fn heading(at: usize) -> String {
    format!("Step {} of {}: {}", at + 1, STEPS.len(), STEPS[at].title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use idyllic::pipeline::{Evaluation, Options, Session};
    use idyllic_diagnostics::OutputStyle;

    /// Every example, entered in the order the tour gives them, which is the
    /// order someone taking it would type them.  A tour whose examples do
    /// not work teaches, first of all, that the thing in front of you is
    /// broken.
    #[test]
    fn every_example_does_what_the_tour_says() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        let mut session = Session::default();
        for (i, step) in STEPS.iter().enumerate() {
            for ex in step.examples {
                let where_ = format!("step {} ({}): `{}`", i + 1, step.title, ex.source);
                let out = session.enter(ex.source, &opts).output;
                let errors: Vec<&str> =
                    out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.as_str()).collect();
                match ex.rejected_with {
                    None => {
                        assert!(errors.is_empty(), "{where_} has errors: {errors:?}");
                        assert!(
                            !matches!(out.evaluation, Some(Evaluation::Failed(_))),
                            "{where_} failed at run time: {:?}",
                            out.evaluation
                        );
                    }
                    Some(headline) => assert_eq!(errors, [headline], "{where_}"),
                }
            }
        }
    }

    /// `:tour grades` starts a section in whatever session you have, perhaps
    /// a fresh one, and the notebook's tour is a notebook a section, so a
    /// section may use only what it defines itself: what it runs works,
    /// and what it turns down is turned down, from a fresh session. (A
    /// `@linear` entry makes the session's later entries linear too, so a
    /// step may be turned down after one only by chance.)
    #[test]
    fn each_section_stands_alone() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        for section in Section::ALL {
            let mut session = Session::default();
            for step in STEPS.iter().filter(|s| s.section == section) {
                for ex in step.examples {
                    let out = session.enter(ex.source, &opts).output;
                    let errors: Vec<&str> =
                        out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.as_str()).collect();
                    match ex.rejected_with {
                        None => assert!(
                            errors.is_empty(),
                            "`:tour {}`, then `{}`: {errors:?} (does it use a name from another section?)",
                            section.title(),
                            ex.source
                        ),
                        Some(headline) => assert_eq!(errors, [headline], "`:tour {}`, then `{}`", section.title(), ex.source),
                    }
                }
            }
        }
    }

    /// A step ends on something to look at: a value, or the error it is
    /// there to show.  (An entry of declarations only reports their types.)
    #[test]
    fn every_step_ends_on_something_to_run() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        let mut session = Session::default();
        for (i, step) in STEPS.iter().enumerate() {
            assert!(!step.text.is_empty(), "step {} says nothing", i + 1);
            assert!(!step.examples.is_empty(), "step {} has nothing to type", i + 1);
            let mut last = None;
            for ex in step.examples {
                last = Some((ex, session.enter(ex.source, &opts).output));
            }
            let (ex, out) = last.expect("checked above");
            assert!(
                ex.rejected_with.is_some() || out.body_type.is_some(),
                "step {} ({}) ends on a declaration: {}",
                i + 1,
                step.title,
                ex.source
            );
        }
    }

    /// A line that does not fit an eighty-column terminal (after the two
    /// columns of indent it is shown with) gets wrapped wherever that lands.
    #[test]
    fn nothing_is_too_wide_for_a_narrow_terminal() {
        for step in STEPS {
            for line in step.text {
                assert!(line.chars().count() <= 72, "too wide, and it will wrap: {line:?}");
            }
        }
    }

    /// Each section is one stretch of the tour, in the order of
    /// [`Section::ALL`], which is what makes `:tour grades` mean something.
    #[test]
    fn each_section_is_one_stretch_in_order() {
        let mut seen: Vec<Section> = Vec::new();
        for step in STEPS {
            if seen.last() != Some(&step.section) {
                assert!(!seen.contains(&step.section), "{} is in two places", step.section.title());
                seen.push(step.section);
            }
        }
        assert_eq!(seen, Section::ALL, "every section has steps, in order");
    }

    #[test]
    fn a_section_can_be_asked_for_by_name() {
        assert_eq!(Section::named("grades"), Some(Section::Grades));
        assert_eq!(Section::named("dependent"), Some(Section::Dependent));
        assert_eq!(Section::named("matching"), Some(Section::Matching));
        assert_eq!(Section::named("effects"), Some(Section::Effects));
        assert_eq!(Section::named("3"), None, "numbers are steps");
        assert_eq!(Section::Basics.first(), Some(0));
    }

    #[test]
    fn the_heading_says_where_you_are() {
        assert!(heading(0).starts_with("Step 1 of "));
        assert!(heading(STEPS.len() - 1).contains(&format!("of {}", STEPS.len())));
    }
}

//! Primitive constants that are in scope before any user code.
//!
//! Their uniques deliberately occupy the first name uniques, so the renamer
//! seeds its global scope with them and starts handing out fresh uniques at
//! [`FIRST_USER_UNIQUE`].  The type checker seeds its initial context with the
//! same uniques, which is what lets the two passes agree without threading a
//! table between them.

pub mod hash;
pub mod num;
pub mod strings;

pub use num::{NumOp, NumTy, Width};

/// The primitive constants: closed types of sort `Type`, and `Div`, the one
/// effect that is built in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Builtin {
    Unit,
    Int,
    Bool,
    Str,
    /// The type of grades.  Grades are ordinary (erased) terms, which is what
    /// lets a function be polymorphic in one: `{r : Grade} -> ..`.
    Grade,
    /// The type of effect rows, `{Log, Div | e}`, which are erased terms like
    /// grades: a function can be polymorphic in its effects, `{e : Effect}`.
    Effect,
    /// The effect of a computation that may not terminate.  Not an ordinary
    /// type: it has type `Effect`.
    Div,
    /// A character: a Unicode scalar value, `'a'`.
    Char,
    /// The sized integers, wrapping at their width (see [`num`]).
    Int8,
    Int16,
    Int32,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    /// An IEEE double, `1.5`.
    Float,
    /// An IEEE single.
    Float32,
}

impl Builtin {
    pub const ALL: [Builtin; 17] = [
        Builtin::Unit,
        Builtin::Int,
        Builtin::Bool,
        Builtin::Str,
        Builtin::Grade,
        Builtin::Effect,
        Builtin::Div,
        Builtin::Char,
        Builtin::Int8,
        Builtin::Int16,
        Builtin::Int32,
        Builtin::UInt8,
        Builtin::UInt16,
        Builtin::UInt32,
        Builtin::UInt64,
        Builtin::Float,
        Builtin::Float32,
    ];

    /// How many there are; primitives take the uniques after these.
    pub const COUNT: usize = Builtin::ALL.len();

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Unit => "Unit",
            Builtin::Int => "Int",
            Builtin::Bool => "Bool",
            Builtin::Str => "String",
            Builtin::Grade => "Grade",
            Builtin::Effect => "Effect",
            Builtin::Div => "Div",
            Builtin::Char => "Char",
            Builtin::Float => "Float",
            Builtin::Float32 => "Float32",
            b => b.width().expect("a sized integer").name(),
        }
    }

    /// The width of a sized integer type.
    pub fn width(self) -> Option<Width> {
        Some(match self {
            Builtin::Int8 => Width::I8,
            Builtin::Int16 => Width::I16,
            Builtin::Int32 => Width::I32,
            Builtin::UInt8 => Width::U8,
            Builtin::UInt16 => Width::U16,
            Builtin::UInt32 => Width::U32,
            Builtin::UInt64 => Width::U64,
            _ => return None,
        })
    }

    /// The number type it is, if it is one.
    pub fn number(self) -> Option<NumTy> {
        match self {
            Builtin::Int => Some(NumTy::Int),
            Builtin::Float => Some(NumTy::Float),
            Builtin::Float32 => Some(NumTy::Float32),
            b => b.width().map(NumTy::Word),
        }
    }

    /// The builtin type a number type is.
    pub fn of_number(n: NumTy) -> Builtin {
        Builtin::ALL.into_iter().find(|b| b.number() == Some(n)).expect("every number type is a builtin")
    }

    /// The name unique reserved for this builtin.
    pub fn unique(self) -> usize {
        self as usize
    }
}

/// Primitive operations.  Like [`Builtin`]s they are names in the global
/// scope with reserved uniques, but they are *values*: each has a function
/// type over the primitive types, and computes once every argument is a
/// literal (see `Checker::reduce_prim`).
///
/// Where a `Grade` is expected the same operators are grade arithmetic
/// instead (see `Checker::check`); they are not overloaded anywhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Prim {
    IntAdd,
    IntMul,
    IntSub,
    /// division, rounding toward zero
    IntDiv,
    /// the remainder of that, with the sign of the dividend
    IntMod,
    IntLt,
    IntEq,
    /// two strings, one after the other: `++`
    StrAppend,
}

impl Prim {
    pub const ALL: [Prim; 8] =
        [Prim::IntAdd, Prim::IntMul, Prim::IntSub, Prim::IntLt, Prim::IntEq, Prim::IntDiv, Prim::IntMod, Prim::StrAppend];

    pub fn name(self) -> &'static str {
        match self {
            Prim::IntAdd => "+",
            Prim::IntMul => "*",
            Prim::IntSub => "-",
            Prim::IntDiv => "/",
            Prim::IntMod => "%",
            Prim::IntLt => "<",
            Prim::IntEq => "==",
            Prim::StrAppend => "++",
        }
    }

    /// Its other name, a plain one: what an instance of a trait whose
    /// method an operator is gives (`instance Add Int where (+) = intAdd`),
    /// the operator itself being the method's.
    pub fn alias(self) -> &'static str {
        match self {
            Prim::IntAdd => "intAdd",
            Prim::IntMul => "intMul",
            Prim::IntSub => "intSub",
            Prim::IntDiv => "intDiv",
            Prim::IntMod => "intMod",
            Prim::IntLt => "intLt",
            Prim::IntEq => "intEq",
            Prim::StrAppend => "stringAppend",
        }
    }

    /// The name unique reserved for this primitive; they follow the builtins.
    pub fn unique(self) -> usize {
        Builtin::COUNT + self as usize
    }

    /// The primitive a resolved name refers to, if it is one.
    pub fn from_unique(unique: usize) -> Option<Prim> {
        Prim::ALL.into_iter().find(|p| p.unique() == unique)
    }

    /// Argument types and result type.
    pub fn signature(self) -> (&'static [Builtin], Builtin) {
        match self {
            Prim::IntAdd | Prim::IntMul | Prim::IntSub | Prim::IntDiv | Prim::IntMod => {
                (&[Builtin::Int, Builtin::Int], Builtin::Int)
            }
            Prim::IntLt | Prim::IntEq => (&[Builtin::Int, Builtin::Int], Builtin::Bool),
            Prim::StrAppend => (&[Builtin::Str, Builtin::Str], Builtin::Str),
        }
    }

    pub fn arity(self) -> usize {
        self.signature().0.len()
    }

    /// The primitive on two `Int`s.  An `Int` is 64 bits and wraps, the same
    /// in types, in the REPL and in native code, as it is the runtime's
    /// primitive integer.  `None` for a division by zero, which is an error
    /// at run time and stuck in a type.
    pub fn on_ints(self, a: i64, b: i64) -> Option<IntResult> {
        Some(match self {
            Prim::IntAdd => IntResult::Int(a.wrapping_add(b)),
            Prim::IntMul => IntResult::Int(a.wrapping_mul(b)),
            Prim::IntSub => IntResult::Int(a.wrapping_sub(b)),
            Prim::IntDiv | Prim::IntMod if b == 0 => return None,
            Prim::IntDiv => IntResult::Int(a.wrapping_div(b)),
            Prim::IntMod => IntResult::Int(a.wrapping_rem(b)),
            Prim::IntLt => IntResult::Bool(a < b),
            Prim::IntEq => IntResult::Bool(a == b),
            // (not on integers)
            Prim::StrAppend => return None,
        })
    }

    /// Binding strength when printed infix; all are left-associative.
    pub fn precedence(self) -> u8 {
        match self {
            Prim::IntAdd | Prim::IntSub => 6,
            Prim::IntMul | Prim::IntDiv | Prim::IntMod => 7,
            // as `::`, Haskell's `infixr 5`
            Prim::StrAppend => 5,
            // below `::`, which is 5
            Prim::IntLt | Prim::IntEq => 4,
        }
    }
}

/// What a primitive on `Int`s gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntResult {
    Int(i64),
    Bool(bool),
}

/// The first unique available for user-defined names.
pub const FIRST_USER_UNIQUE: usize = Builtin::COUNT + Prim::ALL.len();

/// What a `@native` declaration may stand for: a type or an operation that
/// every back end implements itself, declared in Idyll with its type
/// (`@native arrayLen : {a : Type} -> (xs : [0..1] Array a) -> Int`).  The
/// prelude declares `Array` and its operations, and `Std.Collections.Mut.Array`
/// the mutable arrays.  A native's name is what identifies it, so a
/// declaration whose name is not one of these is an error.
///
/// **Arrays** are contiguous and persistent: an operation that changes one
/// gives a new array, and the old one is still there for whoever holds it.
/// That costs a copy only when someone does: an array nobody else refers to
/// is changed in place, which a back end tells by its reference count.
///
/// **Mutable arrays** are the same arrays, used linearly: every operation
/// takes the array and gives it back, so there is never anyone else holding
/// it, and every change is in place.  An element goes in unrestricted
/// (`[]`), since reading one leaves it in the array too, and so comes out
/// in a box, `a []`, for the reader to use as often as it likes.
///
/// An index outside an array is an error at run time, as dividing by zero
/// is.  A pure function must not fail where its result could be of any
/// type, or a proof could be made of it (`arrayGet #[;] 0 : Void`), so the
/// native that reads an element, [`Native::ArrayAt`], takes a proof that
/// the index is in range, at grade `0`: the prelude's `So (inBounds i
/// (arrayLen xs))`.  The proof comes after what the native takes at run
/// time ([`Native::proofs`]) and is erased, so the runtime's primitive is
/// given the array and the index as before.  The prelude's `arrayGet`, an
/// index with no proof, is Idyll: it checks, and aborts.  A mutable
/// array's read, [`Native::MArrayGet`], has no length in its type to prove
/// an index against, so `Std.Collections.Mut.Array` keeps it to itself and
/// checks every index it is given.  Where a native gives back two things it
/// is as a pair: a data type whose first constructor has the two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Native {
    /// `Array : Type -> Type`
    Array,
    /// `{a : Type} -> (xs : [0..1] Array a) -> Int`
    ArrayLen,
    /// `{a : Type} -> (xs : [0..1] Array a) -> (i : Int) -> (ok : [0] So
    /// (inBounds i (arrayLen xs))) -> a`: the runtime's `arrayGet`, with a
    /// proof that there is an element to get
    ArrayAt,
    /// `{a : Type} -> (d : [0..1] a) -> (xs : [0..1] Array a) -> Int -> a`: `d` outside it
    ArrayGetOr,
    /// `{a : Type} -> (xs : [0..1] Array a) -> Int -> a -> Array a`
    ArraySet,
    /// `{a : Type} -> Array a -> a -> Array a`: one more, at the end
    ArrayPush,
    /// `{a : Type} -> (xs : [0..1] Array a) -> Array a`: all but the last,
    /// of an array that has one (popping an empty array is an error)
    ArrayPop,
    /// `{a : Type} -> (xs : [0..1] Array a) -> Int -> Int -> Array a`: `[from, to)`, clamped
    ArraySlice,
    /// `{a : Type} -> Array a -> Array a -> Array a`
    ArrayConcat,
    /// `{a : Type} -> List a -> Array a`
    ArrayFromList,
    /// `{a : Type} -> Array a -> List a`
    ArrayToList,
    /// `MArray : Type -> Type`
    MArray,
    /// `{a : Type} -> Int -> (x : [] a) -> MArray a`: `n` copies of `x`
    MArrayNew,
    /// `{a : Type} -> MArray a -> Pair (Int []) (MArray a)`
    MArrayLen,
    /// `{a : Type} -> MArray a -> Int -> Pair (a []) (MArray a)`: partial,
    /// and so private to `Std.Collections.Mut.Array`, whose reads check first
    MArrayGet,
    /// `{a : Type} -> (d : [] a) -> MArray a -> Int -> Pair (a []) (MArray
    /// a)`: the element at the index, or `d` if it is not one of the
    /// array's; a read that checks, made of one bounds test
    MArrayGetOr,
    /// `{a : Type} -> MArray a -> Int -> (x : [] a) -> MArray a`
    MArraySet,
    /// `{a : Type} -> MArray a -> Array a`
    MArrayFreeze,
    /// `{a : Type} -> (xs : [] Array a) -> MArray a`
    MArrayThaw,
    /// `Ref : Type -> Type`: a mutable cell, which may be shared
    Ref,
    /// `{a : Type} -> (x : [] a) -> Ref a ! Mut`: a new cell holding `x`
    NewRef,
    /// `{a : Type} -> Ref a -> a ! Mut`: what a cell holds
    GetRef,
    /// `{a : Type} -> Ref a -> (x : [] a) -> () ! Mut`: put `x` in a cell
    SetRef,
    /// `String -> Int`: how many bytes of UTF-8 it is
    StringByteLength,
    /// `String -> Int -> Int`: the byte at an index, `0` to `255` (outside
    /// the string is an error at run time)
    StringByteAt,
    /// `String -> Int -> Int -> String`: the bytes `[from, to)`, clamped; a
    /// character cut in two is the replacement character
    StringSlice,
    /// `String -> String -> Int`: `-1`, `0` or `1` as the first sorts before,
    /// with or after the second, byte by byte (which is by code point)
    StringCompare,
    /// `String -> String -> Int -> Int`: where the second is first found in
    /// the first, at or after a byte index; `-1` if nowhere
    StringIndexOf,
    /// `String -> Array Char`: its characters
    StringToChars,
    /// `Array Char -> String`: these characters
    CharsToString,
    /// `Char -> Int`: a character's code point
    CharCode,
    /// `Int -> Char`: the character of a code point (one that is no
    /// character, no Unicode scalar value, is an error at run time)
    CharFromCode,
    /// `String -> Int`, `Char -> Int`, `Bool -> Int`: the runtimes' `hash`
    /// primitive at each (see [`hash`])
    StringHash,
    CharHash,
    BoolHash,
    /// `String -> Array UInt8`: its bytes of UTF-8
    StringToBytes,
    /// `Array UInt8 -> String`: bytes read as UTF-8, a sequence that is
    /// none the replacement character
    BytesToString,
    /// `Array UInt8 -> String`: two lower-case hex digits a byte
    BytesToHex,
    /// `FfiArg : Type`: an argument of a call of C, as the runtime's
    /// `Process.ffiCall` takes one, `(kind, integer, float, text)` (see
    /// `Std.Ffi`)
    FfiArg,
    /// `Int -> Int -> Float -> String -> FfiArg`
    FfiArgOf,
    /// `FfiAnswer : Type`: what a call of C answered, `(integer, float,
    /// text)`, of which the one its kind of answer says is the answer
    FfiAnswer,
    /// `FfiAnswer -> Int`, `FfiAnswer -> Float`, `FfiAnswer -> String`
    FfiAnswerInt,
    FfiAnswerFloat,
    FfiAnswerText,
    /// `EnvVar : Type`: a variable set for a program run, as the runtime's
    /// `(name, value)` (`Process`'s `spawnCaptured`, `Std.Process`)
    EnvVar,
    /// `String -> String -> EnvVar`
    EnvVarOf,
    /// `ProcessOutput : Type`: what a program run with its output kept
    /// answered, `(status, stdout, stderr)`
    ProcessOutput,
    /// `ProcessOutput -> Int`, `ProcessOutput -> String` (twice)
    ProcessStatus,
    ProcessStdout,
    ProcessStderr,
    /// `Task : Type -> Type`: a green thread, which answers an `a` (see
    /// `Std.Thread`)
    Task,
    /// `Channel : Type -> Type`: a queue between threads
    Channel,
    /// `TVar : Type -> Type`: a variable every thread sees, changed by
    /// transactions (see `Std.Stm`)
    TVar,
    /// `{a : Type} -> (() -> a ! Runtime) -> Task a ! Thread`: the runtime's
    /// `threadSpawn`, told how what the thread answers is held
    ThreadSpawn,
    /// `{a : Type} -> Task a -> a ! Thread`
    ThreadAwait,
    /// `() -> () ! Thread`
    ThreadYield,
    /// `{a : Type} -> Task a -> () ! Thread`
    ThreadCancel,
    /// `() -> Bool ! Thread`
    ThreadCancelled,
    /// `((u : ()) -> () ! Runtime) -> Int ! Thread`: a release pushed on
    /// this thread's release stack, and its key (`Std.Thread`'s `bracket`)
    ThreadDefer,
    /// `Int -> Bool -> Maybe ((u : ()) -> () ! Runtime) ! Thread`: the
    /// newest release whose key is at least the one given, taken back to
    /// run in place; `True` says the one taken before has run
    ThreadTake,
    /// `{a : Type} -> String -> a ! Thread`: this thread failed, with the
    /// message, as a division by zero fails it: the runtime's `abort`,
    /// which is how an `Abort` in a thread ends it
    ThreadFail,
    /// `{a : Type} -> () -> Channel a ! Thread`
    ChannelNew,
    /// `{a : Type} -> Channel a -> a -> () ! Thread`
    ChannelSend,
    /// `{a : Type} -> Channel a -> a ! Thread`
    ChannelReceive,
    /// `{a : Type} -> a -> TVar a ! Stm`, inside a transaction, and
    /// `stmNewNow`, the same with `Thread`, outside one: both the runtime's
    /// `stmNew`
    StmNew,
    StmNewNow,
    /// `{a : Type} -> TVar a -> Maybe a ! Stm`: `Nothing` is a conflict
    StmRead,
    /// `{a : Type} -> TVar a -> a -> () ! Stm`
    StmWrite,
    /// `() -> () ! Thread`, `() -> Bool ! Thread`, `() -> () ! Thread`: a
    /// transaction's log begun, committed (or not, if it conflicted), and
    /// waited on
    StmBegin,
    StmCommit,
    StmWait,
    /// `() -> () ! Stm`: a nested log, for `orElse`, kept or dropped
    StmNest,
    StmMerge,
    StmRollback,
    /// `String -> Maybe (Array UInt8)`: hex digits, two a byte, either
    /// case; `Nothing` for an odd count or anything else
    BytesFromHex,
    /// `Compact : Type -> Type`: a value in a compact region, memory the
    /// collector treats as one object (see `Std.Compact`)
    Compact,
    /// `{a : Type} -> (x : [] a) -> Compact a`: `x` copied into a new region
    CompactMake,
    /// `{a : Type} -> Compact a -> a`: the value in a region, not copied
    CompactGet,
    /// `{a b : Type} -> Compact a -> (x : [] b) -> Compact b`: `x` copied
    /// into `a`'s region, sharing what of it is there already
    CompactAdd,
    /// `{a : Type} -> Compact a -> Int`: the bytes the region holds
    CompactSize,
    /// `Thunk : Type -> Type`: a value put off until it is first asked
    /// for, then kept (see `Std.Thunk`)
    Thunk,
    /// `{a : Type} -> (() -> a) -> Thunk a`: `f ()` put off
    ThunkDelay,
    /// `{a : Type} -> Thunk a -> a`: what the thunk gives, worked out the
    /// first time it is asked for and kept for every time after
    ThunkForce,
    /// `{a : Type} -> (Thunk a -> a) -> Thunk a ! Div`: a thunk of what `f`
    /// gives of the thunk itself, a knot tied through it
    ThunkFix,
    /// An operation on numbers of one type, `int8Add : Int8 -> Int8 ->
    /// Int8`: what the prelude's instances for the sized integers and
    /// the floats are made of (see [`num`]).
    Num(NumOp, NumTy),
}

impl Native {
    /// The natives with a name of their own, which are not [`Native::Num`].
    pub const NAMED: [Native; 84] = [
        Native::Array,
        Native::ArrayLen,
        Native::ArrayAt,
        Native::ArrayGetOr,
        Native::ArraySet,
        Native::ArrayPush,
        Native::ArrayPop,
        Native::ArraySlice,
        Native::ArrayConcat,
        Native::ArrayFromList,
        Native::ArrayToList,
        Native::MArray,
        Native::MArrayNew,
        Native::MArrayLen,
        Native::MArrayGet,
        Native::MArrayGetOr,
        Native::MArraySet,
        Native::MArrayFreeze,
        Native::MArrayThaw,
        Native::Ref,
        Native::NewRef,
        Native::GetRef,
        Native::SetRef,
        Native::StringByteLength,
        Native::StringByteAt,
        Native::StringSlice,
        Native::StringCompare,
        Native::StringIndexOf,
        Native::StringToChars,
        Native::CharsToString,
        Native::CharCode,
        Native::CharFromCode,
        Native::StringHash,
        Native::CharHash,
        Native::BoolHash,
        Native::StringToBytes,
        Native::BytesToString,
        Native::BytesToHex,
        Native::BytesFromHex,
        Native::FfiArg,
        Native::FfiArgOf,
        Native::FfiAnswer,
        Native::FfiAnswerInt,
        Native::FfiAnswerFloat,
        Native::FfiAnswerText,
        Native::EnvVar,
        Native::EnvVarOf,
        Native::ProcessOutput,
        Native::ProcessStatus,
        Native::ProcessStdout,
        Native::ProcessStderr,
        Native::Task,
        Native::Channel,
        Native::TVar,
        Native::ThreadSpawn,
        Native::ThreadAwait,
        Native::ThreadYield,
        Native::ThreadCancel,
        Native::ThreadCancelled,
        Native::ThreadDefer,
        Native::ThreadTake,
        Native::ThreadFail,
        Native::ChannelNew,
        Native::ChannelSend,
        Native::ChannelReceive,
        Native::StmNew,
        Native::StmNewNow,
        Native::StmRead,
        Native::StmWrite,
        Native::StmBegin,
        Native::StmCommit,
        Native::StmWait,
        Native::StmNest,
        Native::StmMerge,
        Native::StmRollback,
        Native::Compact,
        Native::CompactMake,
        Native::CompactGet,
        Native::CompactAdd,
        Native::CompactSize,
        Native::Thunk,
        Native::ThunkDelay,
        Native::ThunkForce,
        Native::ThunkFix,
    ];

    /// Every native there is.
    pub fn all() -> impl Iterator<Item = Native> {
        let nums = NumTy::all().flat_map(|t| NumOp::ALL.into_iter().filter(move |o| o.at(t)).map(move |o| Native::Num(o, t)));
        Native::NAMED.into_iter().chain(nums)
    }

    /// The name it is declared by.
    pub fn name(self) -> &'static str {
        match self {
            Native::Num(op, ty) => num_name(op, ty),
            Native::Array => "Array",
            Native::ArrayLen => "arrayLen",
            Native::ArrayAt => "arrayAt",
            Native::ArrayGetOr => "arrayGetOr",
            Native::ArraySet => "arraySet",
            Native::ArrayPush => "arrayPush",
            Native::ArrayPop => "arrayPop",
            Native::ArraySlice => "arraySlice",
            Native::ArrayConcat => "arrayConcat",
            Native::ArrayFromList => "arrayFromList",
            Native::ArrayToList => "arrayToList",
            Native::MArray => "MArray",
            Native::MArrayNew => "marrayNew",
            Native::MArrayLen => "marrayLen",
            Native::MArrayGet => "marrayGet",
            Native::MArrayGetOr => "marrayGetOr",
            Native::MArraySet => "marraySet",
            Native::MArrayFreeze => "marrayFreeze",
            Native::MArrayThaw => "marrayThaw",
            Native::Ref => "Ref",
            Native::NewRef => "new",
            Native::GetRef => "get",
            Native::SetRef => "set",
            Native::StringByteLength => "stringByteLength",
            Native::StringByteAt => "stringByteAt",
            Native::StringSlice => "stringSlice",
            Native::StringCompare => "stringCompare",
            Native::StringIndexOf => "stringIndexOf",
            Native::StringToChars => "stringToChars",
            Native::CharsToString => "charsToString",
            Native::CharCode => "charCode",
            Native::CharFromCode => "charFromCode",
            Native::StringHash => "stringHash",
            Native::CharHash => "charHash",
            Native::BoolHash => "boolHash",
            Native::StringToBytes => "stringToBytes",
            Native::BytesToString => "bytesToString",
            Native::BytesToHex => "bytesToHex",
            Native::BytesFromHex => "bytesFromHex",
            Native::FfiArg => "FfiArg",
            Native::FfiArgOf => "ffiArg",
            Native::FfiAnswer => "FfiAnswer",
            Native::FfiAnswerInt => "ffiAnswerInt",
            Native::FfiAnswerFloat => "ffiAnswerFloat",
            Native::FfiAnswerText => "ffiAnswerText",
            Native::EnvVar => "EnvVar",
            Native::EnvVarOf => "envVar",
            Native::ProcessOutput => "ProcessOutput",
            Native::ProcessStatus => "processStatus",
            Native::ProcessStdout => "processStdout",
            Native::ProcessStderr => "processStderr",
            Native::Task => "Task",
            Native::Channel => "Channel",
            Native::TVar => "TVar",
            Native::ThreadSpawn => "threadSpawn",
            Native::ThreadAwait => "threadAwait",
            Native::ThreadYield => "threadYield",
            Native::ThreadCancel => "threadCancel",
            Native::ThreadCancelled => "threadCancelled",
            Native::ThreadDefer => "threadDefer",
            Native::ThreadTake => "threadTake",
            Native::ThreadFail => "threadFail",
            Native::ChannelNew => "channelNew",
            Native::ChannelSend => "channelSend",
            Native::ChannelReceive => "channelReceive",
            Native::StmNew => "stmNew",
            Native::StmNewNow => "stmNewNow",
            Native::StmRead => "stmRead",
            Native::StmWrite => "stmWrite",
            Native::StmBegin => "stmBegin",
            Native::StmCommit => "stmCommit",
            Native::StmWait => "stmWait",
            Native::StmNest => "stmNest",
            Native::StmMerge => "stmMerge",
            Native::StmRollback => "stmRollback",
            Native::Compact => "Compact",
            Native::CompactMake => "compact",
            Native::CompactGet => "getCompact",
            Native::CompactAdd => "compactAdd",
            Native::CompactSize => "compactSize",
            Native::Thunk => "Thunk",
            Native::ThunkDelay => "delay",
            Native::ThunkForce => "force",
            Native::ThunkFix => "fix",
        }
    }

    pub fn from_name(name: &str) -> Option<Native> {
        Native::all().find(|n| n.name() == name)
    }

    /// A type constructor, rather than an operation: erased at run time.
    pub fn is_type(self) -> bool {
        matches!(self, Native::Array | Native::MArray | Native::Ref | Native::FfiArg | Native::FfiAnswer | Native::EnvVar | Native::ProcessOutput | Native::Task | Native::Channel | Native::TVar | Native::Compact | Native::Thunk)
    }

    /// A type whose values are linear: never shared, so changed in place
    /// unseen (see `Checker::is_linear`).
    pub fn is_linear_type(self) -> bool {
        matches!(self, Native::MArray)
    }

    /// An operation whose type ends in an effect the runtime does itself:
    /// a cell's, `Mut`; a knot's, `Div`; a thread's or a channel's, `Thread`; and a
    /// transaction's, `Stm`. What it does is seen, so it is no function of
    /// its arguments.
    pub fn effect(self) -> Option<&'static str> {
        Some(match self {
            Native::NewRef | Native::GetRef | Native::SetRef => "Mut",
            // (a knot may be tied so that forcing it goes round for ever)
            Native::ThunkFix => "Div",
            Native::ThreadSpawn
            | Native::ThreadAwait
            | Native::ThreadYield
            | Native::ThreadCancel
            | Native::ThreadCancelled
            | Native::ThreadDefer
            | Native::ThreadTake
            | Native::ThreadFail
            | Native::ChannelNew
            | Native::ChannelSend
            | Native::ChannelReceive
            | Native::StmNewNow
            | Native::StmBegin
            | Native::StmCommit
            | Native::StmWait => "Thread",
            Native::StmNew | Native::StmRead | Native::StmWrite | Native::StmNest | Native::StmMerge | Native::StmRollback => "Stm",
            _ => return None,
        })
    }

    /// Whether it is an operation of a thread, a channel or a transaction,
    /// which only the runtimes, Glade and Silo, do.
    pub fn is_thread_op(self) -> bool {
        matches!(self.effect(), Some("Thread" | "Stm"))
    }

    /// How many proofs it takes after its arguments: explicit, at grade
    /// `0`, and so erased, as its implicit arguments are. `arrayAt`'s, that
    /// its index is in range.
    pub fn proofs(self) -> usize {
        match self {
            Native::ArrayAt => 1,
            _ => 0,
        }
    }

    /// The runtime's primitive it is, where that has another name than its
    /// own: `arrayAt` is the runtime's `arrayGet`, which takes no proof.
    pub fn prim_name(self) -> &'static str {
        match self {
            Native::ArrayAt => "arrayGet",
            Native::StmNewNow => "stmNew",
            // a cell's, `Std.Ref`'s `new`, `get` and `set`
            Native::NewRef => "newRef",
            Native::GetRef => "getRef",
            Native::SetRef => "setRef",
            Native::ThreadFail => "abort",
            n => n.name(),
        }
    }

    /// How many arguments it takes at run time (after its erased ones, and
    /// before its proofs).
    pub fn arity(self) -> usize {
        match self {
            Native::Num(op, _) => op.arity(),
            Native::Array | Native::MArray | Native::Ref | Native::FfiArg | Native::FfiAnswer | Native::EnvVar | Native::ProcessOutput | Native::Task | Native::Channel | Native::TVar | Native::Compact | Native::Thunk => 0,
            Native::ThreadSpawn
            | Native::ThreadAwait
            | Native::ThreadYield
            | Native::ThreadCancel
            | Native::ThreadCancelled
            | Native::ThreadDefer
            | Native::ThreadFail
            | Native::ChannelNew
            | Native::ChannelReceive
            | Native::StmNew
            | Native::StmNewNow
            | Native::StmRead
            | Native::StmBegin
            | Native::StmCommit
            | Native::StmWait
            | Native::StmNest
            | Native::StmMerge
            | Native::StmRollback => 1,
            Native::ChannelSend | Native::StmWrite | Native::ThreadTake => 2,
            Native::ArrayLen
            | Native::ArrayPop
            | Native::ArrayFromList
            | Native::ArrayToList
            | Native::MArrayLen
            | Native::MArrayFreeze
            | Native::MArrayThaw
            | Native::NewRef
            | Native::GetRef
            | Native::StringByteLength
            | Native::StringToChars
            | Native::CharsToString
            | Native::CharCode
            | Native::CharFromCode
            | Native::StringHash
            | Native::CharHash
            | Native::BoolHash
            | Native::StringToBytes
            | Native::BytesToString
            | Native::BytesToHex
            | Native::BytesFromHex
            | Native::FfiAnswerInt
            | Native::FfiAnswerFloat
            | Native::FfiAnswerText
            | Native::ProcessStatus
            | Native::ProcessStdout
            | Native::ProcessStderr
            | Native::CompactMake
            | Native::CompactGet
            | Native::CompactSize
            | Native::ThunkDelay
            | Native::ThunkForce
            | Native::ThunkFix => 1,
            Native::ArrayAt
            | Native::ArrayPush
            | Native::ArrayConcat
            | Native::MArrayNew
            | Native::MArrayGet
            | Native::SetRef
            | Native::StringByteAt
            | Native::StringCompare
            | Native::EnvVarOf
            | Native::CompactAdd => 2,
            Native::ArrayGetOr
            | Native::ArraySet
            | Native::ArraySlice
            | Native::MArrayGetOr
            | Native::MArraySet
            | Native::StringSlice
            | Native::StringIndexOf => 3,
            Native::FfiArgOf => 4,
        }
    }
}

/// A numeric native's name, made once.
fn num_name(op: NumOp, ty: NumTy) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static NAMES: LazyLock<Mutex<HashMap<(NumOp, NumTy), &'static str>>> = LazyLock::new(Default::default);
    let mut names = NAMES.lock().expect("never poisoned");
    names.entry((op, ty)).or_insert_with(|| Box::leak(op.name(ty).into_boxed_str()))
}

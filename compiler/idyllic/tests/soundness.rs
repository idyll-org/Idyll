//! What could prove `Void`: programs that were accepted once and must not
//! be, and the ordinary ones beside them that must stay so.
//!
//! They are here, and not in the corpora, as boot/ (which the corpora are
//! compared on) does not refuse them yet.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{OutputStyle, Severity};

/// The headlines of what is wrong with a program.
fn errors(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    out.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| d.message.clone()).collect()
}

#[track_caller]
fn accepted(src: &str) {
    assert_eq!(errors(src), Vec::<String>::new(), "{src}");
}

#[track_caller]
fn refused(src: &str, unending: &[&str]) {
    let expected: Vec<String> = unending.iter().map(|n| format!("{n} may not terminate")).collect();
    assert_eq!(errors(src), expected, "{src}");
}

const MAGIC: &str = "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\n";

/// `call` and `each` are recursive, so what they do with what they are given
/// is not looked into.
const VIA: &str = "call : {a b : Type} -> N -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\n\
                   each : {a b : Type} -> (a -> b) -> List a -> List b\neach f Nil = Nil\neach f (x :: xs) = f x :: each f xs\n\n\
                   join : List String -> String\njoin Nil = \"\"\njoin (x :: xs) = x ++ join xs\n\n";

const SHOW: &str = "trait Show (a : Type) where\n  show : a -> String\n\ninstance Show Int where\n  show n = showInt n\n\n\
                    instance Show a => Show (List a) where\n  show Nil = \"\"\n  show (x :: xs) = show x ++ show xs\n\n";

#[test]
fn an_instance_that_calls_itself_on_what_it_was_given_is_refused() {
    refused(&format!("{MAGIC}instance Magic Void where\n  magic n = magic n\n\nbad : Void\nbad = magic 0\n"), &["instance Magic Void"]);
    refused(&format!("{MAGIC}instance mv : Magic Void where\n  magic n = magic @{{mv}} (n + 1)\n"), &["instance Magic Void"]);
    // the method itself, and not a call of it
    refused(&format!("{MAGIC}instance Magic Void where\n  magic = magic\n"), &["instance Magic Void"]);
    // data that is built up again
    refused(&format!("{MAGIC}instance Down N where\n  down Z = down Z\n  down (S n) = down (S (S n))\n"), &["instance Down N"]);
}

#[test]
fn an_instance_is_judged_through_what_is_defined_with_it() {
    // another definition
    let through = "f : Int -> Void\nf n = magic n\n\ninstance Magic Void where\n  magic n = f n\n";
    refused(&format!("{MAGIC}{through}"), &["f", "instance Magic Void"]);
    // another instance
    let two = "data A = A B\n\ndata B = B A\n\ninstance Down A where\n  down a = down (B.B a)\n\ninstance Down B where\n  down b = down (A.A b)\n";
    refused(&format!("{MAGIC}{two}"), &["instance Down A", "instance Down B"]);
    // one that is not wrong, but for the other
    let one = "data A = A B\n\ndata B = B A\n\ninstance Down A where\n  down (A.A b) = down b\n\ninstance Down B where\n  down b = down (A.A b)\n";
    refused(&format!("{MAGIC}{one}"), &["instance Down A", "instance Down B"]);
    // a definition of its own
    let own = |call: &str| format!("{MAGIC}trait M (a : Type) where\n  m : a -> N -> Int\n\ninstance M Int where\n  m x n = go n\n    where\n      go : N -> Int\n      go Z = x\n      go (S k) = 1 + m x {call}\n");
    accepted(&own("k"));
    refused(&own("n"), &["go", "instance M Int"]);
}

#[test]
fn an_instance_is_judged_through_its_traits_defaults() {
    let two = "trait Two (a : Type) where\n  one : a -> Int\n  two : a -> Int\n  one x = two x\n  two x = one x\n\n";
    accepted(&format!("{two}instance Two Int where\n  one x = 1\n\ninstance Two Bool where\n  two x = 2\n"));
    refused(&format!("{two}instance Two Int where\n"), &["instance Two Int"]);
    // a superclass's method, through a default that is made of it
    let sub = "trait Eq a => Cmp (a : Type) where\n  cmp : a -> a -> Int\n  same : a -> a -> Bool\n  same x y = eq x y\n\n";
    let eq = "trait Eq (a : Type) where\n  eq : a -> a -> Bool\n\n";
    accepted(&format!("{MAGIC}{eq}{sub}instance Eq N where\n  eq x y = cmp x y == 0\n\ninstance Cmp N where\n  cmp Z Z = 0\n  cmp (S a) (S b) = cmp a b\n  cmp a b = 1\n"));
    refused(
        &format!("{MAGIC}{eq}{sub}instance Eq N where\n  eq x y = same x y\n\ninstance Cmp N where\n  cmp a b = 1\n"),
        &["instance Eq N", "instance Cmp N"],
    );
}

#[test]
fn an_instance_given_to_what_is_not_looked_into_is_given_pieces_of_what_it_was() {
    let down = |rhs: &str| format!("{MAGIC}{VIA}instance Down N where\n  down Z = down Z\n  down (S n) = {rhs}\n");
    let ending = |rhs: &str| format!("{MAGIC}{VIA}trait Size (a : Type) where\n  size : a -> Int\n\ninstance Size N where\n  size Z = 0\n  size (S n) = {rhs}\n");
    accepted(&ending("size n"));
    accepted(&ending("call Z size n"));
    accepted(&ending("call Z (\\k -> size k) n"));
    for bad in ["call Z down (S n)", "call Z down (S (S n))", "call Z (\\k -> down (S k)) n", "call n down Z", "call Z down (S (S Z))"] {
        refused(&down(bad), &["instance Down N"]);
        refused(&ending(&bad.replace("down", "size")), &["instance Size N"]);
    }
    // the whole of it
    let whole = |rhs: &str| format!("{MAGIC}{VIA}instance Down N where\n  down x = {rhs}\n");
    refused(&whole("call Z down x"), &["instance Down N"]);
    refused(&whole("call Z down (case x of { Z -> Z; S n -> n })"), &["instance Down N"]);
    refused(&whole("down (case x of { Z -> Z; S n -> n })"), &["instance Down N"]);
    // a constant has no pieces
    refused(&format!("{MAGIC}{VIA}instance Magic Void where\n  magic n = call Z magic n\n"), &["instance Magic Void"]);
    refused(&format!("{MAGIC}{VIA}instance Magic Void where\n  magic n = call Z magic 0\n"), &["instance Magic Void"]);
    // of two, one that stays as it was
    let pair = |rhs: &str| format!("{MAGIC}{VIA}call2 : {{a b : Type}} -> N -> (a -> a -> b) -> a -> a -> b\ncall2 Z f x y = f y y\ncall2 (S n) f x y = call2 n f y x\n\ntrait P (a : Type) where\n  p : a -> a -> Int\n\ninstance P N where\n  p (S a) (S b) = {rhs}\n  p a b = 0\n");
    accepted(&pair("call2 Z p a b"));
    refused(&pair("call2 Z p a (S b)"), &["instance P N"]);
}

#[test]
fn an_instance_made_of_itself_is_refused() {
    let c = "data Void\n\ndata C (a : Type) = C (List (C a))\n\ntrait Subs (a : Type) where\n  subs : List (Subs a)\n\ninstance si : Subs Int where\n";
    refused(&format!("{c}  subs = si :: Nil\n"), &["instance Subs Int"]);
    accepted(&format!("{c}  subs = Nil\n"));
}

#[test]
fn an_instance_over_nested_data_is_accepted() {
    accepted(&format!("{SHOW}data Tree a = Leaf | Node (Tree a) a (Tree a)\n\ninstance Show a => Show (Tree a) where\n  show Tree.Leaf = \"\"\n  show (Tree.Node l x r) = show l ++ show x ++ show r\n"));
    let rose = |kids: &str| format!("{VIA}{SHOW}data Rose a = Rose a (List (Rose a))\n\ninstance Show a => Show (Rose a) where\n  show (Rose.Rose x kids) = show x ++ {kids}\n");
    for kids in [
        "show kids",
        "join (each show kids)",
        "join (each (\\k -> show k) kids)",
        "show (each (\\k -> k) kids)",
        "(case kids of { Nil -> \"\"; k :: ks -> show (k :: ks) })",
        "(case kids of { k :: j :: ks -> show [j, k]; _ -> \"\" })",
        "go kids\n    where\n      go : List (Rose a) -> String\n      go Nil = \"\"\n      go (k :: ks) = show k ++ go ks",
        "go kids\n    where\n      go : List (Rose a) -> String\n      go ks = join (each show ks)",
    ] {
        accepted(&rose(kids));
    }
    for kids in ["show (Rose.Rose x kids :: Nil)", "show (Rose.Rose x kids :: kids)", "join (each show (Rose.Rose x kids :: Nil))"] {
        refused(&rose(kids), &["instance Show (Rose a)"]);
    }
    // two of them, each made of lists of the other
    accepted(&format!("{SHOW}data A = A (List B)\n\ndata B = B (List A)\n\ninstance Show A where\n  show (A.A bs) = show bs\n\ninstance Show B where\n  show (B.B xs) = show xs\n"));
    refused(
        &format!("{SHOW}data A = A (List B)\n\ndata B = B (List A)\n\ninstance Show A where\n  show (A.A bs) = show bs\n\ninstance Show B where\n  show b = show (A.A (b :: Nil) :: Nil)\n"),
        &["instance Show A", "instance Show B"],
    );
}

/// What another check of instances refused, and was wrong to.
#[test]
fn ordinary_instances_are_accepted() {
    accepted("use Std.Collections.Map (Map)\nuse Std.Collections.Map as M\n\ndata J = N Int | O (Map String J)\n\ninstance Debug J where\n  debug (J.N n) = debug n\n  debug (J.O m) = debug (M.toList m)\n");
    accepted("use Std.Collections.List as L\nuse Std.String as Str\n\ndata X = Leaf String | Node String (List X)\n\ninstance Debug X where\n  debug (X.Leaf s) = s\n  debug (X.Node s ks) = s ++ Str.join \",\" (L.map debug (L.reverse ks))\n");
    accepted("data X = At Int | Pa X X\n\ninstance PartialEq X where\n  (X.At a) == (X.At b) = a == b\n  (X.Pa a b) == (X.Pa c d) = (a, b) == (c, d)\n  a == b = False\n");
    accepted(&format!(
        "{VIA}{SHOW}data Tree a = Leaf a | Node (Tree a) (Tree a)\n\ndata J = N Int | T (Tree J) | L (List J)\n\n\
         instance Show a => Show (Tree a) where\n  show t = \"(\" ++ (case t of {{ Tree.Leaf x -> show x; Tree.Node l r -> show l ++ \" \" ++ show r }}) ++ \")\"\n\n\
         instance Show J where\n  show (J.N n) = show n\n  show (J.T t) = show t\n  show (J.L xs) = join (each show xs)\n"
    ));
    let style = "data Style = Style String String\n\njoinS : {a : Type} -> Style -> (a -> String) -> List a -> String\n\
                 joinS st f xs = case st of { Style.Style open close -> case xs of { Nil -> close; x :: r -> open ++ f x ++ joinS st f r } }\n\n";
    accepted(&format!("{SHOW}{style}data J = N Int | L (List J)\n\ninstance Show J where\n  show (J.N n) = show n\n  show (J.L xs) = joinS (Style.Style \"[\" \"]\") show xs\n"));
    // what says how, beside what is shown
    let render = "data Opts = Opts Int\n\ntrait Render (a : Type) where\n  render : Opts -> a -> String\n\ndata T = T (List T)\n\n";
    accepted(&format!("{VIA}{render}instance Render T where\n  render o (T.T ks) = join (each (render o) ks)\n"));
}

#[test]
fn an_instance_may_be_vouched_for_or_say_it_may_not_end() {
    accepted(&format!("{MAGIC}@terminating\ninstance Magic Void where\n  magic n = magic n\n"));
    accepted(&format!("{MAGIC}@terminating\ninstance mv : Magic Void where\n  magic n = magic @{{mv}} n\n"));
    // a definition that is vouched for ends, whatever it calls
    accepted(&format!("{MAGIC}@terminating\nf : Int -> Void\nf n = magic n\n\ninstance Magic Void where\n  magic n = f n\n"));
    // its method's type
    let run = "trait Run (a : Type) where\n  run : a -> Int ! Div\n\n";
    accepted(&format!("{run}instance Run Int where\n  run n = run n\n"));
    accepted(&format!("{MAGIC}{run}loop : N -> Int ! Div\nloop n = run n\n\ninstance Run N where\n  run n = loop n\n"));
    accepted(&format!("{run}instance Run Int where\n  run n = go n\n    where\n      go : Int -> Int ! Div\n      go k = run k\n"));
    // what `@derive` writes is taken at its word
    accepted("data Nest a = End | More a (Nest (a, a))\n\n@derive(Debug, PartialEq)\ndata Rose a = Rose a (List (Rose a))\n");
}

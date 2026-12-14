Audit of #66 at 653084ce (against c0bd44e0). Each .idl is a whole program: idyllic FILE, idyllic --release FILE,
or as a package with front/'s idyll.

F1, F1b-F1g, F1i, F1j   BLOCKING. A value whose type is a variable, known to be a String (or a list, a function ..) by a
   match on a Rep/Eq beside it, given to an operation that holds it as `any` (one of an effect with a parameter: Exn,
   State, Yield, one's own; or of a type of its own), in a function that is also used at a word (Int, Float, Bool).
   Meadow refuses the Cut: "the first argument of idyll:Std/Exn.Exn.throw is `any`, and is given `4`, which is `i64`".
   Both compilers, Glade and Silo, file and package. Both of master's runtimes run all nine, and so does the interpreter.
   It is the bound-again-ness: `<x: 'a | v: str. perform throw(v)>`; Meadow's specialised copy of f at i64 puts x
   for v in the alternative for a string (which is never reached there), and its check finds a word in `any`.
   Master gave `"#Box".Box(x)`. lower.rs known_as/rebound + given_any/perform (same_as_any); Lower.mw knownAs/rebound.
   F1h (a dependent pair's field in place of an operation) is wrong in the same way on the branch and on master.
pkg-own-name-in-use     could follow, also on master: front/ has no path that starts with the package's own name
   (`use App.Syntax (..)` in App: "no module or type App"), which TUTORIAL.md "Modules are namespaces" shows and the
   Rust compiler takes.
One folder up: a*.txt b*.txt l1 m*.txt r1.txt big1.idl (programs), gen7.py (random programs: matches on Rep and Eq in
   every place; CE=1 with an effect with a parameter), h.py, cls.py, cek.py (front/'s CEK machine), scr.py (compile times).
C1   could follow: where an equality is matched that is erased (`(p : [0] Eq a b)`), a `y : b` is not bound again as
   what `a` is: the tests' full check says "the argument 1 of `add` is `i64`, and is given `'b`". A build takes it
   (certain), and both runtimes answer rightly, where master's crash. Both compilers.

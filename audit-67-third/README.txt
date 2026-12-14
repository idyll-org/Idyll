Audit of PR #67 at 3af123e1 against master c0bd44e0, 2026-12-13. n = the PR, m = master; both compilers of the PR behave alike on all.
B1  an instance of a type with 51 constructors of two fields, each method equation plain structural recursion: refused
    (n), accepted (m). Any instance with > 100 uses of its trait's methods at itself (34 ternary constructors).
    trace.rs give(): a method's wrapper is 4 lambdas, MOST_STEPS 400; after that a What::Function node takes only
    the lambdas written (takes = 2 + arity(body)), so the last argument goes to what the wrapper gives, unknown.
B2  the checker overflows its stack or never ends: a function that is no `case` at its head but has one inside,
    f n = 1 + (case n of ..), taken for one that may unfold; then used in a later recursive definition on a variable.
    a, b: refused by m, crash in n (both compilers); c, d: crash / hang in m too.
    `normalises` (calls.rs, Calls.mw): a call in an alternative of a case that is not at the head is taken to be
    stopped by what it is smaller in; nothing stops it when the case waits.
B3  PROOF OF VOID, both compilers (found by gz1.py): a value made in an alternative of a case that waits, by a definition
    that is a recursion given a function of the group. trace.rs escape_each_way (and each_way) `chk.eval` the alternative:
    that leaves `mk Z (\q -> ..)` as it is, applied to all it takes, of which `concerned` says it is no function: the
    function inside what it comes to is never gone through. `term` has to be used there, as where it was first seen.
B4  refused (n), accepted (m): an instance that compares tuples or lists it makes, (a, b) == (c, d). `decides` wants every
    case at a method's head chosen, `if a == c ..` is not, so the method is a node that knows nothing of the pair. Walk into
    it where the first case is chosen (`begins` in patch3.py).
D*  instances refused that m takes and that do end, but are not seen to by any size: rebuilt by another constructor, over
    `reverse`d / `filter`ed / Map.toList'ed children. By design; wider than item 2 of the PR's "What is refused now".
patch.py, patch2.py, patch3.py (applied in turn to compiler/idyllic-typecheck/src): B1 + B2, B3, B4 put right in the Rust
    checker; the 686 programs of the corpora are judged as before; not run against the repo's other tests; front/ not done.
gz1, gz2, gz4: generators (trees with function branches, effects and handlers, states, free monads, records, instances,
    recursions that make functions; loops on Int judged exactly in a 6-bit word). PR=p adds proofs about each function.
The fix of B2 in patch.py leaves such a function opaque, so `Eq (count (S (S Z))) (S (S (S Z)))` is refused that master and
    the PR take (g5.txt, q3 and q4): better to unfold it still where what it is given has no variable in it.
*.txt: the hand-written programs, in blocks, `bad` ones to be refused and `good` ones taken (python3 h.py FILE.txt).
../results.tgz: the generators' output. gz5.py is gz4 with local recursions.

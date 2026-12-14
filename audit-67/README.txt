Audit of PR #67 at 71b9bd97 against master 39d7f437, 2026-12-13/14. (interim, written as it goes)
B1 (blocker, new since 3af123e1, both compilers): heads.rs / Heads.mw take exponential time and memory. mkE2.py N / E1.idl / mkE3.py:
   a function that starts with lets, each a `case` with the recursion in it: 8 constructors and 6 lets: 0.2 s -> 6.8 s (Rust),
   0.6 -> 21 s (front); 7 lets: 59 s and 11 GB / over 100 s; 100 constructors and 3 lets: 0.6 -> over 25 s. Cause: MOST_PUT counts the
   alternatives something is put into and not the alternatives in what is copied (the rest of the lets). patchB1.py: a fix that works.
B2 (blocker, both compilers, here since 3af123e1 at least; master takes it): an ordinary instance refused. b2min.idl: a printer for a
   tree type written "(" ++ (case t of ..) ++ ")", used by the instance of a type with trees in it, which also does `map show xs`.
   trace.rs method(): `begins` (and `decides`) say yes of a body that does not start with a `case`, so an outside instance's method whose
   case is inside something is gone into from inside itself until all the node's steps are spent; after that nothing is known of what
   anything comes to, `show` given by name included. patchB2.py: not again from inside itself; b1..b7 of x12.txt and y5 of x10.txt then pass.
   (smallest natural one: B2_size.idl, `size s = 1 + (case s of ..)` for a user's sequence, then `sumBy size xs`.)
B3 (blocker, both compilers, NEW since 3af123e1, which takes them, as master does): x15.txt t1, t2; B3_style.idl; o3.txt a6. An instance for
   lists that compares by `case (xs, ys) of { .. (a :: as, b :: bs) -> thn (cmp a b) (cmp as bs) }`, used by the instance of a type that then
   compares (a, b) with (c, d), or does `zipW cmp xs ys`: refused. The first `case`, on the pair, chooses whatever the lists are, so `begins`
   goes into it again and again, until the steps are spent, as in B2. t5 is the same for plain functions (master refuses t5, 3af123e1 not).
   patchB2.py (go into a thing again from inside itself only if all its case tree chooses) puts B2 and B3 right, and changes one of the
   corpora's 1,927 programs: recursions 353, `#[a, b, c] == #[d, e, f]`, is refused with it. So it wants something finer: steps for each
   thing gone into, say, and not for the node.

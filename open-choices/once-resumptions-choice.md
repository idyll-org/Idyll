# A once-resumption that gets out in the handler's answer: a choice to make

An operation's `k` may be resumed once at most, unless the operation says `@many`. That is a grade on
the variable `k`, `0..1`, and nothing more: what `k` is put in does not have it. So a clause may give
`k` away in what the handler comes to, and whoever has that may use it as often as they like:

    data Co = E (List Int) | W (Int -> Co)
    co : Co
    co = handle q () with { return r -> Co.E r; ni x k -> Co.W k }   -- `k` used once: put in `W`
    ... case co of { Co.W j -> (j 5, j 6); .. }                      -- and called twice

This type-checks, on master and on `soundness`, and both runtimes stop: "continuation resumed more than
once". Nothing is proved by it (a `handle` never computes in a type), and no answer is wrong: the
program stops, though no type says it may.

The rule that would have to refuse it: a clause that lets `k` out, in a closure or a constructor, gives
an answer that holds something usable once, so the answer itself may be used once at most. Nothing in
`Co`, or in `Int -> Int`, can say so.

What lets `k` out today, of the programs of the corpora, Std, the examples and the benchmarks that
handle a once operation (34 accepted): 12 only call `k` where they are; 22 let it out. Among these are
ordinary ones:

    -- state passing: Std.State, Std.Random, bench/state
    runState t s = (handle t () with { return x -> \s -> (x, s); get u k -> \s -> k s s; put s2 k -> \s -> k () s2 }) s
    -- coroutines and streams: Std.Stream, Std.Yield, examples/effects
    data Step a = Done | More a (() -> Step a)
    steps t = handle t () with { return u -> Step.Done; yield x k -> Step.More x k }

The choices:

A. Leave it. A second use stops the program with that message. The tutorial says so where it says what
   `@many` is for. Costs nothing; a program with no effects in its type may stop.

B. Refuse letting `k` out unless the answer's type is one that can be used once: `Step` would be
   declared linear, as `MArray` is, and state passing needs a function type that can be called once
   (there is none: a grade is on a binder, `(f : [1] s -> a)`, not on a type). Sound, and the most work:
   every coroutine type is linear, with all that uses it.

C. Refuse letting `k` out unless the operation is `@many`. Simple to say and to check. State, Random,
   Stream and Yield become `@many`, and so does every operation a program handles so. Resuming one of
   those is slower (the runtimes copy the continuation), in `bench/state` above all.

Not chosen: the program above is as it was.

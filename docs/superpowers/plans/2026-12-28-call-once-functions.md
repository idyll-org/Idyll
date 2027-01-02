# Call-once functions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A function value that holds something usable at most once (a value of a linear type, a one-shot continuation `k`, a function graded `[1]`) is itself linear: called at most once, never shared. This closes README's *Known gaps* closure hole and ROADMAP's borrows step 1 (its closure half).

**Architecture:** A new value form `Value::Once(VTy)` / `Core::Once(Rc<Core>)` wraps a function type the checker inferred to be call-once. `is_linear` says yes to it, so every existing rule in `linear.rs` (used at most once, never boxed, never given to `[]`, never held across `@many`, never top level) applies unchanged. It is never written: the checker infers it for lambdas, partial applications and handles, and a `Once` value fits only a parameter graded at most once or another `Once`.

**Tech Stack:** Rust (`compiler/idyllic-typecheck`), Idyll (`lib/Std`).

**Spec:** Claude Doc "Idyll: closures that copy linear values" (Dec 28, option 1, Chris picked it). Deviation, to tell Chris: no written spelling (`Once (a -> b)`) in this PR. Std's 12 state handlers are rewritten to apply their handle at once instead of returning it, so nothing in Std needs the spelling; adding it later only accepts more programs.

## Global Constraints

- docs/STYLE.md for every `.idl` change; `idyll fmt` and `idyll lint --deny warnings` clean (CLAUDE.md).
- A bug fixed gets a test of its exact program (docs/TESTING.md).
- IdyllBoot/ is not changed here (CLAUDE.md: its changes belong to the bootstrap work). New refusals are tested in Rust-only test files, not the shared corpora, so the differential test is unchanged. Tell the bootstrap session the rule.
- New error text goes through `idyll-props` snapshots (`INSTA_UPDATE=always`), reviewed.

## The rules (what each task builds)

- R1 call: an application, not itself the head of one, whose spine was given an argument of linear type (or whose head is `Once`) and that answers an explicit function, answers `Once` of it.
- R2 lambda: a lambda (or local function) that uses, from outside its own definition's parameters, a variable of linear type, a one-shot `k` (a clause's continuation of an operation that is not `@many`), or a function-typed variable graded at most once, is call-once: inferred as `Once (Pi)`; checked against a plain `Pi` it is an error (`CalledOnce`) unless what wants it allows once (an expected `Once`, a parameter graded at most once).
- R3 fit: `subtype(Once a, Once b) = subtype(a, b)`, `subtype(a, Once b) = subtype(a, b)`, `Once a` fits no plain type. Applying a `Once` value applies what it wraps.
- R4 handle: a `handle` with no expected type, one of whose clauses for an operation that is not `@many` is a lambda, answers `Once` of a fresh type.
- R5 codata: a `cocase` that uses a linear variable from outside it is refused (`CalledOnce`), as no Std code does that.

## Review Focus

- A definition's own parameters (`hold m u = m`) must stay a plain function type: only a partial application of it is call-once.
- `let f = \u -> m in f ()` (used once) must still check, and `.. in (f (), f ())` be refused through `linearLets`.
- A call-once closure given to a `[1]` parameter (`withFrame`-style) must check.
- `@linear` modules (prelude, `Std.St`, `Mut.Array`) default binders to `[1]`: R2's function-typed-graded case must not refuse their lambdas.
- `Elab.elab` and `Macro.ran` apply a handle whose clauses capture `k`: must check through R4.

---

### Task 1: `Once` in values, core, eval, quote, unify, subtype, printing, `is_linear`
Files: `value.rs`, `core.rs`, `eval.rs`, `unify.rs`, `linear.rs`, any exhaustive match the compiler names.
Test: unit test in `compiler/idyllic/tests/linear_closures.rs` comes in Task 2; this task's check is `cargo build` and the existing suites passing.

### Task 2: R1 partial applications, R3 applying a `Once`
Files: `elab.rs` (`TermKind::App`, `apply_to`). Test file `compiler/idyllic/tests/linear_closures.rs` (new): README's program refused; `hold (M.new 2 0)` used once accepted; partial application given to `twice : (() -> A) -> ..` refused.

### Task 3: R2 lambdas, spine exemption, `CalledOnce` error
Files: `elab.rs` (Lam infer/check, `mark_spine` at each binding's right side), `handlers.rs` (one-shot keys), `lib.rs` (error kind, diagnostic). Tests: inner `let` lambda escaping, function returning a lambda over its own array, `keep m = \u -> m` partially applied, local `let get u = m in get`, one-shot `k` resumed twice through a returned lambda: each refused; `let f = \u -> m in f ()` accepted; closure over an array given to `(f : [1] (() -> A))` accepted.

### Task 4: R4 handles, R5 cocase, Std's handlers
Files: `handlers.rs`, `elab.rs` (cocase); `lib/Std/src/{State,Stream,Low,Console,Terminal,Time,Random}.idl`, `bench/state/Idyll.idl`: each `threaded`-style helper takes the starting state and applies its handle. Tests: codata observed twice refused; Std, every example, IdyllBoot, StdProperties build; `cargo test` for idyllic, idyll-eval, idyll-props.

### Task 5: docs and PR
README *Known gaps* entry removed or narrowed to the `@many` case; ROADMAP borrows step 1 updated; TUTORIAL linear section gets a paragraph and a refused example. PR, CI, merge on green; message the bootstrap session with the rule.

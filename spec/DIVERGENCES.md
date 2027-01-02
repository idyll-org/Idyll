# Divergences

**Status: living.** Every place where the specification, the Rust
compiler, IdyllBoot, the reference interpreter, the runtimes and the docs
disagree, where behaviour looks unintended or unsound, or where the design
is not yet decided. Each is tagged **[D-N.k]** in chapter N's text and has
its entry, with each side, file and line, and the options, in
[divergences/NN.md](divergences/) (§1.3.3). This file is the index.

**Kinds.**

| Kind | Means |
| --- | --- |
| soundness hole | an accepted program can break a guarantee the type system states (totality, linearity, grades, one-shot resumption) |
| compiler bug | both compilers, or the Rust compiler or driver, do something unintended, or do not yet build what was decided |
| IdyllBoot gap | IdyllBoot does not yet do what the Rust compiler does |
| docs out of date | the tutorial, the docs or comments in the code say what neither compiler does, and the code is what is meant |
| undecided design | the implementations agree with the spec's text, but the text records a choice not yet made (the docs may say otherwise) |
| runtime disagreement | the reference interpreter, Glade and Silo disagree, or a runtime lacks what §14 asks |
| closed | settled: the implementations now do what the text says; the entry is kept so that its id still leads somewhere |

**Needs Chris's decision**: *yes* where settling it changes the language
or chooses between options; *no* where the way to settle it is already
clear (a port, a correction of the docs or of comments, or a design Chris
has decided that is not yet built).

**Counts**: 119 divergences: 54 undecided design, 13 compiler bug, 13 runtime disagreement, 13 docs out of date, 7 soundness hole, 13 IdyllBoot gap, 5 decided (D-14.3; D-7.5, D-8.3, D-9.2 and D-12.2, call-once functions, which IdyllBoot does not have yet), 1 closed (D-4.7); 84 need a decision.

## Soundness holes

These come first: each lets an accepted program break a guarantee of §7–§9.

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-6.4](divergences/06.md#d-64-a-natural-number-in-a-type-saturates-at-2128) | A natural number in a type saturates at 2¹²⁸ | soundness hole | no |
| [D-7.3](divergences/07.md#d-73-terminating-is-an-unchecked-promise-that-breaks-totality) | `@terminating` is an unchecked promise that breaks totality | soundness hole | yes |
| [D-8.4](divergences/08.md#d-84-matching-a-value-whose-grade-is-a-variable) | Matching a value whose grade is a variable | soundness hole | yes |
| [D-8.6](divergences/08.md#d-86-implicit-arguments-and-holes-filled-by-unification-are-not-charged) | Implicit arguments and holes filled by unification are not charged | soundness hole | yes |
| [D-8.10](divergences/08.md#d-810-a-call-once-function-held-across-a-many-shot-operation) | A call-once function held across a many-shot operation | soundness hole | no |
| [D-9.1](divergences/09.md#d-91-what-a-handled-computation-and-its-return-clause-use-is-counted-once-even-when-an-operation-clause-does-not-resume) | What a handled computation and its return clause use is counted once, even when an operation clause does not resume | soundness hole | yes |
| [D-13.18](divergences/13.md#d-1318-instances-a-derive-writes-are-not-judged-by-the-termination-checker) | Instances a derive writes are not judged by the termination checker | soundness hole | yes |

## All divergences, by chapter

### §2 Lexical structure ([divergences/02.md](divergences/02.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-2.1](divergences/02.md#d-21-u0005-and-u000b-are-white-space) | U+0005 and U+000B are white space | undecided design | yes |
| [D-2.2](divergences/02.md#d-22-a-leading-zero-ends-a-decimal-literal) | A leading zero ends a decimal literal | undecided design | yes |
| [D-2.3](divergences/02.md#d-23-integer-literals-are-limited-to-ints-range-before-their-type-is-known) | Integer literals are limited to `Int`'s range before their type is known | undecided design | yes |
| [D-2.4](divergences/02.md#d-24-a-float-literal-too-large-for-a-double) | A float literal too large for a double | undecided design | yes |
| [D-2.5](divergences/02.md#d-25-literate-modules-line-ends-and-idyllboot) | Literate modules: line ends, and IdyllBoot | IdyllBoot gap | yes |
| [D-2.6](divergences/02.md#d-26-a-form-feed-inside-a-hole) | A form feed inside a hole | undecided design | yes |

### §3 Layout ([divergences/03.md](divergences/03.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-3.1](divergences/03.md#d-31--closes-no-laid-out-block-opened-inside-its-braces) | `}` closes no laid-out block opened inside its braces | undecided design | yes |
| [D-3.2](divergences/03.md#d-32-columns-count-bytes-a-tab-is-one-column) | Columns count bytes; a tab is one column | undecided design | yes |
| [D-3.3](divergences/03.md#d-33-a--after-a-line-break-does-not-make-a-block-explicit) | A `{` after a line break does not make a block explicit | undecided design | yes |
| [D-3.4](divergences/03.md#d-34-handle-used-as-a-name-makes-a-later-with-a-handlers) | `handle` used as a name makes a later `with` a handler's | undecided design | yes |

### §4 Syntax ([divergences/04.md](divergences/04.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-4.1](divergences/04.md#d-41-where-linear-may-stand) | Where `@linear` may stand | undecided design | yes |
| [D-4.2](divergences/04.md#d-42-a-telescope-cannot-bind-_-though-types-are-printed-so) | A telescope cannot bind `_`, though types are printed so | undecided design | yes |
| [D-4.3](divergences/04.md#d-43-bare--as-a-goal) | Bare `?` as a goal (decided 2026-12-24, not built) | compiler bug | no |
| [D-4.4](divergences/04.md#d-44-which-modules-a-fixity-declaration-holds-in) | Which modules a fixity declaration holds in | undecided design | yes |
| [D-4.5](divergences/04.md#d-45-an-annotation-cannot-carry-an-effect-row) | An annotation cannot carry an effect row | undecided design | yes |
| [D-4.6](divergences/04.md#d-46-a-trailing-expression-in-a-module-other-than-the-root) | A trailing expression in a module other than the root | undecided design | yes |
| [D-4.7](divergences/04.md#d-47-attributes-on-local-definitions) | Attributes on local definitions | closed (PR 369, 2027-01-02) | no |
| [D-4.8](divergences/04.md#d-48-idyllboots-built-in-fixities-lack--and-) | IdyllBoot's built-in fixities lack `>>` and `<<` | IdyllBoot gap | no |

### §5 Modules and names ([divergences/05.md](divergences/05.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-5.1](divergences/05.md#d-51-which-files-are-a-directorys-module-and-whether-src-is-required) | Which files are a directory's module, and whether `src/` is required | undecided design | yes |
| [D-5.2](divergences/05.md#d-52-a-dependency-key-that-cannot-be-written-in-a-use) | A dependency key that cannot be written in a `use` | undecided design | yes |
| [D-5.3](divergences/05.md#d-53-the-prelude-defines-nothing--enforced-only-by-a-test) | The prelude defines nothing — enforced only by a test | undecided design | yes |
| [D-5.4](divergences/05.md#d-54-the-warning-for-hiding-otherwise) | The warning for hiding `otherwise` | IdyllBoot gap | yes |
| [D-5.5](divergences/05.md#d-55-pub-use-chains-depend-on-the-order-of-modules) | `@pub use` chains depend on the order of modules | compiler bug | yes |
| [D-5.6](divergences/05.md#d-56-error-categories) | Error categories | undecided design | yes |

### §6 Core ([divergences/06.md](divergences/06.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-6.1](divergences/06.md#d-61-idyllboots-core-and-values-are-not-exactly-the-rust-compilers) | IdyllBoot's Core and values are not exactly the Rust compiler's | IdyllBoot gap | no |
| [D-6.2](divergences/06.md#d-62-comments-in-the-rust-compiler-say-recursive-definitions-never-unfold) | Comments in the Rust compiler say recursive definitions never unfold | docs out of date | no |
| [D-6.3](divergences/06.md#d-63-docscodatamd-says-idyllboot-has-no-codata) | docs/CODATA.md says IdyllBoot has no codata | docs out of date | no |
| [D-6.4](divergences/06.md#d-64-a-natural-number-in-a-type-saturates-at-2128) | A natural number in a type saturates at 2¹²⁸ | soundness hole | no |
| [D-6.5](divergences/06.md#d-65-idyllboot-refuses-a-natural-number-past-263--1-in-a-type) | IdyllBoot refuses a natural number past 2⁶³ − 1 in a type | IdyllBoot gap | no |

### §7 Typing ([divergences/07.md](divergences/07.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-7.1](divergences/07.md#d-71-cumulativity-reaches-into-function-codomains-and-data-arguments) | Cumulativity reaches into function codomains and data arguments | docs out of date | yes |
| [D-7.2](divergences/07.md#d-72-a-recursive-definition-with-no-parameters-cannot-declare-div) | A recursive definition with no parameters cannot declare `Div` | undecided design | yes |
| [D-7.3](divergences/07.md#d-73-terminating-is-an-unchecked-promise-that-breaks-totality) | `@terminating` is an unchecked promise that breaks totality | soundness hole | yes |
| [D-7.4](divergences/07.md#d-74-division-by-zero-and-arrayset-out-of-bounds-are-pure-failures) | Division by zero and `arraySet` out of bounds are pure failures | undecided design | yes |
| [D-7.5](divergences/07.md#d-75-a-linear-value-captured-by-a-closure-is-used-more-than-once-cross-reference) | A linear value captured by a closure is used more than once (cross-reference) | decided: call-once functions (Chris, 2026-12-28); IdyllBoot gap | no |
| [D-7.6](divergences/07.md#d-76-comments-in-the-rust-compiler-describe-an-older-termination-rule) | Comments in the Rust compiler describe an older termination rule | docs out of date | no |
| [D-7.7](divergences/07.md#d-77-which-recursive-definitions-that-terminate-compute-in-types) | Which recursive definitions that terminate compute in types | undecided design | yes |
| [D-7.8](divergences/07.md#d-78-the-right-hand-side-of-an-unreachable-equation-is-not-checked) | The right-hand side of an unreachable equation is not checked | undecided design | yes |
| [D-7.9](divergences/07.md#d-79-idyllboot-does-not-see-a-nat-counted-down-past-a-test-as-smaller) | IdyllBoot does not see a `Nat` counted down past a test as smaller | IdyllBoot gap | no |
| [D-7.10](divergences/07.md#d-710-idyllboot-works-out-every-value-however-long-it-takes) | IdyllBoot works out every value, however long it takes | IdyllBoot gap | no |

### §8 Grades ([divergences/08.md](divergences/08.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-8.1](divergences/08.md#d-81-where-counts-saturate-and-how-large-a-grade-literal-may-be) | Where counts saturate, and how large a grade literal may be | undecided design | yes |
| [D-8.2](divergences/08.md#d-82-a-range-whose-ends-are-not-both-constants) | A range whose ends are not both constants | undecided design | yes |
| [D-8.3](divergences/08.md#d-83-a-linear-value-captured-by-a-closure-or-a-partial-application) | A linear value captured by a closure or a partial application | decided: call-once functions (Chris, 2026-12-28); IdyllBoot gap | no |
| [D-8.4](divergences/08.md#d-84-matching-a-value-whose-grade-is-a-variable) | Matching a value whose grade is a variable | soundness hole | yes |
| [D-8.5](divergences/08.md#d-85-no-approximation-between-box-grades) | No approximation between box grades | undecided design | yes |
| [D-8.6](divergences/08.md#d-86-implicit-arguments-and-holes-filled-by-unification-are-not-charged) | Implicit arguments and holes filled by unification are not charged | soundness hole | yes |
| [D-8.7](divergences/08.md#d-87-a-right-hand-side-that-calls-used-a-symbolic-number-of-times) | A right-hand side that calls, used a symbolic number of times | undecided design | yes |
| [D-8.8](divergences/08.md#d-88-is-every-constructor-field-linear) | Is every constructor field linear? | docs out of date | yes |
| [D-8.9](divergences/08.md#d-89-a-linear-value-bound-by-a-pattern) | A linear value bound by a pattern | IdyllBoot gap | no |
| [D-8.10](divergences/08.md#d-810-a-call-once-function-held-across-a-many-shot-operation) | A call-once function held across a many-shot operation | soundness hole | no |

### §9 Effects ([divergences/09.md](divergences/09.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-9.1](divergences/09.md#d-91-what-a-handled-computation-and-its-return-clause-use-is-counted-once-even-when-an-operation-clause-does-not-resume) | What a handled computation and its return clause use is counted once, even when an operation clause does not resume | soundness hole | yes |
| [D-9.2](divergences/09.md#d-92-a-one-shot-resumption-captured-by-a-closure-can-be-resumed-twice) | A one-shot resumption captured by a closure can be resumed twice | decided: call-once functions (Chris, 2026-12-28); IdyllBoot gap | no |
| [D-9.3](divergences/09.md#d-93-process-includes-raw-memory-access-through-the-ffi) | `Process` includes raw memory access through the FFI | undecided design | yes |

### §10 Thunks ([divergences/10.md](divergences/10.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-10.1](divergences/10.md#d-101-a-thunk-is-not-put-off-where-the-expected-type-reaches-the-terms-own-type-variable-first) | A thunk is not put off where the expected type reaches the term's own type variable first | undecided design | yes |
| [D-10.2](divergences/10.md#d-102-idyllboots-evaluator-has-no-thunk-natives) | IdyllBoot's evaluator has no `Thunk` natives | IdyllBoot gap | no |

### §11 Elaboration ([divergences/11.md](divergences/11.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-11.1](divergences/11.md#d-111-which-unification-problems-are-postponed) | Which unification problems are postponed | undecided design | yes |
| [D-11.2](divergences/11.md#d-112-which-instances-a-search-may-find) | Which instances a search may find | docs out of date | yes |
| [D-11.3](divergences/11.md#d-113-an-update-of-a-field-that-several-records-have) | An update of a field that several records have | IdyllBoot gap | no |
| [D-11.4](divergences/11.md#d-114-docscodatamd-says-idyllboot-has-no-codata) | docs/CODATA.md says IdyllBoot has no codata | docs out of date | no |
| [D-11.5](divergences/11.md#d-115-the-missing-case-reported-for-a-match_pattern-match) | The missing case reported for a `@match_pattern` match | docs out of date | yes |
| [D-11.6](divergences/11.md#d-116-a-goal-in-a-type-unifies-with-anything) | A goal in a type unifies with anything (decided 2026-12-24, not built) | compiler bug | no |
| [D-11.7](divergences/11.md#d-117-a-goal-inside-an-expression-cannot-be-run-reaching-one-is-catchable) | A goal inside an expression cannot be run; reaching one is catchable (decided 2026-12-24, not built) | compiler bug | no |
| [D-11.8](divergences/11.md#d-118-bare--goals-and-goal-names-per-definition) | Bare `?` goals and goal names per definition (decided 2026-12-24, not built) | compiler bug | no |
| [D-11.9](divergences/11.md#d-119-provisional-definitions-and-deferred-type-errors) | Provisional definitions and deferred type errors (decided 2026-12-24, not built) | compiler bug | no |

### §12 Dynamic semantics ([divergences/12.md](divergences/12.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-12.1](divergences/12.md#d-121-a-one-shot-resumption-resumed-a-second-time) | A one-shot resumption resumed a second time | runtime disagreement | yes |
| [D-12.2](divergences/12.md#d-122-an-in-place-update-can-be-observed-through-a-linear-value-captured-by-a-closure) | An in-place update can be observed through a linear value captured by a closure | decided: call-once functions (Chris, 2026-12-28); IdyllBoot gap | no |
| [D-12.3](divergences/12.md#d-123-reaching-a-goal) | Reaching a goal | runtime disagreement | yes |
| [D-12.4](divergences/12.md#d-124-a-box-of-grade-0-is-not-lowered) | A box of grade `0` is not lowered | runtime disagreement | yes |

### §13 Macros ([divergences/13.md](divergences/13.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-13.1](divergences/13.md#d-131-the-step-limit-of-a-macro-run-and-the-memory-watch) | The step limit of a macro run, and the memory watch | undecided design | yes |
| [D-13.2](divergences/13.md#d-132-cfg-on-an-equation-that-is-not-a-definitions-first) | `@cfg` on an equation that is not a definition's first | undecided design | yes |
| [D-13.3](divergences/13.md#d-133-errors-of-a-cfg-read-in-a-parse-alternative-that-is-given-up) | Errors of a `@cfg` read in a parse alternative that is given up | undecided design | yes |
| [D-13.4](divergences/13.md#d-134-how-includestr-resolves-links-and-) | How `includeStr` resolves links and `..` | undecided design | yes |
| [D-13.5](divergences/13.md#d-135-a-call-that-starts-an-expression-standing-as-an-item-is-not-parenthesised) | A call that starts an expression standing as an item is not parenthesised | undecided design | yes |
| [D-13.6](divergences/13.md#d-136-what-counts-as-a-letter-when-a-token-is-reflected) | What counts as a letter when a token is reflected | IdyllBoot gap | yes |
| [D-13.7](divergences/13.md#d-137-attributes-other-than-cfg-before-a-macro-declaration) | Attributes other than `@cfg` before a `macro` declaration | undecided design | yes |
| [D-13.8](divergences/13.md#d-138-fragment-kinds-a-pattern-does-not-know) | Fragment kinds a pattern does not know | undecided design | yes |
| [D-13.9](divergences/13.md#d-139-a-trailing-separator-in-a-repetition) | A trailing separator in a repetition | undecided design | yes |
| [D-13.10](divergences/13.md#d-1310-repetitions-of-different-lengths-in-one-transcription) | Repetitions of different lengths in one transcription | undecided design | yes |
| [D-13.11](divergences/13.md#d-1311-a-malformed-pattern-macro-rule-is-reported-only-when-reached-with-empty-input) | A malformed pattern-macro rule is reported only when reached with empty input | undecided design | yes |
| [D-13.12](divergences/13.md#d-1312-which-uses-the-program-that-runs-a-macro-sees) | Which `use`s the program that runs a macro sees | undecided design | yes |
| [D-13.13](divergences/13.md#d-1313-a-fail-token-nested-in-an-answer) | A `Fail` token nested in an answer | undecided design | yes |
| [D-13.14](divergences/13.md#d-1314-what-a-failed-call-leaves-behind) | What a failed call leaves behind | undecided design | yes |
| [D-13.15](divergences/13.md#d-1315-the-effects-of-a-run-that-is-set-aside) | The effects of a run that is set aside | undecided design | yes |
| [D-13.16](divergences/13.md#d-1316-macros-and-derives-fresh-names-can-be-the-same) | Macros' and derives' fresh names can be the same | compiler bug | yes |
| [D-13.17](divergences/13.md#d-1317-budgets-set-from-the-environment) | Budgets set from the environment | undecided design | yes |
| [D-13.18](divergences/13.md#d-1318-instances-a-derive-writes-are-not-judged-by-the-termination-checker) | Instances a derive writes are not judged by the termination checker | soundness hole | yes |
| [D-13.19](divergences/13.md#d-1319-a-local-module-can-capture-a-derives-global-path) | A local module can capture a derive's `Global` path | compiler bug | yes |
| [D-13.20](divergences/13.md#d-1320-a-pattern-macro-declaration-needs-a-laid-out-block-which-only-code-can-write) | A pattern-macro declaration needs a laid-out block, which only `Code` can write | undecided design | yes |
| [D-13.21](divergences/13.md#d-1321-layout-keywords-in-a-pattern-open-a-block) | Layout keywords in a pattern open a block | undecided design | yes |
| [D-13.22](divergences/13.md#d-1322-the-editors-tree-does-not-read-pattern-macros-or-a-call-that-starts-an-item) | The editor's tree does not read pattern macros or a call that starts an item | compiler bug | no |
| [D-13.23](divergences/13.md#d-1323-idyllboots-include-root-is-the-repository-not-the-package) | IdyllBoot's include root is the repository, not the package | IdyllBoot gap | no |
| [D-13.24](divergences/13.md#d-1324-what-one-call-may-be-given-and-what-is-run-after-one-that-ran-out) | What one call may be given, and what is run after one that ran out | IdyllBoot gap | no |

### §14 Cut ([divergences/14.md](divergences/14.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-14.1](divergences/14.md#d-141-duplicate-declarations-are-accepted-silently) | Duplicate declarations are accepted silently | undecided design | yes |
| [D-14.2](divergences/14.md#d-142-the-front-ends-reader-and-the-runtimes-reader-read-different-languages) | The front end's reader and the runtimes' reader read different languages | undecided design | yes |
| [D-14.3](divergences/14.md#d-143-which-machine-defines-what-a-program-means) | Which machine defines what a program means | decided: §12 (Chris, 2026-12-29) | no |
| [D-14.4](divergences/14.md#d-144-floor-saturates-on-a-finite-float-outside-ints-range) | `floor` saturates on a finite float outside `Int`'s range | undecided design | yes |
| [D-14.5](divergences/14.md#d-145-exit-status-outside-0255) | Exit status outside 0..255 | runtime disagreement | yes |
| [D-14.6](divergences/14.md#d-146-the-order-of-fsreaddirs-names) | The order of `Fs.readDir`'s names | undecided design | yes |
| [D-14.7](divergences/14.md#d-147-the-drivers-marks-are-in-band-and-a-program-can-print-them) | The driver's marks are in band, and a program can print them | compiler bug | yes |
| [D-14.8](divergences/14.md#d-148-the-front-end-writes-inf-and-nan-which-no-runtime-reads) | The front end writes `inf` and `NaN`, which no runtime reads | compiler bug | yes |
| [D-14.9](divergences/14.md#d-149-the-reference-interpreter-does-not-do-threads-transactions-c-sockets-or-the-terminal) | The reference interpreter does not do threads, transactions, C, sockets or the terminal | runtime disagreement | yes |
| [D-14.10](divergences/14.md#d-1410-the-hash-primitive-is-fixed-and-unkeyed) | The `hash` primitive is fixed and unkeyed | undecided design | yes |
| [D-14.11](divergences/14.md#d-1411-any-cannot-hold-a-word) | `any` cannot hold a word | undecided design | yes |
| [D-14.12](divergences/14.md#d-1412-compactsize-differs-between-glade-and-silo) | `compactSize` differs between Glade and Silo | runtime disagreement | yes |
| [D-14.13](divergences/14.md#d-1413-the-runtimes-do-not-check-every-arity) | The runtimes do not check every arity | runtime disagreement | yes |

### §15 Glade ([divergences/15.md](divergences/15.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-15.1](divergences/15.md#d-151-glade-writes-testfails-message-quoted) | Glade writes `Test.fail`'s message quoted | runtime disagreement | yes |
| [D-15.2](divergences/15.md#d-152-a-kept-image-is-trusted) | A kept image is trusted | undecided design | yes |
| [D-15.3](divergences/15.md#d-153-glade-writes-a-stops-message-before-flushing-standard-output) | Glade writes a stop's message before flushing standard output | runtime disagreement | yes |
| [D-15.4](divergences/15.md#d-154-the-debuggers-known-gaps) | The debugger's known gaps (known gap) | runtime disagreement | no |

### §16 Silo ([divergences/16.md](divergences/16.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-16.1](divergences/16.md#d-161-a-release-build-of-a-package-with-exports-is-named-and-run-as-an-executable) | A release build of a package with exports is named and run as an executable | compiler bug | yes |
| [D-16.2](divergences/16.md#d-162-silos-executables-can-sample-themselves-which-the-tutorial-says-they-cannot) | Silo's executables can sample themselves, which the tutorial says they cannot | docs out of date | yes |
| [D-16.3](divergences/16.md#d-163-glade-and-silo-answer-processcovered-differently) | Glade and Silo answer `Process.covered` differently | runtime disagreement | yes |
| [D-16.4](divergences/16.md#d-164-the-host-functions-of-a-library-are-documented-in-a-file-that-does-not-exist) | The host functions of a library are documented in a file that does not exist | docs out of date | yes |

### §17 AxCut ([divergences/17.md](divergences/17.md))

| Id | Title | Kind | Needs Chris's decision |
| --- | --- | --- | --- |
| [D-17.1](divergences/17.md#d-171-the-crate-calls-sym-repstr-and-documents-it-as-a-string) | The crate calls `sym` `Rep::Str`, and documents it as a String | docs out of date | no |
| [D-17.2](divergences/17.md#d-172-the-machines-documentation-is-out-of-date) | The machine's documentation is out of date | docs out of date | no |
| [D-17.3](divergences/17.md#d-173-the-machine-performs-few-of-the-worlds-operations) | The machine performs few of the world's operations | runtime disagreement | no |
| [D-17.4](divergences/17.md#d-174-the-machine-takes-a-default-arm-or-the-true-branch-where-the-chapter-is-stuck) | The machine takes a default arm, or the true branch, where the chapter is stuck | runtime disagreement | no |
| [D-17.5](divergences/17.md#d-175-a-program-carries-no-arities-so-arms-and-methods-are-held-to-them-only-while-it-runs) | A program carries no arities, so arms and methods are held to them only while it runs | undecided design | yes |
| [D-17.6](divergences/17.md#d-176-glades-docscutmd-calls-axcut-linear) | Glade's `docs/CUT.md` calls AxCut linear | docs out of date | no |
| [D-17.7](divergences/17.md#d-177-the-lowering-gives--for-an-erased-value-where-a-binder-of-another-representation-takes-it) | The lowering gives `()` for an erased value where a binder of another representation takes it | compiler bug | no |

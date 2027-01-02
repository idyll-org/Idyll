# Conformance programs

Each file here is one program and what a conforming implementation must
make of it: refuse it, accept it, or run it to a given answer or output.
The programs are grouped by the chapter whose rules they exercise
(`07-types/`, `13-macros/`, ...), one program to a file, each named in
kebab-case for what it tests.

CI holds both compilers to every program here:

* **the Rust compiler** (`compiler/idyllic/tests/spec_conformance.rs`):
  each program is compiled as a package of one module with Std, and
  refused, checked, or run on the reference interpreter (`idyll-eval`)
  and on Glade, as its header says (the compiler job, step *The
  specification's conformance programs*);
* **IdyllBoot**, the compiler written in Idyll (`compiler/idyllic/tests/boot.rs`,
  the tests named `boot_*_the_spec_programs_*`): its tokens, layout,
  parse, renaming, typing (with every error it reports) and what its
  reference interpreter computes must be the same as the Rust compiler's,
  program by program (the IdyllBoot jobs, parts 3 and 4).

## The header

A program starts with its header: the lines at the top of the file that
start with `--`. The first line that does not (a blank line included)
ends it. A byte order mark before the first line is skipped. In the EBNF
of §1.4, where `TEXT` is any characters up to the end of the line, `SP`
one space, `NL` the end of a line, and `DIGIT` a decimal digit:

```
header        ::= header-line*
header-line   ::= ( spec-line | expect-line | output-line
                  | divergence-line | comment-line ) NL
spec-line     ::= '-- spec:' SP TEXT
expect-line   ::= '-- expect:' SP expectation
expectation   ::= 'value' SP TEXT
                | 'output'
                | 'stop'
                | 'exit' SP '-'? DIGIT+
                | 'accept'
                | 'reject' ( SP stage )?
stage         ::= 'lex' | 'layout' | 'parse' | 'rename' | 'type' | 'grade'
                | 'effect' | 'termination' | 'coverage' | 'macro'
output-line   ::= '-- |' ( SP TEXT )?
divergence-line ::= '-- divergence:' SP tag ( ( ',' | SP ) SP* tag )* ( SP '(IdyllBoot)' )?
tag           ::= 'D-' DIGIT+ '.' DIGIT+
comment-line  ::= '--' TEXT        (any other comment: let be)
```

with these further rules, each of which the runner checks (a header that
breaks one fails, saying which):

* there is at least one `spec-line`, naming the sections and rules the
  program exercises (`-- spec: §7.3.2 T-App`), and exactly one
  `expect-line`;
* `output-line`s are allowed only with `output`, `stop` or `exit`. The
  text of each, after `-- | `, is one line the program writes to standard
  output; `-- |` alone is an empty line;
* a line that starts `-- spec`, `-- expect` or `-- divergence` without
  the colon is an error, not a comment;
* trailing spaces on a header line are ignored.

After the header comes the program: declarations and, optionally, a final
expression, as `idyll run` takes a file.

### What each expectation means

| Expectation | The program must |
| --- | --- |
| `accept` | check: no error (warnings are allowed). It is not run. |
| `reject` | be refused at compile time: at least one error. |
| `reject S` | be refused at stage `S` (below). |
| `value V` | check, and come to `V` as the REPL shows the answer: the value alone (`42`), the value and its type exactly as `idyll run` prints them (`42 : Int`), or, for an answer with nothing to show (a function), `: T`. |
| `output` | check, run to an end, and write exactly the `-- | ` lines to standard output (nothing, if there are none). What is written is compared line by line, so whether the last line ends in a newline is not. The answer itself is not part of the output. |
| `stop` | check, and be stopped by an error of its own as it runs (dividing by zero, an index past the end, `fail`); with `-- | ` lines, having written exactly those first. |
| `exit N` | check, and end itself with `exit`, with status `N`; with `-- | ` lines, having written exactly those first. |

A program that is run is run on the reference interpreter
(5 000 000 steps; one that needs more fails as not finishing) and, where
`glade` is on the `PATH` (always on CI), on Glade (20 seconds), and must
come to what is expected on each. The reference interpreter does not run
threads: a program that starts one is run on Glade alone.

### Stages

The stage of a refusal is told from the Rust compiler's diagnostics,
which it reports in the order of its passes; the stage is the pass of the
first error:

| Stage | The first error is |
| --- | --- |
| `lex` | the lexer's (§2) |
| `layout` | the layout rule's (§3) |
| `macro` | a macro's or a derive's, as it is expanded (§13) |
| `parse` | the parser's (§4), including fixity and `@cfg` errors |
| `rename` | the renamer's (§5): names, modules, visibility, `includeStr` |
| `type` | the checker's, whatever it found (§7–§11) |
| `grade` | the checker's, about grades, boxes or linearity (§8) |
| `effect` | the checker's, about effects, rows or handlers (§9) |
| `termination` | the checker's, a recursion not seen to end (§7) |
| `coverage` | the checker's, cases missing, unreachable or impossible (§7) |

The checker is one pass, so `type` is met by any error of the checker's,
and `grade`, `effect`, `termination` and `coverage` each by at least one
error of that kind among the checker's. (Which kinds of error are which
is the list `checker_stage` in `spec_conformance.rs`; a kind of error not
in it counts as `type`.)

## Divergences: expected failures

A program whose result is not what the spec says, because an
implementation diverges from it, stays, with its divergence named in its
header:

```
-- divergence: D-9.2
```

(the tag is the entry in [`../divergences/`](../divergences/) and
[`../DIVERGENCES.md`](../DIVERGENCES.md)). Then:

* if it fails, it is an **expected failure**: listed as `XFAIL`, with
  why, and CI passes;
* if it passes, it is an **unexpected pass**: listed as `XPASS`, and CI
  passes, but the divergence may be closed, or the tag is on a test that
  does not show it (some divergences are between the docs and both
  compilers, and a test of what the compilers do passes);
* a tag line ending ` (IdyllBoot)` names a divergence of IdyllBoot's
  alone: the Rust runner holds the program to its header as if it named
  none, and only the IdyllBoot comparison counts it an expected failure;
* in the IdyllBoot comparison, a program that names a divergence may
  differ between the two compilers without failing CI, and is listed as
  an expected failure there too.

A program with no divergence tag that fails, and a header that cannot be
read, fail CI, one line for each:

```
FAIL   07-types/t-app-wrong-argument.idl: refused at rename, and it should be at type: name not in scope: y (used here)
XFAIL  09-effects/one-shot-resumption-escapes.idl [D-9.2]: checks, and it should be refused
XPASS  07-types/cumulativity-codomain.idl [D-7.1]: passes; close the divergence or drop the tag
spec conformance: 607 programs: 567 pass, 0 fail, 12 expected failures (divergences), 28 unexpected passes
```

## Running them

From the repository, with `glade` on the `PATH` (without it, the programs
run on the reference interpreter alone):

```sh
cd compiler && cargo test -p idyllic --test spec_conformance -- --nocapture
```

`IDYLL_SPEC=07-types` (any part of a path) runs only the programs whose
path has it in it. IdyllBoot's comparisons need `silo`, and build
IdyllBoot first, which takes about ten minutes:

```sh
cd compiler && cargo test -p idyllic --test boot spec_programs -- --nocapture
```

(`IDYLL_BOOT_BUILT=path/to/IdyllBoot` uses one built already.)

To run one by hand with the driver, copy it to a PascalCase file name:
the driver takes a file as a module, and a module's name is PascalCase
(`idyll run`, unlike the runner, refuses `t-app.idl`). Note that `idyll
run` exits 0 on a program that does not compile: read what it says.

**Formatting.** The programs here are left out of CI's `idyll fmt
--check`: the tests of lexing and layout have to be written as they are
(tabs, CR line ends, explicit braces), and some programs do not parse at
all. Run `idyll fmt` on any other program before adding it.

## For §1.5

The text below is for §1.5 of [01-introduction.md](../01-introduction.md).

> ### §1.5 Conformance programs
>
> The directory `spec/conformance/` holds the **conformance programs**:
> programs every conforming implementation must agree on. Each is one
> file, under the directory of the chapter whose rules it exercises, and
> starts with a header of `--` comment lines that says what the
> implementation must make of it (the header's grammar is in
> `spec/conformance/README.md`):
>
> * `-- spec:` names the sections and rules it exercises, by number and
>   rule name (`-- spec: §7.3.2 T-App`); a rule is backed by the programs
>   that name it.
> * `-- expect:` says what must happen: `accept`, it checks; `reject`, it
>   is refused at compile time, and `reject S`, refused at stage `S`
>   (`lex`, `layout`, `macro`, `parse`, `rename`, or the checker's:
>   `type`, or more narrowly `grade`, `effect`, `termination`,
>   `coverage`); `value V`, it checks and its answer, as the REPL shows
>   it, is `V`; `output`, it checks and running it writes exactly the
>   lines that follow, each written `-- | ` and the line; `stop`, it is
>   stopped by an error of its own; `exit N`, it ends itself with status
>   `N`.
> * `-- divergence: D-N.k` marks a program whose result is not what the
>   spec says, because of the divergence [D-N.k]: it is an expected
>   failure until the divergence is settled.
>
> A conforming implementation must give, for every conformance program
> that names no divergence, the result its header states. A program's
> meaning is the meaning the rest of this specification gives it; the
> conformance programs illustrate the rules and do not add to them, and
> where a program and the text disagree, the disagreement is a defect of
> one of them, to be recorded as a divergence.
>
> **Note.** The two compilers are held to the conformance programs on
> every change: the Rust compiler by `compiler/idyllic/tests/spec_conformance.rs`,
> each program run on the reference interpreter (§12) and on Glade
> (§15), and IdyllBoot by comparison with the Rust compiler, pass by
> pass, in `compiler/idyllic/tests/boot.rs`.

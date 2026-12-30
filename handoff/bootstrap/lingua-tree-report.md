# The editor tree (`idyll tree`) as a Lingua `syntax!` in IdyllBoot: findings, prototype, plan

This was an investigation. Nothing in `/home/user/idyll` was edited, nothing was pushed, and no PR was opened.

- **Base:** PR #335's head, `3cce3b00` (the `/home/user/idyll-onlingua` HEAD).
- **Worktree:** `/home/user/idyll-treeinv`, detached at that commit. It is removed at the end.
- **Prototype:** kept in `/tmp/claude-0/s/063156827338/scratchpad/lingua-tree-proto/`:
  - `TreeLex/`: copies of IdyllBoot's lexer and layout, plus the fold, `src/Fold.idl`;
  - `TreeGrammar/`: the `syntax!`, `src/Grammar.idl`;
  - `TreeMain/`: the JSON writer, `src/Main.idl`;
  - `TreeDraft/`: the first draft, with a stub fold;
  - `cmp.py`: compares the output with `idyll tree --json`;
  - `macros-fuel.patch`: the local fuel override.
- **Logs:** `/tmp/claude-0/s/063156827338/scratchpad/ti-*.log` and `ti/` (runs `run*.boot`, comparisons `run*.cmp`).

## TL;DR

1. **The grammar fits.** tree.rs's grammar can be written as one Lingua `syntax!` of 127 rules with no LL(4) conflict and no precedence table, since tree.rs reads operator chains flat. It is front/'s `port/front/src/Syntax.mw` brought up to tree.rs. Everything a fixed lookahead cannot decide is done in the fold that feeds Lingua. That fold gives "contextual" kinds; it stands in for the missing `context` section and fixed-text tokens.
2. **The prototype agrees byte for byte.** It runs a Lingua parse over IdyllBoot's own lexer and layout. Its `"tree"` JSON is the same as `idyll tree --json`'s for:
   - every accepted program of the corpus: **854/854**;
   - **175/175** repository files tried (the 173 smallest, plus `IdyllBoot/src/Build.idl` and `Items.idl`).
   - The comparison is ids and roles aside (the declarations are not ported yet).
   - The files tried include IdyllBoot's own sources up to 56 KB.
3. **Four blockers before it can go into IdyllBoot**, all outside the grammar itself:
   - **B1. The macro step budget.** Expanding the grammar takes ~1–3·10⁹ steps. Both compilers stop a call at 2·10⁸ (`compiler/idyllic/src/macros.rs:35`, `IdyllBoot/src/Macros.idl:65`). On Rust the expansion takes **3 min 40 s at 0.56–0.73 GB**.
   - **B2. The native build blows up.** The derived `PartialEq` of the generated kinds type (~200 nullary constructors; `Lingua/src/Internal/Gen.idl:804`) is compiled into two LLVM functions of **~860k–894k lines**. Silo's `clang -O2` had not finished them after 60 min. IdyllBoot's native build, and CI's `boot-build` job (45-min timeout), would never finish.
   - **B3. Lingua's runtime parse is superlinear on Glade.** About 9× per doubling of the input, with the same result for Lingua's own Calc grammar:
     - Calc: 29 KB 21 s, 61 KB 222 s, 4.6 GB;
     - the Idyll grammar: `Items.idl` (56 KB) 105 s, 4.6 GB.
     - IdyllBoot's sources run to 356 KB (`Elab.idl`).
   - **B4. `idyll tree`, and so `idyll-driver/tests/tree.rs`, reports a parse error on any file with a macro call.** A `syntax!` in `IdyllBoot/src` breaks `every_program_here_is_its_tree_and_reads_with_no_error` (`idyll-driver/tests/tree.rs:119`).
4. **Recommended first PR (PR A):** the Lingua-side fixes for B2 and B3, plus a configurable or raised budget for B1. Each is small and in vendored code (`vendor/Lingua`, and the two `fuel` constants), and none is useful only to IdyllBoot. The tree work proper (PR C) stands on them. Section 5 has the whole order.

---

## 1. What `idyll tree` and `idyll tree --json` print

### Where it is

- The command: `idyll-driver/src/main.rs:299-307` (`Tree { file, json }`), dispatched at `:745`.
- The front end: `idyll-driver/src/editor/tree.rs`.
- The grammar: `compiler/idyllic-format/src/tree.rs`.
- The format's documentation: `docs/EDITOR.md` §1 (l.21-210):
  - "These are all there are", l.155: the node kinds;
  - l.210: kinds are never renamed within `idyll-tree/1`.

### What it reads

`editor/tree.rs:93-143` (`show`, `read`):

- The file is read as UTF-8; a `.lidl` file is read as its code cells (`idyllic::literate::code`).
- It is lexed (`idyllic_lexer::tokenize`) and laid out (`idyllic_layout::layout`).
- It is read with **`tree::read_lossy`**, which never fails (`tree.rs:381-457`).

### The tree

A node's span is from its first child to its last; a node with no children is placed where it opened (`editor/tree.rs:164-196`).

**Node kinds** are tree.rs's `Kind`s (`tree.rs:22-139`), printed as their Debug names, with two exceptions:

- `DataKind` is printed as `Kind`;
- `FixityOp` is flattened: only `BareOp` or `ParenOp` appears, "as Lingua makes no node for a choice".

**Leaf kinds:**

- **Real tokens** are named as front/'s lexer named them (`token_name`, `editor/tree.rs:201-270`):
  - `LowerIdent`, `Equals`, `TypeUpper`;
  - an integer by how it is written: `Decimal`, `Hexadecimal`, `Octal`, `Binary`, a leading `-` ignored;
  - `Inf` or `Infinity`, by its spelling.
- **Trivia:** `Whitespace` and `Comment`.
- **Virtual tokens:** `VLBrace`, `VRBrace` and `VSemi`, with empty text and `"trivia":true`.
- **Error:** what the layout dropped (an unmatched `}`), or what the lexer could not read.

**Trivia placement** (`tree.rs:12-13`, `trivia_of` `:221-249`, `line_end` `:254-264`, `lexemes` `:290-334`, `Reader::node`/`take`):

- A run of spaces and line ends is one `Whitespace` leaf. A comment is a `Comment` leaf, from `--` to the end of its line.
- Trivia goes **before a node opens, into the node around it, and otherwise into the node being read**. This is Lingua's rule (Lingua `docs/DESIGN.md` §3: "trivia before a node goes to its parent, before the node opens").
- A block's virtual close and `;` stand where the last token before them ends. If a comment follows that token on its line, they stand after the comment. So trailing blank lines and comments go *after* the block, and so into the parent.
- An empty block's open moves with its close. A non-empty block's open stands at its first token.
- On a tie, the virtual token comes before the trivia.
- A negative number `-1` is one token (`idyllic_parser::negative_literals`).

### Errors and the stuck message

`editor/tree.rs:121-138`:

1. The lexer's diagnostics come first, then the layout's.
2. Then the parser's (`idyllic_parser::parse`), leaving out any that falls on a token the lexer already marked `Error`.
3. If, and only if, there were none so far: one problem for each place the tree's grammar got stuck, reading "the parser reads this, but the editor's grammar has no rule for it: it is kept as its tokens".
4. All are sorted by span. Each message is on one line: the message, then `: label` if the label says more (`problem`, `:148-155`).

### The two outputs

**Text** (`Tree::text`, `:287-306`):

- `== FILE`;
- an `error at N: msg` line for each problem;
- then one node per line, two spaces in per level, a leaf's text after its kind as Rust's `{:?}` writes a string. That quoting is Rust's `str::escape_debug`, including its Unicode "printable" tables.

**JSON** (`Tree::json`, `:309-339`). One line, then a newline:

```
{"format":"idyll-tree/1","file":F,"bytes":N,"errors":[{"span":[a,b],"message":M}...],
 "declarations":[{"id":I,"role":"definition"|"signature","kind":K,"name":X,"span":[a,b]}...],
 "tree":NODE}
```

- `NODE` is `{"kind":K,"span":[a,b]` plus:
  - optionally `"id"` and `"role"`;
  - then for a leaf `,"text":T` and `,"trivia":true` if it is trivia, or for a node `,"children":[...]`;
  - then `}` (`node_json`, `:343-383`).
- Strings escape only `"`, `\`, `\n`, `\r`, `\t` and `< 0x20` or `0x7f` as `\u00XX` (`:387-403`). This is easier to match byte for byte than the text form's Debug quoting.
- **Declarations** are Mira's ids (`declare`, `:470-712`):
  - `value:f`, `type:T/C`, `effect:E/op`, `trait:T/m`, `instance:…`, `fixity:…`, `use:…`;
  - `#2` for a repeat;
  - with modules: `value:M.f`.
  - They are computed from the printed tree alone, so they port as a tree walk of about 250 Rust lines.

### Where it is tested

**`idyll-driver/tests/tree.rs`**:

| Line | Test | What it checks |
| ---: | --- | --- |
| 119 | `every_program_here_is_its_tree_and_reads_with_no_error` | every `.idl` of the repository, IdyllBoot/ and its vendor/ included, is its tree, with no errors and no `Error` node |
| 155 | `every_kind_there_is_is_in_docs_editor` | |
| 213 | `a_file_that_does_not_read_is_still_all_there` | the `BROKEN` corners |
| 236 | `a_negative_number_is_a_number` | |
| 260 | `what_is_wrong_is_said_and_the_rest_is_read` | |
| 287 | `a_program_cut_about_anywhere_is_still_all_there` | random cuts of `examples/` |
| 373 | `each_declaration_has_mira_s_id` | |
| 435 | `the_text_is_front_s` | |
| 475 | `the_json_is_as_docs_editor_says` | |
| 508 | `the_command_reads_a_file_alone` | |

`holds()` (`:53-99`) checks that the leaves are the file and the spans are consistent, and that Mira's text reader and a JSON reader read the same tree.

**Other users:**

- `idyll-props/tests/front.rs:52` (random text through `read_lossy`);
- the formatter (`idyllic-format/src/lib.rs:78,116`) and lint (`idyllic-lint/src/lib.rs:104`), through `tree::read`/`tree_of`;
- the LSP (`idyll-driver/src/lsp/features.rs`, several `tree::read` calls; `state.rs:324`);
- `find.rs:174`.

### The corpus for a differential

Use `boot.rs`'s `programs()` (`compiler/idyllic/tests/boot.rs:104-125`):

- `corpus()` (`support/differential.rs:33-72`): the five `.txt` corpora, TUTORIAL.md's sessions, `lib/`, `examples/`, `bench/`;
- plus `IdyllBoot/` sources, without `vendor/` and `StdSources.idl`.

What `idyll tree --json` makes of the five `.txt` corpora, measured with the built driver:

| corpus | accepted (`errors: []`) | refused |
| --- | ---: | ---: |
| handwritten | 289 | 21 |
| families | 358 | 0 |
| idioms | 99 | 0 |
| exhaustive | 63 | 537 |
| tutorial | 45 | 2 |
| **total** | **854** | **560** |

- All 191 `.idl` files of `lib/`, `examples/`, `bench/` and `IdyllBoot/src` are accepted (the tree.rs test requires it).
- **Not one accepted program uses a `with` equation (`WithRhs`), a macro call or a pattern-macro declaration.** That part of the grammar is untested by this corpus. PR C should add tree corners: the `BROKEN` and `NEGATIVE` sources of `tests/tree.rs`, docs/VIEWS.md's `with` examples, and macro calls. Macro calls can only be added once B4 is fixed.

---

## 2. Idyll's grammar as a Lingua `syntax!`

The full draft, which Lingua's checks accept, is `lingua-tree-proto/TreeGrammar/src/Grammar.idl` (127 rules).

It is front/'s `IdyllBoot/port/front/src/Syntax.mw` (l.33-260), updated to tree.rs:

- **added:** `CocaseE`, `Codata`, `WithRhs`/`WithClause`/`Ellipsis`/`WithPat`, `MacroCall`, `MacroDecl`, `UseAttr`, `CtorAttr`, attribute literals and qualified names, `@cfg` lines on fields and operations;
- **changed:** `Clause` parameters in parentheses, and `Lam`'s `"backslash"` (see L1).

### 2.1 Tokens: use IdyllBoot's lexer and layout, not a new Scythe lexer

`lexer TreeTok`, with a hand-written `foldTreeTok` (`TreeLex/src/Fold.idl`):

1. `Lex.lex` gives the tokens before layout, with `Newline`s.
2. `Layout.layout` gives the laid-out tokens, with the virtual tokens.
3. `negatives` merges `-1` into one token.
4. **Trivia is computed from the gaps between the lexed tokens.** This is tree.rs's `trivia_of` (`Fold.idl` `spaced`/`gap`/`triviaFrom`).
5. Each virtual token is placed as tree.rs's `lexemes` places it (`placedFrom`), and the tokens are merged with the trivia (`merged`).
6. Each token gets its grammar kind (`kindsFrom`), and `f` is called in order.

Lingua's generated `lexemes` (`Gen.idl:1008`) turns any gap into `Unknown` trivia. Our fold covers every byte, so that never happens.

**Why not a trivia-keeping Scythe lexer?** `IdyllBoot/lex/Token.scythe` skips space (`@skip("[ \t\x05\x0b]+")`) and comments (`@skip Comment`). A trivia mode would still need the layout pass on top, and the virtual-token placement is a property of the tree, not of the lexer. Reading trivia off the gaps reuses IdyllBoot's lexer and layout, which are held to Rust's (`tokens`/`kinds` differentials), and needs no new lexer.

**Effects.** Lingua's `parseIdyll : String -> …` is pure: the fold runs under `Lexes` only. IdyllBoot's `Lex`/`Layout`/`negatives` are `! Div`. The prototype copied them with every `! Div` signature replaced by `@terminating`; that is a mechanical change of 45 signatures and leaves their output unchanged. The alternative is `parseIdyllTokens` with precomputed tokens. It puts a synthetic space between every two tokens into the tree's text (DESIGN.md §3 "Parsing tokens"), which the writer would then have to skip, so it is worse.

**Printed names do not come from Lingua's kinds.** The JSON writer walks the Lingua tree. The *n*-th non-trivia leaf is the *n*-th laid-out token, and its name is `token_name(kind, text)` of IdyllBoot's token. So the fold may re-kind tokens freely, for example `"raw"`, `"rec_upper"` or `"use_at"`, and the output does not change. Node names come from `displayIdyll`, through a seven-entry map of private rule names: `DataKind→Kind`, `ItemLine→Line`, `MacroUse→MacroCall`, `CfgLine`/`CtorAttrLine→AttrLine`, `ClauseOpName→OpName`, `ClauseParen→Paren` (`TreeMain/src/Main.idl:17-25`).

### 2.2 Trivia

`trivia { Whitespace, Comment }`. The virtual tokens are *not* Lingua trivia. They are real tokens the grammar reads (`"vlbrace"`, `"vsemi"`, `"vrbrace"`), printed with `trivia:true`, as tree.rs does. Lingua's placement rule is tree.rs's rule. The 854 + 175 identical trees confirm it, including trailing comments around `VSemi` and blank lines between items.

### 2.3 Precedence

**There is no precedence table.** tree.rs reads `Chain = App Link*` flat (`tree.rs:1361-1373`), as front/'s grammar did, so there is no left recursion and no Pratt loop. `App = Atom Atom*` is a plain loop, not Lingua's juxtaposition-as-postfix.

### 2.4 What does not fit LL(k ≤ 4) without backtracking, and how the fold does it

Lingua's checker reported **two genuine conflicts** in a straight port:

1. `MacroCall` and `Line` can both begin `item_mac ! ( raw`. tree.rs uses `call_is_item`, an unbounded scan to the closing bracket.
2. `Name` and `RecordLit` can both begin `upper { } where`. This is a real ambiguity: `with T {} where`, a `with` block with no entries, against the record `T {}`. tree.rs settles it with a 3-token test that always prefers `RecordLit`.

A third problem came from Lingua's generator, not its checker (L2): a rule that is an alternative of two enums. `Line` was in `ItemBody` and `LineEntry`, and `OpName` and `Paren` were in `Atom` and `ClauseArg`. Each is now written twice under a private name.

After those changes the grammar checks, with no `lookahead` section.

The rest are tree.rs's own unbounded or contextual tests, done in the fold (`kindsFrom`). This is the `context` section that `syntax!` lacks (Lingua `DESIGN.md:72,126`). The fold is more powerful than `context`: it sees the whole token list and the trivia.

| tree.rs | where | fold kind |
| --- | --- | --- |
| `at_soft(Record) && nth_upper(1)`, item head | `item`, `:630-652` | `record_kw` |
| `trait` + (Upper or `wanting_at`: `(` … `where` before `=`) | `:655-663` | `trait_kw` |
| `instance` + Upper / Lower / wanting | `:651`, `:1101-1115` | `instance_kw`, `instance_named_kw` |
| `infixl`/`infixr`/`infix` + Int | `:1187-1190` | `infixl_kw`… |
| `macro name where {` | `:722-746` | `macro_kw`; body `raw` to the matching virtual close |
| name touching `!` + bracket; `call_is_item` at an item head | `:666-718` | `item_mac` / `mac`; body `raw`; close `mac_close` |
| `@pub` of a `use`, perhaps on the line above, no comment between (`at_pub_use`) | `:1004-1013` | `use_at` |
| a constructor attribute alone on its line (`attr_alone`) | `:998-1002` | `alone_at` |
| `@cfg` (fixed text) before a field or an operation (`at_cfg`) | `:820-831` | `cfg_at` |
| `Upper {}` is a record (`atom`) | `:1414-1420` | `rec_upper` |
| `...` (fixed text) starting a `with` equation | `:846-856` | `ellipsis` (not in the prototype) |
| `\| p` once per enclosing `with` (`with_depth`): **not context-free** | `:846-866` | `with_bar` (not in the prototype) |

Notes:

- **"Item head".** tree.rs tests soft keywords only where an *item* begins. The fold keeps a stack of blocks: the file's, and `module M where`'s, hold items. An item head is the token after such a block's open or `;`, and again after each attribute.
- **`with` equations.** tree.rs reads exactly `with_depth` patterns `| p` before the guards, and `with_depth` is not reset inside `let`/`where` blocks under a `with`. No CFG counts this, and `Guard = "|" Term "="` against `WithPat = "|" Chain` needs unbounded lookahead to see the `=`. The fold has to find the blocks opened by a `with` of an equation, as opposed to a `handle … with`, and kind the first *depth* bars of each entry, at bracket depth 0, as `with_bar`. The prototype leaves it out because no accepted program uses it (§1). It is the riskiest fold rule. Test it with corners.
- **`rec_upper`.** It is applied everywhere, as tree.rs's atom test is. Non-atom upper positions (`PlainCtor`, data and module names) should also accept `"rec_upper"`, for a constructor written `A {}`. This is an untested edge.
- **Greedy `?`/`*`** settle the remaining overlaps as tree.rs's loops do, with no error:
  - `AsTail` against `AutoA` after a name;
  - `InstanceName` against an annotated head;
  - `Atom*` against an explicit `{` after `with e`;
  - `Link*` against a section's trailing operator, which takes LL(2).

**Fixed-text tokens.** The vendored `syntax!` cannot say `"..."`, `"cfg"`, `"record"`… (`DESIGN.md:117`, "An entry that says a token's text"). The fold does it.

**Recovery.** Lingua's recovery sets and `ErrorNode`s replace tree.rs's `read_lossy`. `read_lossy` makes an `Error` node of an item's tokens up to `;`, or to a line at the items' column (`:381-457`, `skip_item` `:475-492`). This is decision 6's difference (PR E).

### 2.5 Layout

**tree.rs** does not lay out anything itself:

- It reads `idyllic_layout`'s output, with `VLBrace`/`VSemi`/`VRBrace` as ordinary tokens. Blocks are `("{" | "vlbrace") entries ("}" | "vrbrace")`.
- `lexemes` only *places* them for trivia.
- `read_lossy` puts back a `}` the layout dropped, as an `Error` token.

**Lingua** has no layout notion. The fold is the layout: it runs IdyllBoot's `Layout.layout`, which is held to Rust's by `boot_lexes_and_lays_out_as_this_compiler_does`, and places the virtual tokens. This is how front/ did it (`Layout.foldToken`, `port/front/src/Layout.mw`). The grammar's blocks are tree.rs's.

---

## 3. Prototype

### How it was built

Everything was built with the Rust driver built from `3cce3b00` (`cargo build --release --bin idyll`, 1 min 50 s, 0.9 GB):

- `TreeLex`: the copied `Token`/`Lex`/`LexMachine`/`Layout` with `@terminating`, plus `Fold.idl` (474 lines);
- `TreeGrammar`: the `syntax!` (176 lines);
- `TreeMain`: the JSON writer (191 lines).

The packages are separate so that a change to the writer does not expand the grammar again. The driver caches per package.

The run is `idyll run -- FILES` on Glade. `cmp.py` compares each file's output with the `"tree"` field of `idyll tree --json`, with `"id"`/`"role"` stripped from the Rust side.

### Results

| set | trees identical |
| --- | ---: |
| accepted corpus programs (5 `.txt` corpora) | **854 / 854** |
| repository `.idl` files, the 173 smallest (bench, examples, lib/Std, IdyllBoot ≤ 31 KB) | **173 / 173** |
| `IdyllBoot/src/Build.idl` (40 KB), `Items.idl` (56 KB) | **2 / 2** |

The 16 larger files (`Scc.idl` … `Elab.idl`, up to 356 KB) were not run, because of B3.

Two first-run bugs were in my fold, not in Lingua:

- `Std.String.indexOf`, `contains` and `startsWith` take the needle first.
- A linear `pieceAt` made the fold quadratic.

Neither was a Lingua tree difference.

### Costs

| what | time | peak RSS |
| --- | --- | --- |
| Rust: expand and check the grammar (`TreeGrammar`), `idyll build` | 3 min 40 s (four runs: 3:38–3:44) | 0.56–0.73 GB |
| Rust: the same at the default fuel | fails: "syntax! did not finish: it took more than 200000000 steps" | |
| Rust: at fuel 10⁹ | fails after ~114 s of evaluation | |
| Rust: at 3·10⁹ | succeeds | |
| Rust: Lingua's LL check alone, to its first conflict report | ~4 min per iteration | |
| Glade: 854 corpus programs, `idyll run` | 39 s | 0.22 GB |
| Glade: `Build.idl` (40 KB) | 21 s | 0.44 GB |
| Glade: `Items.idl` (56 KB) | 116 s, of which the Lingua parse 105 s and the fold ~3 s | **4.66 GB** |
| Glade: Calc grammar (TinySyntax), 29 KB / 61 KB input | 21 s / 222 s | 1.6 / 4.6 GB |
| Silo: `idyll build --release` of TreeMain | **killed at 60 min**: two `clang -O2` on `TreeMain.17.ll`/`.10.ll` (28 MB each) | |
| IdyllBoot: expanding the grammar on its machine | **not measured**: IdyllBoot was rebuilt with its `fuel` raised (16 min 49 s, sharing the machine), but another session's full boot suite then held the machine, so the run was not started | |

- **Steps.** 1–3·10⁹, against a budget of 2·10⁸. The earlier vendor report measured IdyllBoot at about 3× Rust (Calc: 426 s against 145 s), which predicts **~10–11 min** for this grammar on IdyllBoot.
- **Superlinearity (B3).** Glade's Lingua parse grows about 9× per doubling, for Lingua's own Calc grammar too. So it is Lingua's runtime (`Internal/Parser.idl`, `Build.idl`, `Buf.idl` in a `State (Parser k)`) or Glade, not this grammar. The likely cause is tables being copied on update, not updated in place.
- **The native blow-up (B2).** Both giant LLVM functions are `__instance_Prelude_PartialEq_…Grammar.Idyll_…`: 894k and 859k lines. `syntax!` derives `PartialEq` for the kinds type (`Gen.idl:804`, `@derive(Debug, PartialEq)`), here ~200 nullary constructors. The derive writes N+1 equations (`idyllic-parser/src/lib.rs:461-480`), but match compilation expands `C == C` against `_ == _` into N² leaves. TinySyntax and Calc have small kinds types, so this was not seen before.
  - **Fix in Lingua:** emit `idyllIndex : Idyll -> Int`, one N-arm match, and `instance PartialEq Idyll where a == b = idyllIndex a == idyllIndex b`.
  - **Fix in the compilers:** a tag test for nullary-constructor equality. That would have to be held equal in Rust and IdyllBoot (Cut differentials), so it is the heavier route.

---

## 4. How IdyllBoot exposes it, and how `boot.rs` holds it

### The pass

`IdyllBoot tree [--json] FILES...`: `run "tree" o files = dumpAll treeDump files` (`IdyllBoot/src/Main.idl:286`ff).

- For each file it prints `== FILE` and the `idyll-tree/1` JSON line.
- A program Rust refuses is `(unsupported refused)`, counted rather than compared, until PR E. IdyllBoot decides "refused" itself: lexer errors (`Lexed.errors`), layout errors (`St.errs`), or `Parse` failing. These are the conditions under which Rust's `errors` is non-empty, since the "stuck" message never fires on the corpus.
- The text form can come later. Rust's `{:?}` quoting needs `escape_debug`'s Unicode printable tables. JSON needs none.

### Where the code goes in IdyllBoot

- `src/EditorSyntax.idl`: the `syntax!` and the token type;
- `src/EditorFold.idl`: the fold;
- `src/EditorTree.idl`: the writer and the declarations.
- `Lex`, `Layout` and `negatives` become `@terminating` instead of `! Div`.

**Optional:** a local path package under `IdyllBoot/` for the grammar. It would let the driver's incremental cache keep the 3.7-min Rust expansion across IdyllBoot edits. But the fold must sit beside the token type the grammar names (`Gen.idl:803`), and the fold needs the lexer, so the lexer would have to move into that package too. That is not worth it in the first PR.

### The differential

`boot_trees_as_the_driver_does` in `boot.rs`:

```rust
agree_on(boot(), &["tree", "--json"], &[], &programs(), |src| {
    let t = idyll::editor::tree::read("input.idl", src);   // idyll is already a dev-dependency (build_boot)
    if t.errors.is_empty() { t.json() } else { "(unsupported refused)".into() }
}, |d| file_field_blanked(d));
```

- Each side names the file differently, so the canonical form blanks `"file":"…"`.
- The dumps are one line each, so `first_difference` falls back to its word-wise report (`differential.rs:194-207`). Splitting at `},{` gives readable diffs.

### Cost in CI

**`boot-build`** (45 min; ~10 min today) gains the grammar's expansion on Rust: **+3.7 min**, once B1 is fixed. Native compile must not blow up (B2 fixed).

**The new differential** sits in a `boot-tests.sh` part.

- Glade measured 854 small programs in 39 s with the quadratic fold. Silo's native IdyllBoot should be faster.
- **But the big IdyllBoot sources are dominated by B3:** at 9× per doubling, `Elab.idl` (356 KB) would take hours.
- With B3 fixed, so the parse is linear, the whole of `programs()` (~2.7 MB) should be minutes.
- Until then, the differential must leave out files over ~40 KB.

**The `expand` differential of IdyllBoot's own grammar** (IdyllBoot expanding its own `syntax!` the same as Rust) costs about 10–11 min of IdyllBoot time. The existing `boot_expands_macros_as_this_compiler_does` is part 3. Put this one at night (`properties.yml`), or keep a single cheaper case.

**IdyllBoot building itself.** Does any test have IdyllBoot compile IdyllBoot? No: `boot()` is built by Rust (`boot.rs:34-83`). No test does today, so self-hosting costs nothing now. When it does, add ~11 min for the expansion.

---

## 5. Plan, as PRs

Each PR is green on CI on its own.

### PR A: make big grammars buildable (Lingua and budgets; no IdyllBoot feature)

**Lingua (vendored; send the same upstream):**

1. **Kinds equality by index:**
   - `Gen.idl:804-812` writes `index<N>` and a `PartialEq` by index;
   - `Debug` stays derived, or is written from `display<N>`, which is the same N arms;
   - **test:** a TinySyntax-style test with a 200-kind grammar builds with Silo in normal time, and its `.ll` stays small.
2. **Find and fix the superlinear parse (B3):**
   - **test:** a timing-free check, such as parse-step or event-table counts, or simply that Calc on 4,000 statements finishes in the Glade test budget.
3. **L1 and L2:**
   - L1: `"\\"` in `tokens` against `"\\"` in the grammar. The grammar's token is unescaped but the table's is not, and the generator says "`'\'` is not in `tokens`". The workaround is a named token, `"backslash"`.
   - L2: a rule that is an alternative of two enums gives duplicate `idyll<Rule>`/`lingua_…_m<Rule>`/`…_tok…` bindings ("duplicate binding of idyllLine").
   - **test:** both, in `TestsMacros.idl` style.

**Budgets:**

- Make the macro step budget overridable, `IDYLL_MACRO_FUEL` beside `IDYLL_MACRO_CALLS`/`TOKENS` (`macros.rs:35,546`). Better, raise it to ~10¹⁰ for `syntax!`, in **both** compilers: `IdyllBoot/src/Macros.idl:65`; IdyllBoot reads no environment (`Macros.idl:67-69`), so it needs a constant.
- Then `boot_expands_macros_as_this_compiler_does` and the TinySyntax test hold the change.

### PR B: macro calls in `idyll tree`, Rust side (B4)

**The problem.** `idyll tree` runs `idyllic_parser::parse` on the source as written. The tree reads `MacroCall`s fine, but the parser cannot, so every file with a macro call reports `parse error: found '!'`. This is why TinySyntax is kept as `.txt` (`boot.rs:3057-3061`).

**The fix.** Have `editor::tree::read` parse what the compiler parses: with macro calls stripped or expanded as `compiler/idyllic/src/macros.rs` does. Or exclude macro-call items from the parser's check.

**Tests:**

- `tests/tree.rs`: a file with `syntax! {…}` reads with no error;
- then move TinySyntax to `.idl`, optionally.

PR B is also what lets `IdyllBoot/src/EditorSyntax.idl` exist without breaking `every_program_here_is_its_tree_and_reads_with_no_error`. The alternative, excluding the file from `every_source()`, is a workaround.

### PR C: the editor tree in IdyllBoot, accepted programs (the user's "PR 3"), the first useful IdyllBoot PR

**Contents:**

- `Lex`/`Layout`/`negatives` changed to `@terminating`;
- `EditorFold.idl`, `EditorSyntax.idl` (the prototype's, plus `with_bar`/`ellipsis`), `EditorTree.idl`, with the declarations ported from `editor/tree.rs:470-712`;
- `IdyllBoot tree --json`.

**Tests:**

- `boot_trees_as_the_driver_does` over `programs()`;
- tree corners: `tests/tree.rs`'s `NEGATIVE`, `with` views, macro calls, records, attributes, `@pub use` over a line, `trait (…) =>`.
- **Expected result:** every accepted program equal, refused ones counted. Per the prototype: 854 corpus plus the repository files, all equal.

**CI:** +3.7 min in `boot-build`, plus the new differential in a part.

**Split, if PR C is too big:**

- **C1:** the tree with `"declarations":[]` and no ids, with the canonical form dropping them on the Rust side. This departs for a while from "byte for byte".
- **C2:** declarations and ids; the canonical form is then only the file name.

### PR D: the text form

`IdyllBoot tree` (no `--json`), held to `Tree::text`. Needs a port of Rust's `escape_debug` printable check.

### PR E: decision 6, Rust side

1. Change `tree.rs`'s `read_lossy` to Lingua's recovery and error nodes.
   - Build "Lingua's tree" first: run the IdyllBoot pass on refused programs and diff against Rust, case by case, so that Rust copies Lingua's sets.
2. Bump to `idyll-tree/2` (tell Mira). Keep `docs/EDITOR.md` in step.
3. Then compare refused programs too.

**Open question:** whose *messages* fill `"errors"` on refused programs?

- Today they are Rust's lexer, layout and parser diagnostics, and IdyllBoot's `Parse` prints only `(error)`.
- Either IdyllBoot gains chumsky-identical messages, or `/2` takes Lingua's `parseIdyll` errors.

### Later

- `format!` held to `idyll fmt` over the same tree (front/'s `Syntax.mw:263-331` is a start);
- the LSP over `database!`/`lsp!`.

---

## 6. Blockers and risks

1. **B1:** the macro budget. Mechanical, in both compilers in step.
2. **B2:** quadratic `PartialEq` of the kinds type. A native build of anything using a large `syntax!` does not finish. **It blocks PR C entirely.**
3. **B3:** Lingua's parse is superlinear on Glade. It may be the same on Silo, which was not measured because of B2. It blocks holding IdyllBoot's big sources, and makes the differential slow.
4. **B4:** `idyll tree` and the test of every repository file reject macro calls.
5. **`with` equations** need the one fold rule that is not local (`with_bar`), and the corpus has no accepted program with one.
6. **Expansion time.**
   - Rust: 3.7 min per IdyllBoot build in CI, and every local IdyllBoot rebuild re-expands, since the grammar lives in IdyllBoot's package.
   - IdyllBoot: ~10–11 min per expansion.
7. **Lingua's tree on refused programs.** The fold keeps its context rules. If the fold kinds a broken item differently, for example `record` not followed by an upper, Lingua's recovery may still differ from what PR E writes into `tree.rs`. Decide PR E from the IdyllBoot pass's output, not from theory.

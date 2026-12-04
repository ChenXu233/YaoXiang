# Frontend Paradigms: Lexing and Parsing

> **Companion design document.** This article is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, tiering of acceptance criteria, and implementation-phase order are covered in the main
> RFC-039 text; see the [index for this directory](index.md) for the positioning of each companion
> document.

## Positioning and Scope

This article covers the L2 frontend—**lexing (`src/frontend/core/lexer/`) and parsing
(`src/frontend/core/parser/`)**.

**Problem to solve**: reduce the change surface of “adding a binary operator” from the current **6–7
locations within L2 + 17 downstream production files** (of which the compiler enforces approximately
8–9, while the rest require manual synchronization) to **1–2 declarations + 7–8 automatically
generated locations**.

This article implements the pain point identified in the first “binary operator” row of RFC-039’s
functional routing table A. Its refactoring category is **C5 frontend paradigm change**, as defined
in [07-equivalence-oracle.md](07-equivalence-oracle.md) (criteria: identical AST snapshots +
identical diagnostics + identical behavior, with all three applied), together with **C6 pure
deletion** (no equivalence criteria are required; only confirmation that there are no references).
The C6 items are prerequisites for C5: delete 96 lines of dead code, eliminate three bare magic
numbers, and restore 629 lines of lexical tests that have never run.

**Scope boundary**: the disposition of `ast::Type` (26 variants) and the convergence of the three
parallel type representations belongs to [03-type-unification.md](03-type-unification.md). This
article does not address that disposition again; it only declares the interface boundary in the
“Detailed Design” section.

### Why This Is Worth Doing

“Adding an operator” is the most expensive kind of frontend change. This tax has **three
pathological characteristics**:

**First, the cost does not decrease with experience.** Someone who has added ten operators will not
have one fewer location to change than someone who has added one, because there is no inferable
relationship among these locations. There is no relationship between the `(6,7)` in `led.rs:40` and
the `12` in `nud.rs:1041`, yet they must agree with each other or expression parsing will fail.

**Second, the consequences of a missed update fall into two categories, and the compiler cannot
catch the worse category.** See the layered table in “The Change Surface of Adding an Operator”: an
omitted arm in an exhaustive `match` will be caught by the compiler, whereas **a missed update
across enums will never be caught by the compiler**.

**Third, this tax is invisible in the ledger.** Nearly every commit shown by
`git log --oneline -- src/frontend/core/parser/pratt/led.rs` touches 3–4 files simultaneously, but
no tool can identify “which location this commit missed.”

### Correct Patterns Already Present in This Repository

The project already has two **correct solutions to the same class of problem**, both of which can be
reused directly:

- **Error codes**: `build.rs:19-55` uses `tools/code-tables` to **parse the registry at build
  time**, validate uniqueness, and compare each entry against RFC-013’s Markdown code table. **Any
  mismatch directly triggers `panic!` and rejects the build.** The cost of adding an error code is
  therefore a constant 1 location + documentation.
- **Standard library interfaces**: byte-for-byte comparison in `gen_interfaces.rs` and marked-range
  drift detection in `gen_docs.rs` (the last row of RFC-039 routing table B).

The common point of these two mechanisms is that they **turn “changes that must be kept in sync”
from something remembered by people into executable assertions**. The entire goal of this article
can be reduced to one sentence: turn the correspondence among the operator table, lexical rule
table, and AST variant table into executable assertions.

### Why “Deleting Only Dead Code” Is Not Enough

Dead code does exist (`precedence.rs`: 96 lines, the empty `skip_old_function_syntax` function, and
629 lines of orphan tests), but deleting it will not reduce the number of locations involved in
“adding an operator changes more than ten places” by even one. Dead code is **legacy debt**, while
the cross-file change surface is **structural cost**. The two must be handled separately; their
disposition is described in “Key Decisions and Rationale.”

## Current State

Everything below is a **verified fact**, with a file path and line number for each item. See
“Verification Record” for the verification method and itemized results.

### Lexer Layer: Copy-and-Paste Evidence in `literals.rs`

`src/frontend/core/lexer/literals.rs` contains **1,568 lines** in total. This size does not come
from complexity; it comes from three forms of structural duplication.

**Duplication 1: the four radix scanners are almost identical line for line.**

| Scanner               | Line range            | Number of lines |
| --------------------- | --------------------- | --------------- |
| `scan_hex_number`     | `literals.rs:77-161`  | 85              |
| `scan_octal_number`   | `literals.rs:164-247` | 84              |
| `scan_binary_number`  | `literals.rs:250-333` | 84              |
| `scan_decimal_number` | `literals.rs:336-516` | 181             |

The first three are each about 84 lines and have exactly the same structure: accumulate digit →
`has_digits` check → `overflow` flag → `checked_mul(base)` → `checked_add` → `try_into` → report an
error. **The only differences are the base constant and the digit-extraction expression.** In the
three 84-line copies, **approximately 250 lines are pure redundancy** (`scan_decimal_number` is
listed separately because it must additionally handle decimal points and exponents and therefore
cannot be merged).

Evidence sample—the overflow path in `scan_hex_number` (`literals.rs:134-141`):

```rust
if overflow {
    lexer.error = Some(crate::frontend::core::lexer::LexError::InvalidNumber(
        value,
        point(lexer),
    ));

    return Some(lexer.make_token(TokenKind::Error("Hex number too large".to_string())));
}
```

`scan_octal_number:220-227` and `scan_binary_number:306-313` are the same code with a different base
and message text.

**Duplication 2: escape decoding is implemented three times.**

| Implementation                   | Location                       | Length                                       |
| -------------------------------- | ------------------------------ | -------------------------------------------- |
| The `\\` branch of `scan_string` | `literals.rs:694-827`          | 134 lines                                    |
| The `\\` branch of `scan_char`   | `literals.rs:1015-1141`        | 127 lines                                    |
| `push_fstring_escape`            | Starting at `literals.rs:1374` | Already extracted into a standalone function |

The first two are near-line-for-line copies of 127–134 lines each (the same push for
`'n'/'t'/'r'/'\\'/'"'/'\''/'0'`, the same `\x` / `\u{...}` logic, and the same `c =>` error
fallback), meaning **approximately 250 lines were written twice**.

One point deserves separate mention: **the f-string version has already been extracted into a
standalone function** (`push_fstring_escape:1374`). This shows that **someone already recognized the
duplication and fixed it locally, but did not go back and converge the other two implementations**.
This is more noteworthy than “none of the three implementations recognized the duplication”: it
proves that the problem is solvable and that what is missing is an enforcement mechanism.

**Duplication 3: two multiline string scanners.** `scan_multi_line_string:869` and
`scan_fstring_multi_line:1497` are two implementations of the same kind.

**Anomalous formatting residue.** The two locations at `literals.rs:777-787` and `1098-1108` each
span 11 lines and have a form in which **three consecutive blank lines are inserted between every
field of a struct literal**. This is residue from an automated rewrite. Other locations in the same
function (`1111-1115`) have only a single blank line between fields, indicating that formatting was
interrupted.

> This residue is harmless in itself, but it is a **diagnostic signal**: the same code was rewritten
> twice by different tools, meaning that someone once made a local patch here without reconciling
> the surrounding context.

**Conclusion**: approximately 500 lines in `literals.rs` (250 lines of redundant radix scanning +
250 lines of duplicated escape handling) are **mechanical duplication**, not complexity.

**f-string interpolation triggers nested compilation.** This is **repeated compilation at runtime**,
not duplicate implementation, so it cannot be solved by merging functions.

`src/frontend/core/parser/pratt/nud.rs:441-446`:

```rust
let tokens_result = crate::frontend::core::lexer::tokenize(expr_str_trimmed);
match tokens_result {
    Ok(tokens) => {
        let mut parser = crate::frontend::core::parser::ParserState::new(&tokens);
        if let Some(expr) =
            parser.parse_expression(crate::frontend::core::parser::pratt::BP_LOWEST)
```

**At runtime, the parser layer runs a complete `tokenize()` separately for every f-string
interpolation and creates a new `ParserState`.**

Consequences: an f-string containing N interpolations **triggers N+1 complete lexical analyses** (N
interpolations + 1 outer string). At the same time, each interpolation is an **independent parsing
context**, and therefore:

- diagnostic spans inside an interpolation are relative to the interpolation text, so remapping them
  to source locations requires additional work;
- an interpolation cannot access any outer parser state (there is currently no need for this, but
  the structure forecloses future possibilities, such as referencing an outer implicit variable from
  within an interpolation);
- the locations at which lexical and syntax errors are produced are split across two stages.

This is a **defect in both performance and structure**, and it must be addressed (see “Target Design
· Lexing”).

### Parser Layer: Two BP Ladders, Bare Magic Numbers, and a Handwritten Dispatch Table

#### The Two Ladders Are Not “One Live and One Dead”; They Are Interwoven

`src/frontend/core/parser/pratt/precedence.rs` contains **two binding-power ladders**, whose
numbering overlaps extensively.

**The first ladder (`precedence.rs:6-17`)**: `BP_LOWEST=0` / `BP_ASSIGN=1` / `BP_LOGICAL_OR=2` /
`BP_LOGICAL_AND=3` / `BP_EQUALITY=4` / `BP_COMPARISON=5` / `BP_TERM=6` / `BP_FACTOR=7` /
`BP_UNARY=8` / `BP_CAST=8` / `BP_CALL=9` / `BP_HIGHEST=10`.

**The second ladder (`precedence.rs:22-31`)**: `BP_RANGE=7` / `BP_OR=1` / `BP_AND=2` / `BP_EQ=3` /
`BP_CMP=4` / `BP_BIT=5` / `BP_SHIFT=6` / `BP_ADD=7` / `BP_MUL=8`.

**Measured conclusion: both ladders survive in production code and are already interwoven inside
`infix_info`.**

- `infix_info` (`led.rs:30-88`) references **five constants from the first ladder**: `BP_ASSIGN`
  (`:33`), `BP_CALL` (`:75` / `:77` / `:79` / `:83`), and `BP_CAST` (`:81`);
- it references **eight constants from the second ladder**: `BP_OR` (`:42`), `BP_AND` (`:44`),
  `BP_EQ` (`:47`), `BP_SHIFT` (`:51` / `:54`), `BP_BIT` (`:58`), `BP_CMP` (`:62` / `:65`), `BP_ADD`
  (`:68`), and `BP_MUL` (`:72`);
- **the only dead member of the second ladder is `BP_RANGE`**—`..` uses the bare literal `(6, 7)` at
  `led.rs:40` instead of `BP_RANGE`; in production code, `BP_RANGE` appears only in the comment at
  `led.rs:157-159`.

The survival status of the first ladder’s 12 constants (`grep` results across the entire repository)
is as follows:

| Status              | Constant                                                                     | Production reference sites                                                                                                                                                                                  |
| ------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dead (6 total)**  | `BP_LOGICAL_OR` / `BP_LOGICAL_AND` / `BP_EQUALITY` / `BP_TERM` / `BP_FACTOR` | Zero production hits. They appear only in `precedence.rs` itself and the orphan test `precedence_inline.rs`.                                                                                                |
| Dead (comment only) | `BP_COMPARISON`                                                              | Zero production hits. It is mentioned only in the comment at `declarations.rs:742`.                                                                                                                         |
| **Live (6 total)**  | `BP_LOWEST`                                                                  | `parser/mod.rs:80`, 9 locations in `statements/control_flow.rs`, 6 locations in `statements/declarations.rs`, `pratt/led.rs:229`/`:321`/`:327`/`:415`, `pratt/nud.rs:195`/`:263`/`:446`/`:516`/`:523`, etc. |
|                     | `BP_ASSIGN`                                                                  | `led.rs:33`, `led.rs:99`, `statements/declarations.rs:18` (import), `:743` (`BP_ASSIGN + 1`)                                                                                                                |
|                     | `BP_UNARY`                                                                   | `nud.rs:32`, `:35`, `:83`, `:101`, `:223`, `:243`                                                                                                                                                           |
|                     | `BP_CALL`                                                                    | `led.rs:75`, `:77`, `:79`, `:83`                                                                                                                                                                            |
|                     | `BP_CAST`                                                                    | `led.rs:81`                                                                                                                                                                                                 |
|                     | `BP_HIGHEST`                                                                 | About 20 locations in `nud.rs:38-69` (one for each literal and keyword prefix)                                                                                                                              |

**In total: the six live constants have approximately 89 production references across 8 files.**

> This corrects an easy-to-reach but incorrect conclusion: “deleting the first ladder” is **not** a
> 12-line deletion; it is a rename and merge spanning 8 production files and 89 references. Only six
> constants in the first ladder truly have zero references (plus `BP_COMPARISON`, which survives
> only in a comment). The second ladder is also incomplete—`BP_RANGE` is dead.

**The truly unreferenced dead code is the two types**: the `Precedence` enum (`precedence.rs:35-94`,
60 lines) and the `PrecedenceContext` struct (`precedence.rs:98-133`, 36 lines), totaling **96
lines**. The verification result: these two types have zero uses in production code—every
repository-wide grep hit for `PrecedenceContext` or `Precedence::`, apart from `precedence.rs`
itself, is in `src/frontend/core/parser/pratt/tests/precedence_inline.rs`.

**One detail must be recorded in this document**: the only file referencing that dead code is
**itself an orphan**. `pratt/tests/mod.rs:4-6` declares only `mod led; mod nud; mod precedence;` and
**does not declare `precedence_inline`**.

> In other words, the 96 lines of dead code only “appear to have test coverage” because they are
> tested by a 95-line / 6-test file that has never participated in compilation (see “Dead Code and
> Test Status”). **Deleting the dead code must also handle this orphan test file**, or the build
> will fail after the deletion.

In addition, the comment at `precedence.rs:33` contradicts itself: _"Precedence rules for the Pratt
parser"_—this comment describes the zero-reference `Precedence` enum, whose ladder is not the ladder
actually used by the implementation. The enum and implementation have become disconnected.

#### Numeric Collisions

The numbering in the overlapping portions of the two ladders corresponds almost digit for digit, so
**cross-ladder collisions occur in pairs**:

| Collision                    | Value    | Use site A (first ladder)      | Use site B (second ladder)     |
| ---------------------------- | -------- | ------------------------------ | ------------------------------ |
| Assignment vs. logical OR    | `1 == 1` | `BP_ASSIGN` (`led.rs:33`)      | `BP_OR` (`led.rs:42`)          |
| Type cast vs. multiplication | `8 == 8` | `BP_CAST` (`led.rs:81`)        | `BP_MUL` (`led.rs:72`)         |
| Shift vs. term               | `6 == 6` | `BP_TERM` (dead)               | `BP_SHIFT` (`led.rs:51`/`:54`) |
| Bitwise vs. comparison       | `5 == 5` | `BP_COMPARISON` (comment only) | `BP_BIT` (`led.rs:58`)         |

**There is also one internal collision in the first ladder**: `BP_UNARY=8` and `BP_CAST=8`
(`precedence.rs:14` and `:15`)—**two different semantics within the same ladder share one value**,
and both are live (used respectively for prefix binding in `nud.rs` and casting at `led.rs:81`). The
second ladder also collides internally: `BP_RANGE=7` and `BP_ADD=7`.

**The fact that this has not yet caused a failure relies on an unwritten convention**: almost all
infix operators use `bp_right = bp_left + 1`, so the right operand accepts only operators with
**strictly higher** binding power. This actually produces **left associativity** (`a - b - c` →
`(a-b)-c`). Therefore, the only effective comparison—“compare `bp_left`”—will not fail merely
because two operators have equal binding powers. `led.rs:85` uses `(11, 1)` for `FatArrow`; its
`bp_right` is lower than its `bp_left`, making it the only explicit “right operand greedily
consumes” form (maximizing the lambda body to the right).

This is **accidentally correct**: it depends on the facts that “the `bp_left` returned by
`infix_info` is unique” and that “`parse_expression_internal:100` compares only `bp_left`.” As soon
as any location is changed to use an actual `bp_left == bp_right` test to determine associativity,
the conflicts will immediately become visible.

#### Three Bare Magic Numbers

| Magic number | Location                             | Problem                                                                                                                             |
| ------------ | ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| `(6, 7)`     | `led.rs:40` `TokenKind::DotDot`      | The literal binding-power pair has no name; moreover, it **does not use `BP_RANGE` from the same ladder**, leaving `BP_RANGE` dead. |
| `(11, 1)`    | `led.rs:85` `TokenKind::FatArrow`    | 11 **exceeds the upper bound of either ladder** (the first ladder has `BP_HIGHEST=10`).                                             |
| `12`         | `nud.rs:1041` `parse_expression(12)` | **Greater than `BP_HIGHEST=10`**; used for RFC-010b pattern probing.                                                                |

The comment at `nud.rs:896-901` explicitly explains the origin of this magic number: _"Lambda
binding power is 11, so we use 12 to stop before =>"_ and _"parse_expression(12) 会把 `ok`
停成裸 Var、`(` 成意外 token"_. In other words, **the 12 was found experimentally rather than
derived**.

#### Dispatch Is a Handwritten `match`

**Dispatch mechanism**: everything is a handwritten `match` that returns a function pointer; **there
are no macros, tables, or generators**.

- `parse_prefix` (`nud.rs:14-19`) obtains the `prefix_info()` closure;
- `parse_expression_internal` (`pratt/mod.rs:79-113`) loops over the
  `(bp_left, bp_right, parser_fn)` tuple returned by `infix_info()`;
- there are two handwritten tables: `infix_info` (`led.rs:30-88`) and `prefix_info`
  (`nud.rs:26-75`).

#### `parse_assign_after_target`: A Misleadingly Named 507-Line Universal Dispatcher

The body of `parse_assign_after_target` at `src/frontend/core/parser/statements/declarations.rs:136`
runs through `:642` (**507 lines**, in a file totaling 1,015 lines).

Despite its name, “assign after target” is in fact a **universal dispatcher for declaration forms**,
containing eight independent responsibility segments: old-syntax detection / annotation ambiguity
resolution with three levels of nested lookahead / declaration legality / semantic side effects /
type-body parsing fallback / RFC-010 lambda signature parameter reconstruction / MetaType
definitions / ordinary initialization.

The expansion has three overlapping causes.

**Cause 1: approximately 120 lines of dead language features.**

`is_old_function_syntax` (`declarations.rs:82-117`), `skip_old_function_syntax`
(`declarations.rs:120-122`), and the supporting lookahead at `:145-167`.

The precise explanation is essential: **these two functions are not unreferenced**. They are called
at `declarations.rs:719` and `:725` by `parse_identifier_stmt`. The path is “detect `identifier(`
followed by type parameters and `->` → report ‘old syntax is deprecated’ → skip → return None”.

The accurate description is therefore: **this is a still-running “reject removed syntax” gate**,
with approximately 120 lines of overhead spent scanning for balanced parentheses in every statement
beginning with `identifier(`.

Among these:

- the body of `skip_old_function_syntax` (`:120-122`) contains only the comment
  `// 旧语法已移除，此函数不再需要` and is a **pure empty function**;
- more importantly, after calling it (`:725-726`), the function directly executes `return None` and
  **does not consume any token**. In other words, this “skip” **actually skips nothing**—the
  subsequent token remains in the stream and can only be handled by the caller’s error recovery.
  This is an interface whose name does not match its behavior.

**Cause 2: lookahead logic has not been abstracted.** “Skip balanced parentheses” is **handwritten
four times** in the same file:

| Location                           | Line range                |
| ---------------------------------- | ------------------------- |
| Inside `is_old_function_syntax`    | `declarations.rs:96-105`  |
| Inside `parse_assign_after_target` | `declarations.rs:147-156` |
| Same                               | `declarations.rs:191-200` |
| Same                               | `declarations.rs:224-233` |

Each implementation is about 12 lines and has the same structure: `paren_depth = 1` →
`while paren_depth > 0 && !at_end()` → increment on `LParen`, decrement on `RParen` → `bump()`.
**None of the four copies shares any code.**

**Cause 3: type-layer logic has leaked into the parser.** See RFC-039 routing table C:
`declarations.rs:27-80` calls the type-layer functions `is_type_param_annotation` and
`name_used_as_type`; `declarations.rs:498-509` hard-codes the string `"Terminates"` and calls
`typecheck::operator_interfaces::spec()`. **This belongs to 03-type-unification.md /
02-stage-contract.md. This article does not address it again; it only marks the boundary in the
“Detailed Design” section.**

#### Complete AST Enum Inventory

`src/frontend/core/parser/ast.rs`:

| Enum       | Location         | Number of variants     |
| ---------- | ---------------- | ---------------------- |
| `Expr`     | `ast.rs:16-163`  | 22 (including `Error`) |
| `BinOp`    | `ast.rs:191-213` | 20                     |
| `UnOp`     | `ast.rs:217-223` | 4                      |
| `StmtKind` | `ast.rs:234`     | 9 (including `Error`)  |
| `Type`     | `ast.rs:427-541` | 26                     |
| `Pattern`  | `ast.rs:794-814` | 8                      |

`Expr::Error` has been verified to exist (its span is handled at `pratt/mod.rs:72` and
`ast.rs:1048`); `StmtKind::Error` is constructed at `parser/mod.rs:50`. **These two error
placeholders are the foundation of the backward-compatible design and must be retained** (see
“Detailed Design · Backward Compatibility”).

### The Change Surface of Adding an Operator

**The downstream change surface is much larger than expected.** `BinOp::` has **534 hits across 47
files** in the repository, including **17 production files**. More importantly, these files consume
**two unrelated `BinOp` enums**:

| Enum                | Definition                | Number of variants                         | Production consumers (parentheses show the number of `BinOp::` hits in that file)                                                                                                                                                        |
| ------------------- | ------------------------- | ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ast::BinOp`        | `parser/ast.rs:191-213`   | 20                                         | `led.rs`(22) `nud.rs`(1) `checker.rs`(8) `inference/expressions.rs`(25) `inference/statements.rs`(5) `operator_interfaces.rs`(5) `ir_gen.rs`(23) `formatter/handlers/expr.rs`(25) `lsp/handlers/inlay_hint.rs`(4) `spawn/analysis.rs`(3) |
| `const_data::BinOp` | `types/const_data.rs:234` | Verified to exist (`Ne` rather than `Neq`) | `const_data.rs`(36) `const_eval.rs`(64) `evaluator.rs`(13) `ownership.rs`(13) `termination.rs`(16) `proof/smt/translate.rs`(13) `proof/dep_graph.rs`(2)                                                                                  |

Verified: `src/backends/` has **zero hits** for either `BinOp` or `ast::`—the interpreter consumes
IR / bytecode and never sees the AST. Therefore, all 17 production files are on the L2 → L3 path.

**There is no `From`/`TryFrom` between the two enums**—repository-wide greps for
`impl From<...BinOp`, `-> BinOp`, and `BinOp as` find no conversion implementation. The cost is that
**every file that touches both must alias them at the import site**: `const_eval.rs:19`
(`BinOp as AstBinOp`), `ir_gen.rs:2317` (`use ast::BinOp as B`), and `CEBinOp` / `ConstBinOp` in
test files.

> **This is the most important finding in this document.** When `ast::BinOp` gains a variant, **the
> compiler cannot remind you to update `const_data::BinOp`**, because they are independent types and
> each can compile independently. The consequence of a missed update is that the constant-folding
> path does not understand the new operator, while the type-checking and IR-generation paths
> do—**the same operator behaves differently in two subsystems, with no diagnostic whatsoever**.
>
> This is an order of magnitude more serious than “missing one `match` arm.” The latter is caught by
> exhaustive matching; the former cannot be caught.

**“Whether a missed update goes undetected” requires precise distinctions**:

| Type of missed update                                       | Detected by the compiler? | Verified evidence                                                                                                                                                                |
| ----------------------------------------------------------- | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Missing arm in an exhaustive `match`                        | **Yes**                   | `impl Display for BinOp` at `const_data.rs:291-317` is an 18-arm exhaustive match with no `_` fallback.                                                                          |
| Missing item in a `matches!` macro enum listing             | **No**                    | The `is_arith` / `is_comparison` / `is_logical` / `is_bitwise` functions at `const_data.rs:263-288` all use partial `matches!` lists; adding a variant silently returns `false`. |
| Missing arm in a `match` with a `_` fallback                | **No**                    | The `_ => {}` at `ownership.rs:687` silently ignores a new variant.                                                                                                              |
| **Missed update across `ast::BinOp` / `const_data::BinOp`** | **Never**                 | The two have no conversion and no common parent type, so the compiler has no way to relate them.                                                                                 |

The precise statement is therefore not “11 missed locations go unnoticed,” but: **the compiler
covers exhaustive matches; the truly silent cases are `matches!` macros, `_` fallbacks, and updates
that cross enum boundaries.**

### Dead Code and Test Status

This is the item in this document that **most urgently requires action**.

#### Dead Code

- `precedence.rs:35-94` `Precedence` enum (60 lines) and `precedence.rs:98-133` `PrecedenceContext`
  struct (36 lines): zero production uses; the only external referrer is the orphan file
  `pratt/tests/precedence_inline.rs` (95 lines / 6 tests), which is not declared by
  `pratt/tests/mod.rs:4-6`.
- `skip_old_function_syntax` (`declarations.rs:120-122`): an empty function; its call site at `:725`
  is followed directly by `return None`, and it consumes no token.
- `BP_RANGE` (`precedence.rs:22`): zero production uses (it survives only in the comment at
  `led.rs:157-159`).

#### Only One Test File Is Running in the Lexer Layer

**The only test declaration in `lexer/mod.rs:104-106` is:**

```rust
#[cfg(test)]
#[path = "tests/fstring.rs"]
mod fstring_tests;
```

A `grep 'mod tests'` across the entire `src/frontend/core/lexer/` directory matches only this
location. **`lexer/` has never declared `mod tests;`.**

The entire `src/frontend/core/lexer/tests/` subtree has therefore **never participated in
compilation**. The directory contains **14 files** in total (including `mod.rs`):

| File                                                                              | Number of lines | Status                                      |
| --------------------------------------------------------------------------------- | --------------- | ------------------------------------------- |
| `mod.rs`                                                                          | 38              | Exists; declares 11 submodules              |
| `literals.rs`                                                                     | 222             | Real tests, **orphaned**                    |
| `rfc010_lexer.rs`                                                                 | 167             | Real tests, **orphaned**                    |
| `fstring.rs`                                                                      | 90              | Real tests, **connected through `#[path]`** |
| `lexer_mod.rs`                                                                    | 89              | Real tests, **doubly orphaned**             |
| `rfc004_lexer.rs`                                                                 | 81              | Real tests, **orphaned**                    |
| `symbols.rs`                                                                      | 70              | Real tests, **doubly orphaned**             |
| `basic.rs` `comments.rs` `delimiters.rs` `errors.rs` `keywords.rs` `operators.rs` | 1–3 lines each  | 7 stubs                                     |
| `debug_lexer.rs`                                                                  | 1               | Stub                                        |

**Real tests that have never run: 629 lines / 5 files** (222+167+89+81+70). Only the f-string file
is actually running in the lexer layer.

**A wiring trap that must be made explicit: `tests/mod.rs` exists, but it is not fully connected
itself.**

`lexer/tests/mod.rs:15-25` declares 11 submodules (`basic` / `literals` / `operators` / `delimiters`
/ `keywords` / `comments` / `errors` / `rfc004_lexer` / `rfc010_lexer` / `debug_lexer` / `fstring`),
and `:28-38` then `pub use`s all of them for “backward-compatible re-export.”

**However, it does not declare `lexer_mod` or `symbols`.** Therefore:

> **Adding only one line, `mod tests;`, is not enough.** Restoring `lexer/tests/` requires **two
> changes**: add `mod tests;` to `lexer/mod.rs`, **and** add `mod lexer_mod;` and `mod symbols;` to
> `tests/mod.rs`. Otherwise, those 159 lines still do not run.

**The trap of the 7 stubs**: statements such as `pub use basic::*;` at `tests/mod.rs:28-38` **do not
produce any compilation error or warning when they refer to a module with zero assertions**. After
adding `mod tests;`, CI will report that “all tests passed,” even though the `basic` / `comments` /
`delimiters` / `errors` / `keywords` / `operators` / `debug_lexer` modules contain **not a single
assertion**. **This creates the false impression that the lexer layer is covered, which is more
dangerous than leaving it disconnected.**

**The highest-risk uncovered paths** (which will be exposed immediately once connected):

| Path                                                                                    | Location                                                                          | Risk                                |
| --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ----------------------------------- |
| Overflow paths of the four radix scanners                                               | `literals.rs:134-141` / `220-227` / `306-313` + the corresponding decimal section | Integer overflow is a silent error. |
| The “continue consuming without reporting an error” branch after `checked_mul` overflow | 4 isomorphic locations                                                            | May misalign the token stream.      |
| The **entire** `scan_leading_dot` function                                              | `literals.rs:519-635` (117 lines)                                                 | Zero coverage.                      |
| Invalid `\x` / `\u` escape paths                                                        | `literals.rs:730-749` / `1051-1070`                                               | Error paths are difficult to test.  |

**Wiring on the parser side is correct**: `parser/mod.rs:8-9`, `pratt/mod.rs:8-9`, and
`statements/mod.rs:11-12` all correctly declare `mod tests;`. `pratt/tests/mod.rs:4-6` declares
`led` (335 lines), `nud` (269 lines), and `precedence` (13 lines).

**However, the quality of parser-side coverage has the same problem**:

- The only assertion in `pratt/tests/precedence.rs` (**13 lines**) is
  `assert!(bp_lowest < bp_highest)`, which is **almost a no-op**—it cannot detect any of the four
  cross-ladder collisions listed above.
- `pratt/tests/precedence_inline.rs` (**95 lines / 6 tests**) is not declared by
  `pratt/tests/mod.rs` and **has never run**—and all of it tests **the zero-reference `Precedence`
  enum + `PrecedenceContext`**.
- **The two ladders actually in use** (`BP_OR`…`BP_MUL` and
  `BP_LOWEST`/`BP_ASSIGN`/`BP_UNARY`/`BP_CALL`/`BP_CAST`/`BP_HIGHEST`) **have no direct unit
  tests**.

## Target Design

### Lexing: Declarativeization

#### Evaluation of Three Options

| Option                                                   | Cost of adding a token         | Can eliminate the lexer layer’s three forms of duplication | Can solve f-string nested compilation             | Introduced dependency                                                          |
| -------------------------------------------------------- | ------------------------------ | ---------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------ |
| **A. Generate a DFA with `logos`**                       | 1 location (token declaration) | **Yes** (one copy each for escape handling and numbers)    | No (interpolation must still be handled manually) | Adds `logos`                                                                   |
| **B. Handwrite a DFA with `regex`**                      | 1–2 locations                  | Partially                                                  | No                                                | Adds `regex` (whether it is already a transitive dependency is **unverified**) |
| **C. Retain handwritten code and enforce deduplication** | 1 location                     | **Yes** (common functions are extracted manually)          | **Yes** (requires an explicit design)             | None                                                                           |

**Recommendation: adopt C as the baseline, A as a conditional alternative, and reject B.**

Rationale:

1. **C can eliminate all approximately 500 lines of duplication in the lexer layer with no new
   dependencies**, entirely within a controllable scope. The three implementations of escape
   decoding—`scan_string` / `scan_char` / `push_fstring_escape`—are merged into a **single**
   `decode_escape(lexer, &mut String, EscapeMode)`, and the four radix scanners are merged into a
   **single** `scan_radix_number(lexer, Radix, String)`. This is a purely mechanical refactor,
   judged by C5’s “identical AST snapshots + identical diagnostics” criteria.
2. **A (`logos`) offers genuine capabilities**—it can converge escape decoding and number scanning
   to one implementation each. **However, it does not solve f-string nested compilation**, which is
   the lexer layer’s most important defect. Introducing a new dependency also changes the error type
   of `Literals` (the `InvalidEscape` / `InvalidNumber` variants of `LexError` must be remapped),
   which would **directly violate C5’s “identical diagnostics” criterion** unless an additional
   adapter layer is written—and that would introduce yet another manually synchronized location.
3. **B (handwriting a DFA with `regex`) is rejected**: it requires a handwritten state machine, with
   workload comparable to A but far less controllability. If choosing between A and B, the logical
   choice must be A; because this article prioritizes C, there is no reason to choose B.

> **Design judgment (not a verified fact)**: A may be the better long-term shape (a declarative
> token table is itself a mechanism that enforces “change it in one place”). However, its migration
> cost conflicts with the “identical diagnostics” criterion, so it is unsuitable for this C5 change.
> If A is adopted later, it should be a separate proposal, using the test-restoration results in
> this article as a safety net.

#### f-String Nested Compilation Must Be Handled Explicitly

Regardless of whether A or C is chosen, nested compilation must be solved. **Recommendation:
eliminate the runtime nested `tokenize()` and produce the result in a single pass during lexing.**

Concretely: when `scan_string` encounters the `f"` prefix, it should **within the same lexical
scan** record interpolation content as `FStringSegment::RawText(String)` and **not** recursively
call `tokenize()`. The actual tokenization and parsing of interpolations should be deferred until
the parser first needs the f-string node, at which point it should:

- perform the work **in one pass** (for N interpolations, tokenize the interpolation segments once
  and cache the result as `Vec<Vec<Token>>`), reducing N+1 passes to 1;
- **determine span mapping during the lexical phase** (recording the absolute offset of every
  interpolation in the source file), rather than depending on the relative semantics of `Point`.

This change is **independent of the paradigm choice** and should be performed even if A is not
adopted.

### Parsing: An Unambiguous Language Surface + a Single Declarative Precedence Table

**Target shape**: the parser has only one Pratt parser; binding powers and operator attributes are
declared only in one declarative table; the language surface itself is unambiguous, so “adding a
binary operator” requires changing only the table, SPEC, and tests.

**Language surface (converged on 2026-11-25)**: SPEC syntax §2.8 / §2.9 / §2.10 / §3.1 / §3.2.1
agrees with the implementation:

- match branch arrows are `->` (`=>` belongs only to lambda), and branches are separated by a
  newline or `,`;
- statements are separated by a newline or `;`; adjacent statements without a separator are a syntax
  error (E0012);
- destructuring is written only as `(a, b) = e`; the bare-identifier form is not syntax;
- the bare single-parameter lambda `x => e` and the parenthesized form coexist.

**Precedence table**: `pratt/precedence.rs` is the sole declaration site—`INFIX_OPS` (27 lines = 25
single-token + 2 double-token operators) and `PREFIX_OPS` (6 lines) each specify the token, left and
right binding powers, `ast::BinOp`, and parsing strategy (`Binary` / `Assign` / `Shift` / `In` /
double-token) line by line. `nud.rs` / `led.rs` only construct and dispatch; they do not hold
operator-level binding powers. `parse_assign` also obtains the operator from the table.

**The two `BinOp` representations**: the correspondence between `ast::BinOp` and
`types::const_data::BinOp` is derived from the table’s `op` field. The only production mapping point
is `types/eval/const_eval.rs::convert_ast_binop`; on the test side,
`pratt/tests/operator_sources.rs` uses a cross-checking table to verify each operator and
exhaustively enumerate variants, preventing the two representations from drifting apart.

**Equivalence criteria**: the full C5 suite—corpus differential testing and IR snapshots are
regenerated in the same batch, and diagnostic code + span must match item by item. Existing
precedence defects (the levels of `as` and `*`, `as` target types consuming a following expression,
and the levels of `==` / `!=` relative to other comparisons) are fixed along the way under D59
A/B/C: red proofs are reproduced on the parent revision, and green-state assertions are permanently
placed in `parser/tests/associativity.rs`.

**Boundary**: do not introduce a parser generator; retain handwritten lexing. Error recovery
(`synchronize()` / `Expr::Error` / `StmtKind::Error`) is outside the scope of this change.

### Disposition of `parse_assign_after_target`

**Recommendation: split it into 8 named functions, with the original function body doing nothing but
dispatch.**

A 507-line function with 8 responsibility segments forces every local change to be located within
500 lines. The target shape after the split is:

| Extracted function             | Responsibility                                                     | Approximate line count | Ownership                                                                             |
| ------------------------------ | ------------------------------------------------------------------ | ---------------------- | ------------------------------------------------------------------------------------- |
| `probe_old_function_syntax`    | Old-syntax detection                                               | 36                     | **Deleted in this article**                                                           |
| `resolve_annotation_ambiguity` | Annotation ambiguity resolution (three levels of nested lookahead) | To be verified         | This article (substantially shortened after extracting a standalone lookahead helper) |
| `check_declaration_legality`   | Declaration legality                                               | To be verified         | This article                                                                          |
| `apply_semantic_side_effects`  | Semantic side effects                                              | To be verified         | **03-type-unification.md** (including the `"Terminates"` hard-coding at `498-509`)    |
| `parse_type_body`              | Type-body parsing fallback                                         | To be verified         | This article                                                                          |
| `rebuild_lambda_params`        | RFC-010 lambda signature parameter reconstruction                  | To be verified         | This article                                                                          |
| `parse_meta_type_def`          | MetaType definition                                                | To be verified         | This article                                                                          |
| `parse_plain_init`             | Ordinary initialization                                            | To be verified         | This article                                                                          |

Supporting change: converge the 5 occurrences of “skip balanced parentheses” (4 in
`declarations.rs` + `statements/types.rs:663`) into a single `ParserState` method,
`skip_balanced_parens()`.

**Net effect (design judgment)**: 507 lines → 8 single-responsibility functions + 1 lookahead
helper; lookahead code drops from 48 lines to about 12; after moving type-layer logic out (about 80
lines), the portion actually owned by this article is about 300 lines.

### Dead Code Cleanup (C6, No Equivalence Criteria Required)

Using C6’s definition from 07-equivalence-oracle.md (“pure deletion, no equivalence criteria
required, only confirmation that there are no references”):

| Cleanup item                                       | Location                                   | Number of lines | Prerequisite                                                                                                             |
| -------------------------------------------------- | ------------------------------------------ | --------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `Precedence` enum                                  | `precedence.rs:35-94`                      | 60              | **Must handle `pratt/tests/precedence_inline.rs` at the same time** (the sole referrer, itself an orphan)                |
| `PrecedenceContext` struct                         | `precedence.rs:98-133`                     | 36              | Same as above                                                                                                            |
| The 6 zero-reference constants in the first ladder | `precedence.rs:8-13`, `:11` (comment only) | 6               | Zero production references; delete directly                                                                              |
| `BP_RANGE`                                         | `precedence.rs:22`                         | 1               | Zero production references (survives only in the comment at `led.rs:157-159`); first change `..` to use a named constant |
| `skip_old_function_syntax`                         | `declarations.rs:120-122`                  | 3               | Empty function; also delete its call site at `declarations.rs:725`                                                       |
| `is_old_function_syntax`                           | `declarations.rs:82-117`                   | 36              | See below                                                                                                                |
| `declarations.rs:145-167`                          | Same file                                  | 23              | Same as above                                                                                                            |
| Bare magic number `(6,7)`                          | `led.rs:40`                                | —               | Promote to the named constants `BP_RANGE_L` / `BP_RANGE_R`                                                               |
| Bare magic number `(11,1)`                         | `led.rs:85`                                | —               | Promote to `BP_LAMBDA_L` / `BP_LAMBDA_R`                                                                                 |
| Bare magic number `12`                             | `nud.rs:1041`                              | —               | Promote to `BP_PATTERN_PROBE`, and **record in a comment that its value was found experimentally**                       |

> **Note**: `BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST` / `BP_HIGHEST` are live
> constants in the `precedence.rs` table and are maintained together with that table. Phase 0
> deletes only the `Precedence` enum and `PrecedenceContext`; it does not delete these constants.

**Disposition of `is_old_function_syntax`**: it is a still-running “reject removed syntax” gate
(`declarations.rs:689`). Deletion is permitted only after C5 proves that the diagnostic code and
span remain unchanged—the behavior of `f(Int) -> Int = x => x` must be measured before and after
deletion. Until then, retain the current behavior.

### Test Reconstruction

**This is the first priority and must precede every paradigm change.**

**Phase 1: restore `lexer/tests/`.** This requires **two changes**, not one:

1. Add `#[cfg(test)] mod tests;` after `:106` in `src/frontend/core/lexer/mod.rs`.
2. Add `mod lexer_mod;` and `mod symbols;` to `src/frontend/core/lexer/tests/mod.rs` (otherwise,
   those 159 lines still do not run).

**Phase 2: dispose of the 7 stubs.** The key constraint is that `pub use xxx::*;` statements at
`tests/mod.rs:28-38` **do not produce any compilation error or warning when referring to empty
modules**. Once connected, CI will report “all green” even though the `basic` / `comments` /
`delimiters` / `errors` / `keywords` / `operators` / `debug_lexer` modules contain **not a single
assertion**. **This creates the false impression that the lexer layer is covered and is more
dangerous than leaving it disconnected.** Disposition options:

| Option                   | Approach                                                                                                 | Assessment                                                                                                                                                           |
| ------------------------ | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Delete (recommended)** | Delete the 7 stub files, their corresponding `mod` declarations, and their corresponding `pub use` lines | **Clean.** The only value of empty stubs is to provide somewhere to fill in tests later, and `literals.rs` / `rfc004_lexer.rs` already cover those responsibilities. |
| Fill                     | Write real assertions for every stub                                                                     | 7 files × unknown content; **what should be tested cannot be verified** (unverified)                                                                                 |
| Retain + mark            | Retain the files but add `// TODO` and a CI count warning                                                | Creates the false impression of coverage; **rejected**                                                                                                               |

**Deletion is recommended.** At the same time as the dead-code cleanup, delete the entire `pub use`
re-export block at `tests/mod.rs:28-38` (it existed to support a nonexistent re-export design and
was precisely what concealed the stubs).

**Phase 3: add associativity cases.** Add `parser/tests/associativity.rs` (WBS 8.8.1). Through the
public entry points `parser::parse` / `parse_with_probe`, assert **language-level AST shapes**. The
cases must not reference Pratt internals (binding-power constants, the `pratt` submodule path, or
`ParserState`), thereby decoupling the tests from Pratt internals and protecting C5’s equivalence
surface, “the AST shape of legal programs remains unchanged”:

- For each pair of adjacent levels, write one minimal expression and assert its associativity
  direction (for example, `a - b - c` → `(a-b)-c`; see the level numbers and associativity columns
  in SPEC syntax §2.2).
- Write one case each for `..` (`a..b..c` → `(a..b)..c`, with the upper bound of `0..n+2` consuming
  the addition), right-greedy `=>` bodies, right-associative assignment, the `?` and call-chain
  suffixes, and pattern `|` chain collection—the binding-power pairs for `..` and `=>` are the two
  easiest to miss during this migration.
- **Do not make “binding powers are strictly ordered within a level, with no duplicates” a gating
  assertion**: under coding-rules 7.1, a correct implementation that merely reorders the values
  within a level would turn the test red. That freezes an implementation choice and may be used only
  as characterization. Hierarchical relationships are protected by the two groups of language-level
  AST shapes above.

**Phase 4: add literal error-path cases.** Add one case for each of the four categories in the
uncovered-path table: overflow in all four radix scanners, the branch that continues consuming after
`checked_mul`, the entire `scan_leading_dot` path, and invalid `\x` / `\u` escapes.

**Phase 5: delete `precedence_inline.rs`** (along with the dead code), and add wiring self-check
assertions to `parser/tests/wiring.rs` (`mod` ↔ file, with no orphans), preventing recurrence.

### Before and After: How Many Locations Must Change to Add an Operator?

| #   | Current state                                                                      | Current enforcement                                   | Target                                             | Target enforcement                                 |
| --- | ---------------------------------------------------------------------------------- | ----------------------------------------------------- | -------------------------------------------------- | -------------------------------------------------- |
| 1   | Add a `match` arm to `keyword_from_str` at `lexer/state.rs:21` (keyword form only) | None                                                  | 1 row in the operator declaration table            | Compile time                                       |
| 2   | Add a variant to `TokenKind` at `lexer/tokens.rs:81-162`                           | Compile time                                          | **Generated by the table**                         | Compile time                                       |
| 3   | Choose one ladder and add a BP constant at `pratt/precedence.rs:6-17` and `:22-31` | None                                                  | **Generated by the table**                         | Compile time (uniqueness assertion within a level) |
| 4   | Add an arm to `infix_info` at `pratt/led.rs:30-88`                                 | Compile time (exhaustive)                             | **Generated by the table**                         | Compile time                                       |
| 5   | Add an operator-mapping arm to `parse_binary` at `pratt/led.rs:116-136`            | Compile time (exhaustive)                             | **Generated by the table**                         | Compile time                                       |
| 6   | Add a variant to `BinOp` at `ast.rs:191-213`                                       | Compile time                                          | **Generated by the table**                         | Compile time                                       |
| 7   | New symbolic character: `tokenizer.rs:218` `next_token_inner`                      | None                                                  | **Generated by the table**                         | Compile time                                       |
| 8   | Add a variant to `const_data::BinOp` at `const_data.rs:234`                        | **None (across enums; the compiler cannot catch it)** | **Generated from the same source as `ast::BinOp`** | Compile time                                       |
| 9   | Sites in 17 downstream production files that depend on `matches!` / `_` fallbacks  | **None (silent)**                                     | Generated accessors                                | Compile time                                       |

**Summary:**

| Stage                            | Manual change locations                                                                                          | Automatically generated locations |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| Current state                    | **11–12** (6–7 within L2 + approximately 5–6 downstream production files that must be synchronized)              | 0                                 |
| Target (new symbolic operator)   | **1–2** (1 row in the operator declaration table; if it uses keyword form, add 1 more row to `keyword_from_str`) | 7–8                               |
| Target (reuse an existing token) | **1**                                                                                                            | 6–7                               |

Moreover, all 1–2 target locations are **declarative data rows**, not logic code—the review cost
drops from “reasoning about the semantics of each `match` arm one by one” to “reading one
declaration.”

## Detailed Design

### Interface Boundary with the Type System

**Boundary declaration (important)**: convergence of `ast::Type` (26 variants, `ast.rs:427-541`),
elimination of parallel type representations, and ownership of `is_type_param_annotation` /
`name_used_as_type` **all belong to [03-type-unification.md](03-type-unification.md)**. This article
handles only the three interfaces directly related to the frontend paradigm:

**Interface 1: the relationship between `const_data::BinOp` and `ast::BinOp`.** This belongs to
**this article**, because it is a direct component of the change surface for “adding an operator.”
Disposition: **generate both enums from the operator declaration table** (or generate one and derive
the other), eliminating the import aliases at `const_eval.rs:19` / `ir_gen.rs:2317`. The reason for
assigning it to this article rather than 03 is that it is an L2 product copied in parallel by L3,
not a problem with type representations themselves.

**Interface 2: the hard-coded `"Terminates"` and the `typecheck::operator_interfaces::spec()` call
at `declarations.rs:498-509`.** These belong to **03-type-unification.md / 02-stage-contract.md**
(eliminating the reverse parser → typecheck dependency, RFC-039 routing table C row 1). During the
function split, this article **isolates this code into `apply_semantic_side_effects`** as the
handoff point, but does not change its contents.

**Interface 3: whether an operator’s precedence level requires type-layer information.** It does not
currently require any—`infix_info` is a purely syntactic function. **Design judgment**: after the
precedence table is introduced, this property must be preserved. The operator declaration table
**must not contain any type-related fields**, or L2 will once again depend on L3, violating
RFC-039’s dependency-direction rules.

### Runtime Behavior

**Goal: runtime behavior remains bit-for-bit unchanged.** Under C5’s criteria in
07-equivalence-oracle.md, the third layer (end-to-end corpus differential testing) compares exit
codes and stdout/stderr for the 293 `.yx` files in `tests/yaoxiang/` plus `src/std/tests/*.yx`.

The **three identified runtime effects** must be handled explicitly:

| Change                                                                                | Runtime effect                                     | Disposition                                                                             |
| ------------------------------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Consolidating f-string interpolation into one tokenization pass                       | **Performance improvement**, with unchanged output | Measure the time savings and record them                                                |
| Generating BP values from the operator table / merging and reordering the two ladders | **May change associativity**                       | **Must write an equivalence case for every level pair** (Test Reconstruction · Phase 3) |
| Deleting `is_old_function_syntax`                                                     | The diagnostic code/span for old syntax may change | Prove equivalence through corpus differential testing                                   |

**Explicit non-goals**: do not change the precedence **semantics** of operators. BP numbers may be
reordered to eliminate dead code and collisions, but relationships such as “multiplication binds
more tightly than addition” **must remain unchanged**.

### Compiler Change List

By file and line number. C6 cleanup (Phase 0, can be committed independently; **8.0.1 / 8.0.2 were
executed on 2026-11-22, so the line numbers below refer to the tree before execution; see the task
8.0 commit message for the final state**):

| File                                                        | Line number                           | Change                                                                                                         |
| ----------------------------------------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/parser/pratt/precedence.rs`              | `8-13`, `11`                          | Delete the 6 zero-reference constants from the first ladder                                                    |
| Same                                                        | `22`                                  | Change `BP_RANGE` to a named `..` binding power (synchronize `:40`), or delete it                              |
| Same                                                        | `35-94`                               | Delete the `Precedence` enum                                                                                   |
| Same                                                        | `98-134`                              | Delete the `PrecedenceContext` struct                                                                          |
| Same                                                        | `6-17`, `22-31`                       | Retain live constants and merge them with the second ladder into conflict-free numbering within each level     |
| `src/frontend/core/parser/pratt/led.rs`                     | `33`                                  | Repoint `BP_ASSIGN` to the reordered assignment-level constant                                                 |
| Same                                                        | `40`                                  | `(6,7)` → `BP_RANGE_L` / `BP_RANGE_R`                                                                          |
| Same                                                        | `75`, `77`, `79`, `83`                | Repoint `BP_CALL` to the reordered suffix-level constant                                                       |
| Same                                                        | `81`                                  | Repoint `BP_CAST` to the reordered cast-level constant                                                         |
| Same                                                        | `85`                                  | `(11,1)` → `BP_LAMBDA_L` / `BP_LAMBDA_R`                                                                       |
| `src/frontend/core/parser/pratt/nud.rs`                     | `33`, `36`, `84`, `102`, `228`, `248` | Repoint `BP_UNARY` to the reordered prefix-level constant                                                      |
| Same                                                        | `39-70`                               | Repoint `BP_HIGHEST` to the reordered highest-level constant                                                   |
| Same                                                        | `1019`                                | `parse_expression(12)` → `parse_expression(BP_PATTERN_PROBE)`, and add a comment explaining the value’s origin |
| `src/frontend/core/parser/statements/declarations.rs`       | `85-87`                               | Delete `skip_old_function_syntax`                                                                              |
| Same                                                        | `695`                                 | Delete its call site (deletion of `is_old_function_syntax` is handled in Phase 2)                              |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs` | Entire file                           | Delete (the orphan file that is the sole referrer of the dead code)                                            |

Associated renames (the connected surface of the BP merge, approximately 89 locations):
`parser/mod.rs:113`, 8 locations in `statements/control_flow.rs`, `statements/declarations.rs:19` /
`287` / `577` / `705` / `785` / `821` / `940` / `972`, `statements/functions.rs:9` / `:107`,
`statements/bindings.rs:170`, `statements/types.rs:16` / `:782` / `:794`, `pratt/led.rs:99` / `:227`
/ `:315` / `:321` / `:409`, and `pratt/nud.rs:200` / `:268` / `:418` / `:471` / `:478`.

Test restoration (Phase 1, can be committed independently):

| File                                                 | Line number  | Change                                                            |
| ---------------------------------------------------- | ------------ | ----------------------------------------------------------------- |
| `src/frontend/core/lexer/mod.rs`                     | `167-168`    | Add `#[cfg(test)] mod tests;`                                     |
| `src/frontend/core/lexer/tests/mod.rs`               | `12-18`      | Add `mod lexer_mod;` and `mod symbols;`                           |
| Same                                                 | Entire file  | Delete the `mod` declarations and `pub use` lines for the 7 stubs |
| Same                                                 | Entire file  | Delete the entire `pub use ... ::*;` re-export block (`28-38`)    |
| `src/frontend/core/lexer/tests/`                     | 7 stub files | Delete the files                                                  |
| `src/frontend/core/parser/tests/wiring.rs`           | New          | Add wiring self-check assertions (`mod` ↔ file, with no orphans)  |
| `src/frontend/core/parser/pratt/tests/precedence.rs` | `6-13`       | Replace the no-op assertion with real associativity assertions    |

Paradigm changes (Phases 2–4):

| File                                                           | Change                                                                                                                                                                                                                                                    |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/lexer/literals.rs`                          | Merge the four radix scanners into `scan_radix_number(lexer, Radix, String)`; merge the three escape-decoding implementations into a single `decode_escape(lexer, &mut String, EscapeMode)`; merge `scan_multi_line_string` and `scan_fstring_multi_line` |
| `src/frontend/core/parser/pratt/nud.rs:367` / `:398`           | Remove the runtime nested `tokenize()` and replace it with one-pass production during lexing                                                                                                                                                              |
| `src/frontend/core/parser/pratt/led.rs:30-88` / `nud.rs:27-76` | Replace the two handwritten tables with generated mapping tables                                                                                                                                                                                          |
| `src/ast/mod.rs:194-218`                                       | Generate `BinOp` and `const_data::BinOp` from a common source                                                                                                                                                                                             |
| `src/frontend/core/types/const_data.rs:290`                    | Same as above                                                                                                                                                                                                                                             |
| `src/frontend/core/parser/statements/declarations.rs:101-620`  | Split into 8 functions + `ParserState::skip_balanced_parens()` (replace the four occurrences at `61-70`/`112-120`/`156-164`/`186-194`)                                                                                                                    |
| `src/frontend/core/parser/parser_state.rs`                     | Add `skip_balanced_parens()` (`synchronize()` at `:330` remains unchanged)                                                                                                                                                                                |

**Files with no changes in this article**: the **main bodies** of `src/middle/core/ir_gen.rs`,
`src/frontend/core/typecheck/**`, `src/backends/**`, and `src/frontend/core/formatter/**`. They
change only when “generated accessors” replace `matches!` macros, and those changes are mechanical
replacements.

### Backward Compatibility

Error recovery is not changed in this round. Three recovery contracts must be preserved:

**Contract 1: `ParserState::synchronize()` (`parser_state.rs:170-186`).** After statement parsing
fails, it skips tokens forward until a synchronization point. **C5 requires it to be retained, with
its trigger timing and skipped-token set remaining exactly the same.** Its call sites and
synchronization-point set remain unchanged.

**Contract 2: `Expr::Error` (consumed at `ast.rs:1048` and `pratt/mod.rs:72`) and `StmtKind::Error`
(constructed at `parser/mod.rs:50`).** These two placeholders allow the parser to continue
constructing a “partial AST” after an error, with downstream code skipping it through the `Error`
branch. **The variants must be retained, and their positions in downstream matches must also be
retained** (if downstream code places `Expr::Error` in a wildcard branch, the error will be silently
swallowed).

**Contract 3: diagnostic code, span, and ordering.** The comparison rule for the third layer of
07-equivalence-oracle.md is “sort the diagnostic list by `(code, span.file, span.line)`; **message
text does not participate in comparison**.” This gives this article some latitude (wording may
change), but **code and span are immutable**.

**Special note on f-strings**: the interpolation change will shift spans from “relative to the
interpolation text” to “absolute offsets in the source file.” To satisfy Contract 3, **spans must be
recorded using absolute offsets from the lexical phase** (Decision D25)—the `span.file/line` of
diagnostics inside an interpolation must not change as a result of this refactor.

> **Disposition**: before Phase 2, establish a baseline snapshot of “diagnostic spans inside
> f-string interpolations,” and compare it item by item after the refactor. Any difference in
> `span.file/line` is an implementation defect and must be fixed; there is no option to “accept span
> changes.” (If testing proves that the original interpolation spans were already incorrect, the
> baseline-establishment phase will expose that. That is an existing, independent defect and must be
> fixed separately, without being folded into this phase or used as a reason to relax the criteria.)

## Implementation Essentials

This article corresponds to five phases. **Each phase can be committed and rolled back
independently.** Phases 0 and 1 are C6 cleanup and test restoration and do not require equivalence
criteria; Phases 2–4 are C5 and are fully constrained by the criteria.

| Phase | Content                                                                                                                                              | Category | Acceptance criteria                                                                                                                 | Rollback point                         |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| **0** | Dead-code cleanup (`Precedence` enum + `PrecedenceContext`, 96 lines)                                                                                | C6       | `cargo build` passes; `cargo clippy` reports no new warnings                                                                        | One commit; `git revert` is sufficient |
| **1** | Test restoration and completion                                                                                                                      | —        | The lexer layer actually runs tests in ≥ 5 files / 629 lines; the 7 stubs are deleted; associativity cases are **red before green** | One commit                             |
| **2** | Lexical duplication convergence + elimination of f-string nested compilation                                                                         | C5       | Identical AST snapshots + identical diagnostics + identical behavior; `literals.rs` shrinks by approximately 500 lines              | Separate commit from Phase 3           |
| **3** | Syntax surface + precedence convergence (canonical SPEC form, single `pratt/precedence.rs` table, cross-checking of the two `BinOp` representations) | C5       | Zero drift in corpus differential testing and IR snapshots; diagnostic code+span unchanged; D1–D3 red before green                  | Independent commit                     |
| **4** | Split `parse_assign_after_target`                                                                                                                    | C5       | The function only dispatches; `skip_balanced_parens` has a single implementation                                                    | Independent commit                     |

**Dependency order within this article**: Phase 1 **must precede** Phases 2/3/4—“refactor first, add
tests afterward” is a mistake this project has already encountered. Phases 3 and 4 are separate
commits.

**One clarification about Phase 0**: `BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST`
/ `BP_HIGHEST` are level constants in `precedence.rs` and belong to the precedence table. Phase 0
deletes only the `Precedence` enum and `PrecedenceContext` (96 lines with zero production
references).

**How the criteria are executed**: see [07-equivalence-oracle.md](07-equivalence-oracle.md) for the
definitions of the three layers and the regression gate. **Use the full C5 suite, including
diagnostic code+span. There are no relaxations.**

**Scope limitation**: this article **does not include** a `logos` migration (lexing remains
handwritten + deduplicated). Convergence of the syntax surface and precedence table is included.

## Key Decisions and Rationale

### Three Selected Decisions

| Decision                         | Resolution                                                                                                                                      | Rationale                                                                                                                                                                                                                                                     |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Lexing approach                  | Adopt “retain handwritten code + enforce deduplication”; list `logos` as a conditional alternative                                              | Eliminates approximately 500 lines of duplication with no new dependency; `logos` changes the `LexError` type and cannot solve f-string nested compilation                                                                                                    |
| **Parsing approach**             | Retain Pratt; converge binding powers and operator attributes into a single table at `pratt/precedence.rs`; do not introduce a parser generator | The single table is the sole declaration site, so “adding a binary operator” requires only the table + SPEC + tests; the two `BinOp` representations are derived from the table’s `op` field and cross-checked; the error-recovery contract remains unchanged |
| Ownership of `const_data::BinOp` | Assign to this article                                                                                                                          | It is a direct component of the change surface for “adding an operator”; it is handled separately from `ast::Type` convergence (03)                                                                                                                           |

### Delivery Shape

- Binding powers and operator attributes are declared in exactly one place: `pratt/precedence.rs`;
  `nud.rs` / `led.rs` only construct and dispatch.
- `parse_assign` / `parse_call` obtain operator trees from the table rather than hard-coding them at
  call sites.
- The two `BinOp` representations are derived from the table’s `op` field, cross-checked on the test
  side, and exhaustively enumerated.
- The syntax surface converges to the canonical SPEC form, with the corpus and documentation
  migrated in the same batch.
- Equivalence is guaranteed by the full C5 suite: corpus differential testing, IR snapshots, and
  diagnostic code + span.

## Known Limitations and Risks

### Design Risks

- **The operator table is a new “thing that must be maintained.”** It turns “change 11 locations”
  into “change 1 location + maintain a table.” **If the table’s fields are poorly designed, it can
  degenerate into a new centralized maintenance burden.** This is the main risk of the approach; the
  mitigation is to protect every column of the table with compile-time assertions.
- **The risk of renumbering BP values is asymmetric.** Merging the two ladders requires renaming
  approximately 89 production references. If any location is missed, **associativity will change
  silently** (no error, only a different expression parse result). This is the silent regression
  most likely to be introduced by this article and must be contained by the level-pair associativity
  cases from Phase 1.
- **The C5 criteria are expensive for Phases 2–4.** Using all three layers means every phase must
  run the full corpus (293 `.yx` files) + AST snapshots + diagnostic comparison. This makes each
  Phase 2–4 commit relatively heavy.
- **The f-string span change may not be entirely avoidable.** See “Backward Compatibility”; it may
  be necessary to accept one known behavior change and update the baseline.

### Open Questions

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 decision register](../../rfc/accepted/039-compiler-architecture.md) (D1–D64) for each
> decision. **This article leaves no pending items.**

## Verification Record

All code facts in this article were verified by **direct inspection on disk**. Verification method:
the `read` tool directly read the target file line ranges; line counts were obtained with
`Get-Content`; reference surfaces were scanned across the entire repository with the `grep` tool and
classified as production / test / orphan. **`cargo test` / `cargo build` were not used**—this
article is documentation only, and criterion execution belongs to the implementation phase.

### Itemized Measurement Results

| Verification item                                     | Measured result                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Total lines in `literals.rs`                          | **1568**                                                                                                                                                                                                                                                                                                        |
| Total lines in `tokenizer.rs`                         | **554**                                                                                                                                                                                                                                                                                                         |
| Line number of `next_token_inner`                     | **`:218`**                                                                                                                                                                                                                                                                                                      |
| Line ranges of the four radix scanners                | `77-161` (85 lines) / `164-247` (84) / `250-333` (84) / `336-516` (181)—consistent with the table in this article                                                                                                                                                                                               |
| Three escape-decoding implementations                 | `694-827` (134 lines) / `1015-1141` (127 lines) / `push_fstring_escape:1374`—consistent with the table in this article                                                                                                                                                                                          |
| `scan_leading_dot`                                    | `519-635`, **117 lines**                                                                                                                                                                                                                                                                                        |
| Number of `Expr` variants                             | **22** (including `Error`), `ast.rs:16-163`                                                                                                                                                                                                                                                                     |
| Number of files in `lexer/tests/`                     | **14** (including `mod.rs`)                                                                                                                                                                                                                                                                                     |
| Orphaned real-test line count                         | **629** (222+167+89+81+70); another 90 lines in `fstring.rs` already run through the `#[path]` connection and are not counted as orphaned                                                                                                                                                                       |
| Changes required to restore `lexer/tests/`            | **Two locations**: add `mod tests;` to `lexer/mod.rs` **and** add `mod lexer_mod;` `mod symbols;` to `tests/mod.rs`. Adding only one leaves the final 159 lines not running                                                                                                                                     |
| Dead code in `precedence.rs`                          | **96 lines** (`Precedence` enum `35-94` + `PrecedenceContext` `98-133`) with zero production uses, **confirmed**; however, the sole external referrer, `precedence_inline.rs` (95 lines / 6 tests), is itself an orphan—**deleting the dead code requires deleting that file at the same time**                 |
| Line counts of the 7 stubs                            | 1–3 lines each (`debug_lexer.rs` has 1 line, the others 3)                                                                                                                                                                                                                                                      |
| Form of the blank-line residue                        | **Three consecutive blank lines between each field, across 11 lines** (`777-787` / `1098-1108`)                                                                                                                                                                                                                 |
| Line count of `pratt/tests/precedence.rs`             | **13**; the only assertion is `assert!(bp_lowest < bp_highest)`                                                                                                                                                                                                                                                 |
| The 4th occurrence of “skip balanced parentheses”     | `224-233`                                                                                                                                                                                                                                                                                                       |
| Downstream change surface                             | **17 production files** match `BinOp::` (repository-wide **534 occurrences / 47 files**)                                                                                                                                                                                                                        |
| Is `src/backends/` a `BinOp` consumer?                | **No**—`src/backends/` has **zero hits** for `BinOp` or `ast::`; the interpreter consumes IR / bytecode and never sees the AST                                                                                                                                                                                  |
| “A missed update can go undetected without any check” | **Requires layering**: a missed arm in an exhaustive `match` **is caught by the compiler**; the silent cases are `matches!` macros, `_` fallbacks, and **cross-enum** updates. This article now states the distinction according to the measurements                                                            |
| `matches!` block in `const_data.rs`                   | `263-288` (the range of the four functions `is_arith` / `is_comparison` / `is_logical` / `is_bitwise`)                                                                                                                                                                                                          |
| `impl Display for BinOp`                              | Starts at `291`; 18-arm exhaustive match with no `_` fallback                                                                                                                                                                                                                                                   |
| The two functions in `parse_assign_after_target`      | **Not dead code**: both are still called at `declarations.rs:719` / `:725` and form a running “reject removed syntax” gate; moreover, `skip_old_function_syntax` (`120-122`, whose body contains only a one-line comment) **consumes no token** after it is called (`:725-726` directly executes `return None`) |
| The second `BinOp` enum                               | `const_data.rs:234` does exist and has **no `From` conversion whatsoever** relative to `ast::BinOp`, forcing files such as `const_eval.rs:19` / `ir_gen.rs:2317` to alias it at the import site                                                                                                                 |
| Re-export block in `lexer/tests/mod.rs`               | It exists (38-line file); `:28-38` contains `pub use ... ::*;`, directly enabling the stubs to masquerade as coverage                                                                                                                                                                                           |

### Three Corrections Made During This Round of Verification

The following three points conflict with the intuition that “the first BP ladder is dead”; the
measurements take precedence:

1. **The two ladders are interwoven, not “one live and one dead.”** `infix_info` (`led.rs:30-88`)
   itself references five constants from the first ladder (`BP_ASSIGN:33`, `BP_CALL:75/77/79/83`,
   `BP_CAST:81`) and eight from the second. Of the first ladder’s 12 constants, **only 6 truly have
   zero references** (`BP_LOGICAL_OR` / `BP_LOGICAL_AND` / `BP_EQUALITY` / `BP_TERM` / `BP_FACTOR`,
   plus `BP_COMPARISON`, which survives only in the comment at `declarations.rs:742`); the other 6
   (`BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST` / `BP_HIGHEST`) have
   approximately **89 references across 8 production files**. Therefore, “deleting the first BP
   constants” is not a 12-line C6 deletion; it is a cross-file rename in the C5 category.
2. **The second ladder also has a dead member.** `BP_RANGE` (`precedence.rs:22`) has zero production
   references—`..` uses the bare literal `(6, 7)` at `led.rs:40`, and `BP_RANGE` appears only in the
   comment at `led.rs:157-159`.
3. **The “self-contradictory comment” is at `precedence.rs:33`, not `:11`.** `*:11` is
   `pub const BP_COMPARISON: u8 = 5;`. The comment (_"Precedence rules for the Pratt parser"_)
   describes the zero-reference `Precedence` enum.

Additional correction: `bp_right = bp_left + 1` produces **left associativity** (`a - b - c` →
`(a-b)-c`), not right associativity; the `(11, 1)` at `led.rs:85` is the only explicit
right-operand-greedy form. Collisions are also not limited to the two cross-ladder cases: there is
additionally `BP_UNARY=8 == BP_CAST=8` (an internal collision in the first ladder, with both
constants live) and `BP_RANGE=7 == BP_ADD=7` (an internal collision in the second ladder).

### Unverified Items

The main text marks each of the following as “unverified” where applicable:

- The exact number of arms and each binding power in the `prefix_info` table body (`26-75`) in
  `pratt/nud.rs`
- The precise line boundaries of the 8 responsibility segments in `declarations.rs:136-642`
- The complete variant set of `const_data::BinOp` (`const_data.rs:234`)
- Whether `logos` / `regex` are already present in `Cargo.toml` (as transitive dependencies)
- All call sites of `synchronize()` beyond `parser_state.rs:170-186`
- Whether this project is a published library (affecting the risk assessment for removing public
  API)

## See Also

### Companion Design Documents from the Same Batch

- [01-routing.md](01-routing.md) — Where to change when adding a feature (functional routing tables
  A/B/C and dependency-direction rules)
- [03-type-unification.md](03-type-unification.md) — Ownership of `ast::Type` convergence and the
  interface boundary with this article
- [04-ssa.md](04-ssa.md) — Another user of the C4/C5 criteria
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — Complete inventory of the 8 orphan test trees
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — Definitions of the C5/C6 categories, the
  three criterion layers, and the regression gate

### Main RFC and Related Proposals

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — Governing
  framework; four-layer model, glossary, functional routing tables A/B/C
- [RFC-013 Error Code Specification](../../rfc/accepted/013-error-code-specification.md) —
  Build-time gate generated by `build.rs`; the enforcement pattern borrowed by this article
- [RFC-010 Unified Type Syntax](../../rfc/accepted/010-unified-type-syntax.md) — Origin of
  `ast::Type`

### Code Location Index

- `src/frontend/core/lexer/literals.rs:77-161` / `164-247` / `250-333` / `336-516` — Four radix
  scanners
- `src/frontend/core/lexer/literals.rs:694-827` / `1015-1141` / `1374` — Three escape-decoding
  implementations
- `src/frontend/core/lexer/literals.rs:519-635` — `scan_leading_dot` (zero coverage)
- `src/frontend/core/lexer/mod.rs:104-106` — The lexer layer’s only test declaration
- `src/frontend/core/lexer/tests/mod.rs:15-25` / `28-38` — Submodule declarations and the `pub use`
  re-export block
- `src/frontend/core/parser/pratt/nud.rs:441-446` — Runtime nested `tokenize()` for f-string
  interpolation
- `src/frontend/core/parser/pratt/nud.rs:896-901` / `1041` — The stated origin and use site of magic
  number `12`
- `src/frontend/core/parser/pratt/precedence.rs:6-17` and `22-31` — Two BP ladders
- `src/frontend/core/parser/pratt/precedence.rs:33` / `35-94` / `98-133` — Disconnected comment,
  zero-reference enum, and struct
- `src/frontend/core/parser/pratt/led.rs:30-88` — Handwritten `infix_info` table
- `src/frontend/core/parser/pratt/tests/mod.rs:4-6` — Orphaned wiring caused by the missing
  `precedence_inline` declaration
- `src/frontend/core/parser/statements/declarations.rs:719-727` — Old-syntax rejection gate and its
  “skip without consuming” defect
- `src/frontend/core/types/const_data.rs:234` — The second operator enum parallel to `ast::BinOp`
- `build.rs:19-55` — Error-code build-time gate, an existing enforcement pattern in this repository
- `src/middle/core/tests/bytecode.rs:369-657` — `test_every_opcode_roundtrips_not_silently_nop`, an
  existing “round-trip every item” criteria pattern in this repository

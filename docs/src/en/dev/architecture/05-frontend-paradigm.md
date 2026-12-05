# Frontend Paradigm: Lexing and Parsing

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, tiered acceptance criteria, and implementation-stage ordering are covered in the main
> RFC-039 text; the positioning of each companion document is covered in
> [this directory's index](index.md).

## Scope and Boundaries

This document covers the L2 frontend—the **lexical layer (`src/frontend/core/lexer/`)** and **syntax
layer (`src/frontend/core/parser/`)**.

**Problem to solve**: reduce the change surface of “adding a binary operator” from the current **6–7
locations within L2 + 17 downstream production files** (of which the compiler enforces approximately
8–9 locations, while the rest require manual synchronization) to **1–2 declarative locations + 7–8
automatically generated locations**.

This document implements the pain point identified in row 1, “Binary operators,” of RFC-039's
functional routing table A. The refactoring category is **C5 frontend paradigm change** as defined
in [07-equivalence-oracle.md](07-equivalence-oracle.md) (criteria: identical AST snapshots +
identical diagnostics + identical behavior, all three required), together with **C6 pure deletion**
(no equivalence criteria required; only confirmation that there are no references). C6 items are
prerequisites for C5: delete 96 lines of dead code, eliminate three raw magic numbers, and revive
629 lines of lexer tests that have never run.

**Scope boundary**: the handling of `ast::Type` (26 variants) and convergence of the three parallel
type representations belong to [03-type-unification.md](03-type-unification.md). This document does
not duplicate that handling; it only declares the interface boundaries in the “Detailed Design”
section.

### Why This Is Worth Doing

“Adding an operator” is the most expensive change in the frontend. This tax has **three malignant
characteristics**:

**First, the cost does not decrease with experience.** Someone who has added operators ten times
will not need to modify one location fewer than someone who has added one—there is no derivable
relationship between these locations. There is no connection between `(6,7)` in `led.rs:40` and `12`
in `nud.rs:1041`, yet they must agree with each other; otherwise expression parsing breaks.

**Second, the consequences of a missed update fall into two categories, and the compiler cannot
catch the worst category.** See the tiered table in the “Change Surface of Adding an Operator”
section: missing an arm in an exhaustive `match` is caught by the compiler, whereas **the compiler
can never catch a missed update across enums**.

**Third, this tax is invisible on the books.** Almost every commit shown by
`git log --oneline -- src/frontend/core/parser/pratt/led.rs` touches 3–4 files simultaneously, but
no tool can identify “which location this commit forgot to update.”

### Correct Patterns Already Present in This Repository

This project already has two **correct solutions to the same class of problem**, both of which can
be reused directly:

- **Error codes**: `build.rs:19-55` uses `tools/code-tables` to parse the registry at **build
  time**, validate uniqueness, and compare it entry by entry with RFC-013's Markdown code table.
  **Any discrepancy causes a direct `panic!` that rejects the build.** The cost of adding an error
  code is therefore constant at one location plus documentation.
- **Standard-library interfaces**: byte-for-byte comparison in `gen_interfaces.rs` and marked-region
  drift detection in `gen_docs.rs` (the last row of RFC-039 routing table B).

The common feature of these mechanisms is that they **turn “changes that must be synchronized” from
something remembered by people into executable assertions**. Every goal in this document can be
reduced to the same statement: make the correspondences among the operator table, lexical-rule
table, and AST-variant table into executable assertions.

### Why “Deleting Dead Code Only” Is Not Enough

Dead code does exist (`precedence.rs` has 96 lines, `skip_old_function_syntax` is an empty function,
and there are 629 lines of orphaned tests), but deleting it will not reduce the number of locations
involved in “adding an operator changes a dozen places” by even one. Dead code is **legacy debt**,
while cross-file change surface is **structural cost**. The two must be handled separately; see “Key
Decisions and Rationale.”

## Current State

Everything below is a **verified fact**, with a file path and line number attached to each item. The
verification method and item-by-item measurement results are recorded in “Verification Record.”

### Lexical Layer: Copy-and-Paste Evidence in `literals.rs`

`src/frontend/core/lexer/literals.rs` contains **1,568 lines** in total. This size does not come
from complexity; it comes from three structural forms of duplication.

**Duplication 1: the four radix scanners are almost identical line by line.**

| Scanner               | Line range            | Lines |
| --------------------- | --------------------- | ----- |
| `scan_hex_number`     | `literals.rs:77-161`  | 85    |
| `scan_octal_number`   | `literals.rs:164-247` | 84    |
| `scan_binary_number`  | `literals.rs:250-333` | 84    |
| `scan_decimal_number` | `literals.rs:336-516` | 181   |

The first three are each approximately 84 lines and have exactly the same structure: accumulate
digit → `has_digits` check → `overflow` flag → `checked_mul(base)` → `checked_add` → `try_into` →
report an error. **The only differences are the base constant and the digit-extraction expression.**
Of the three copies × 84 lines, **approximately 250 lines are pure redundancy**
(`scan_decimal_number` is listed separately because it must additionally handle decimal points and
exponents and therefore cannot be merged).

Evidence sample—the overflow path of `scan_hex_number` (`literals.rs:134-141`):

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

| Implementation               | Location                       | Length                                       |
| ---------------------------- | ------------------------------ | -------------------------------------------- |
| `\\` branch of `scan_string` | `literals.rs:694-827`          | 134 lines                                    |
| `\\` branch of `scan_char`   | `literals.rs:1015-1141`        | 127 lines                                    |
| `push_fstring_escape`        | starting at `literals.rs:1374` | Already extracted into a standalone function |

The first two are near line-for-line copies of 127–134 lines (`'n'/'t'/'r'/'\\'/'"'/'\''/'0'` →
identical push operations, identical `\x` / `\u{...}` logic, identical `c =>` error fallback).
**Approximately 250 lines have been written twice.**

One point deserves separate emphasis: **the f-string version has already been extracted into a
standalone function** (`push_fstring_escape:1374`). This shows that **someone already recognized
this duplication and fixed it locally, but did not go back and converge the other two locations**.
This is more noteworthy than “none of the three sites recognized the problem”: it proves that the
problem is solvable and merely lacks an enforcement mechanism.

**Duplication 3: two multiline-string scanners.** `scan_multi_line_string:869` and
`scan_fstring_multi_line:1497` are another pair of similar implementations.

**Anomalous formatting residue.** The two locations `literals.rs:777-787` and `1098-1108`, each 11
lines long, have **three consecutive blank lines inserted between every field of a struct literal**.
This is residue from an automated rewrite. Other positions in the same function (`1111-1115`) have
only one blank line between fields, indicating that formatting was interrupted.

> This residue is harmless in itself, but it is a **diagnostic signal**: the same code was rewritten
> twice by different tools, meaning that someone once made a local patch here without pulling the
> surrounding context back into alignment.

**Conclusion**: approximately 500 lines in `literals.rs` (250 lines of redundant radix scanners +
250 lines of duplicated escape handling) are **mechanical duplication**, not complexity.

**f-string interpolation triggers nested compilation.** This is **runtime recompilation**, not
duplicate implementation, and therefore cannot be solved by merging functions.

`src/frontend/core/parser/pratt/nud.rs:441-446`:

```rust
let tokens_result = crate::frontend::core::lexer::tokenize(expr_str_trimmed);
match tokens_result {
    Ok(tokens) => {
        let mut parser = crate::frontend::core::parser::ParserState::new(&tokens);
        if let Some(expr) =
            parser.parse_expression(crate::frontend::core::parser::pratt::BP_LOWEST)
```

**At the parser layer, every f-string interpolation runs a complete `tokenize()` separately at
runtime and creates a new `ParserState`.**

Consequences: an f-string containing N interpolations **triggers N+1 complete lexical analyses** (N
interpolations + 1 outer layer). At the same time, each interpolation is an **independent parsing
context**, so:

- diagnostic spans inside an interpolation are relative to the interpolation text, and remapping
  them to source locations requires additional work;
- an interpolation cannot access any outer parser state (there is currently no need for this, but
  the structure forecloses future possibilities, such as referencing an outer implicit variable from
  an interpolation);
- the generation locations of lexical and syntax errors are split across two separate phases.

This is a **defect in both performance and structure**, and it must be addressed; see “Target Design
· Lexical Layer.”

### Syntax Layer: Two BP Ladders, Raw Magic Numbers, and Handwritten Dispatch Tables

#### The Two Ladders Are Not “One Live and One Dead”; They Are Intertwined

`src/frontend/core/parser/pratt/precedence.rs` currently contains **two binding-power ladders**,
whose numeric ranges overlap extensively.

**The first ladder (`precedence.rs:6-17`)**: `BP_LOWEST=0` / `BP_ASSIGN=1` / `BP_LOGICAL_OR=2` /
`BP_LOGICAL_AND=3` / `BP_EQUALITY=4` / `BP_COMPARISON=5` / `BP_TERM=6` / `BP_FACTOR=7` /
`BP_UNARY=8` / `BP_CAST=8` / `BP_CALL=9` / `BP_HIGHEST=10`.

**The second ladder (`precedence.rs:22-31`)**: `BP_RANGE=7` / `BP_OR=1` / `BP_AND=2` / `BP_EQ=3` /
`BP_CMP=4` / `BP_BIT=5` / `BP_SHIFT=6` / `BP_ADD=7` / `BP_MUL=8`.

**Measured conclusion: both ladders survive in production code, and they are already intertwined
inside `infix_info`.**

- `infix_info` (`led.rs:30-88`) contains **five references to constants from the first ladder**:
  `BP_ASSIGN` (`:33`), `BP_CALL` (`:75` / `:77` / `:79` / `:83`), and `BP_CAST` (`:81`);
- it references **eight constants from the second ladder**: `BP_OR` (`:42`), `BP_AND` (`:44`),
  `BP_EQ` (`:47`), `BP_SHIFT` (`:51` / `:54`), `BP_BIT` (`:58`), `BP_CMP` (`:62` / `:65`), `BP_ADD`
  (`:68`), and `BP_MUL` (`:72`);
- **the only dead member of the second ladder is `BP_RANGE`**—`..` uses the raw literal `(6, 7)` at
  `led.rs:40` instead of `BP_RANGE`; in production code, `BP_RANGE` appears only in the comment at
  `led.rs:157-159`.

The live status of the first ladder's 12 constants, based on a repository-wide `grep`:

| Status                  | Constant                                                                     | Production reference points                                                                                                                                                                                 |
| ----------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dead (6 constants)**  | `BP_LOGICAL_OR` / `BP_LOGICAL_AND` / `BP_EQUALITY` / `BP_TERM` / `BP_FACTOR` | Zero production matches. They occur only in `precedence.rs` itself and in the orphaned test `precedence_inline.rs`.                                                                                         |
| Dead (comment only)     | `BP_COMPARISON`                                                              | Zero production matches; mentioned only in the comment at `declarations.rs:742`.                                                                                                                            |
| **Alive (6 constants)** | `BP_LOWEST`                                                                  | `parser/mod.rs:80`, 9 locations in `statements/control_flow.rs`, 6 locations in `statements/declarations.rs`, `pratt/led.rs:229`/`:321`/`:327`/`:415`, `pratt/nud.rs:195`/`:263`/`:446`/`:516`/`:523`, etc. |
|                         | `BP_ASSIGN`                                                                  | `led.rs:33`, `led.rs:99`, `statements/declarations.rs:18` (import), `:743` (`BP_ASSIGN + 1`)                                                                                                                |
|                         | `BP_UNARY`                                                                   | `nud.rs:32`, `:35`, `:83`, `:101`, `:223`, `:243`                                                                                                                                                           |
|                         | `BP_CALL`                                                                    | `led.rs:75`, `:77`, `:79`, `:83`                                                                                                                                                                            |
|                         | `BP_CAST`                                                                    | `led.rs:81`                                                                                                                                                                                                 |
|                         | `BP_HIGHEST`                                                                 | Approximately 20 locations in `nud.rs:38-69` (one for each literal and keyword prefix)                                                                                                                      |

**Total: the six live constants have approximately 89 production references across 8 files.**

> This corrects an easy but incorrect conclusion: “delete the first ladder” is **not** a 12-line
> deletion; it is a rename and merge spanning 8 production files and 89 references. Only 6 constants
> in the first ladder truly have zero references (plus `BP_COMPARISON`, which exists only in a
> comment). The second ladder is also incomplete—`BP_RANGE` is dead.

**The truly zero-reference dead code consists of two types**: the `Precedence` enum
(`precedence.rs:35-94`, 60 lines) and the `PrecedenceContext` struct (`precedence.rs:98-133`, 36
lines), totaling **96 lines**. Verification shows that neither type is used in production code—every
repository-wide grep match for `PrecedenceContext` or `Precedence::`, apart from `precedence.rs`
itself, falls in `src/frontend/core/parser/pratt/tests/precedence_inline.rs`.

**One detail must be recorded in this document**: the only file that references this dead code is
**itself an orphan**. `pratt/tests/mod.rs:4-6` declares only `mod led; mod nud; mod precedence;` and
**does not declare `precedence_inline`**.

> In other words, the 96 lines of dead code only “appear to have test coverage” because they are
> tested by a 95-line / 6-test file that has never participated in compilation (see “Dead Code and
> Test Status”). **Deleting the dead code must also handle this orphaned test file**, or the project
> will no longer compile.

In addition, `precedence.rs:33` contains a self-contradictory comment as corroborating evidence:
_"Precedence rules for the Pratt parser"_—this comment describes the zero-reference `Precedence`
enum, whose ladder is not the same as the ladder actually in effect. The enum and implementation
have already diverged.

#### Numeric Collisions

The numeric ranges of the two ladders' overlapping sections correspond almost digit for digit, so
**cross-ladder collisions occur in pairs**:

| Collision                | Value    | Usage point A (first ladder)   | Usage point B (second ladder)  |
| ------------------------ | -------- | ------------------------------ | ------------------------------ |
| Assignment vs logical OR | `1 == 1` | `BP_ASSIGN` (`led.rs:33`)      | `BP_OR` (`led.rs:42`)          |
| Cast vs multiplication   | `8 == 8` | `BP_CAST` (`led.rs:81`)        | `BP_MUL` (`led.rs:72`)         |
| Shift vs term            | `6 == 6` | `BP_TERM` (dead)               | `BP_SHIFT` (`led.rs:51`/`:54`) |
| Bitwise vs comparison    | `5 == 5` | `BP_COMPARISON` (comment only) | `BP_BIT` (`led.rs:58`)         |

**The first ladder also collides internally**: `BP_UNARY=8` and `BP_CAST=8` (`precedence.rs:14` and
`:15`)—**two different semantics within the same ladder share one value**, and both are alive (used
for prefix binding in `nud.rs` and for the cast in `led.rs:81`, respectively). The second ladder
also collides internally: `BP_RANGE=7` and `BP_ADD=7`.

**The system does not currently fail because of an unwritten convention**: almost all infix
operators use `bp_right = bp_left + 1`, so the right operand accepts only operators with **strictly
higher** binding power—this actually produces **left associativity** (`a - b - c` → `(a-b)-c`).
Therefore, the sole effective comparison of `bp_left` does not fail when two operators have equal
binding powers. `FatArrow` at `led.rs:85` uses `(11, 1)`, where `bp_right` is lower than `bp_left`;
this is the only explicit form in which the “right operand greedily consumes” the remainder
(maximizing a lambda body to the right).

This is **accidentally correct**: it relies on the fact that “the `bp_left` returned by `infix_info`
is unique and `parse_expression_internal:100` compares only `bp_left`.” If any location were changed
to use an actual `bp_left == bp_right` comparison to determine associativity, the conflicts would
immediately become visible.

#### Three Raw Magic Numbers

| Magic number | Location                             | Problem                                                                                                                                |
| ------------ | ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| `(6, 7)`     | `led.rs:40` `TokenKind::DotDot`      | Literal binding-power pair with no names; also **does not use `BP_RANGE` from the same ladder**, leaving `BP_RANGE` as a dead constant |
| `(11, 1)`    | `led.rs:85` `TokenKind::FatArrow`    | 11 **exceeds the upper bound of either ladder** (the first ladder has `BP_HIGHEST=10`)                                                 |
| `12`         | `nud.rs:1041` `parse_expression(12)` | **Greater than `BP_HIGHEST=10`**; used for RFC-010b pattern probing                                                                    |

The comment at `nud.rs:896-901` explicitly explains the provenance of this magic number: _"Lambda
binding power is 11, so we use 12 to stop before =>"_ and _"`parse_expression(12)` stops `ok` as a
bare Var and turns `(` into an unexpected token."_ In other words, **the 12 was found experimentally
rather than derived**.

#### Dispatch Is a Handwritten `match`

**Dispatch mechanism**: everything is a handwritten `match` that returns function pointers, **with
no macros, tables, or generators**.

- `parse_prefix` (`nud.rs:14-19`) obtains the `prefix_info()` closure;
- `parse_expression_internal` (`pratt/mod.rs:79-113`) loops over the
  `(bp_left, bp_right, parser_fn)` triples returned by `infix_info()`;
- there are two handwritten tables: `infix_info` (`led.rs:30-88`) and `prefix_info`
  (`nud.rs:26-75`).

#### `parse_assign_after_target`: A Misleadingly Named 507-Line General Dispatcher

The function `parse_assign_after_target` at
`src/frontend/core/parser/statements/declarations.rs:136` extends through `:642` (**507 lines**, in
a file totaling 1,015 lines).

Despite its name, “assign after target” is the **general dispatcher for declaration forms**. It
contains eight independent responsibility sections: legacy-syntax detection / three-level nested
lookahead for annotation disambiguation / declaration legality / semantic side effects / type-body
parsing fallback / RFC-010 lambda signature parameter reconstruction / MetaType definitions /
ordinary initialization.

Its growth results from three overlapping causes:

**Cause 1: approximately 120 lines for a dead language feature.**

`is_old_function_syntax` (`declarations.rs:82-117`), `skip_old_function_syntax`
(`declarations.rs:120-122`), and the supporting lookahead at `:145-167`.

A precise explanation is necessary: **these two functions are not unreferenced**. They are called
from `declarations.rs:719` and `:725` by `parse_identifier_stmt`. The path is “detect `identifier(`
followed by type parameters and `->` → report 'legacy syntax is deprecated' → skip → return None.”

The accurate statement is therefore: **this is still a running gate that rejects removed syntax**,
costing approximately 120 lines to perform one balanced-parenthesis scan for every statement
beginning with `identifier(`.

Among these:

- `skip_old_function_syntax` (`:120-122`) has **a function body consisting only of one comment**,
  `// The old syntax has been removed; this function is no longer needed`, and is a **completely
  empty function**;
- more importantly, after calling it (`:725-726`), the code directly executes `return None`
  **without consuming any tokens**. In other words, this “skip” **does not actually skip
  anything**—the subsequent tokens remain in the stream and can only be handled by the caller's
  error recovery. This is an interface whose name does not match its behavior.

**Cause 2: lookahead logic is not abstracted.** “Skipping balanced parentheses” is **handwritten
four times** in the same file:

| Location                           | Line range                |
| ---------------------------------- | ------------------------- |
| Inside `is_old_function_syntax`    | `declarations.rs:96-105`  |
| Inside `parse_assign_after_target` | `declarations.rs:147-156` |
| Same                               | `declarations.rs:191-200` |
| Same                               | `declarations.rs:224-233` |

Each copy is approximately 12 lines and has the same structure: `paren_depth = 1` →
`while paren_depth > 0 && !at_end()` → increment on `LParen`, decrement on `RParen` → `bump()`.
**The four copies share no code.**

**Cause 3: type-layer logic has leaked into the parser.** See RFC-039 routing table C:
`declarations.rs:27-80` calls the type-layer functions `is_type_param_annotation` /
`name_used_as_type`; `declarations.rs:498-509` hard-codes the string `"Terminates"` and calls
`typecheck::operator_interfaces::spec()`. **This belongs to 03-type-unification.md /
02-stage-contract.md. This document does not duplicate the handling; it only marks the boundary in
the “Detailed Design” section.**

#### Overview of the AST Enums

`src/frontend/core/parser/ast.rs`:

| Enum       | Location         | Variant count          |
| ---------- | ---------------- | ---------------------- |
| `Expr`     | `ast.rs:16-163`  | 22 (including `Error`) |
| `BinOp`    | `ast.rs:191-213` | 20                     |
| `UnOp`     | `ast.rs:217-223` | 4                      |
| `StmtKind` | `ast.rs:234`     | 9 (including `Error`)  |
| `Type`     | `ast.rs:427-541` | 26                     |
| `Pattern`  | `ast.rs:794-814` | 8                      |

`Expr::Error` has been verified to exist (its span extraction is handled at `pratt/mod.rs:72`, and
it is also referenced at `ast.rs:1048`); `StmtKind::Error` is constructed at `parser/mod.rs:50`.
**These two error placeholders are the foundation of the backward-compatible design and must be
retained**; see “Detailed Design · Backward Compatibility.”

### Change Surface of Adding an Operator

**The downstream change surface is much larger than expected.** `BinOp::` has **534 matches across
47 files** in the repository, including **17 production files**. More importantly, these files
consume **two unrelated `BinOp` enums**:

| Enum                | Definition                | Variant count                       | Production consumers (the number of `BinOp::` matches in each file is in parentheses)                                                                                                                                                    |
| ------------------- | ------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ast::BinOp`        | `parser/ast.rs:191-213`   | 20                                  | `led.rs`(22) `nud.rs`(1) `checker.rs`(8) `inference/expressions.rs`(25) `inference/statements.rs`(5) `operator_interfaces.rs`(5) `ir_gen.rs`(23) `formatter/handlers/expr.rs`(25) `lsp/handlers/inlay_hint.rs`(4) `spawn/analysis.rs`(3) |
| `const_data::BinOp` | `types/const_data.rs:234` | Verified to exist (`Ne`, not `Neq`) | `const_data.rs`(36) `const_eval.rs`(64) `evaluator.rs`(13) `ownership.rs`(13) `termination.rs`(16) `proof/smt/translate.rs`(13) `proof/dep_graph.rs`(2)                                                                                  |

It has been verified that `src/backends/` has **zero matches** for either `BinOp` or `ast::`—the
interpreter consumes IR / bytecode and never sees the AST. Therefore, all 17 production files lie on
the L2 → L3 path.

**There is no `From`/`TryFrom` conversion between the two enums**—a repository-wide grep for
`impl From<...BinOp`, `-> BinOp`, and `BinOp as` finds no conversion implementation. The cost is
that **every file that touches both must alias the imports**: `const_eval.rs:19`
(`BinOp as AstBinOp`), `ir_gen.rs:2317` (`use ast::BinOp as B`), and `CEBinOp` / `ConstBinOp` in
test files.

> **This is the most important finding in this document.** When `ast::BinOp` gains a variant, **the
> compiler cannot remind you to update `const_data::BinOp`**, because they are two independent types
> that can each compile independently. If the update is missed, the constant-folding path does not
> understand the new operator, while the type-checking and IR-generation paths do—**the same
> operator behaves differently in two subsystems, with no diagnostic whatsoever**.
>
> This is one order of magnitude more serious than “missing one `match` arm.” The latter is caught
> by exhaustive matching; the former cannot be caught.

**Regarding “can a missed update go completely unnoticed?”, the distinction must be precise**:

| Missed-update type                                          | Detected by the compiler? | Verified evidence                                                                                                                                                               |
| ----------------------------------------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Missing arm in an exhaustive `match`                        | **Yes**                   | The `impl Display for BinOp` at `const_data.rs:291-317` is an 18-arm exhaustive match with no `_` fallback                                                                      |
| Missing item in a `matches!` macro enumeration              | **No**                    | The `is_arith` / `is_comparison` / `is_logical` / `is_bitwise` functions at `const_data.rs:263-288` all use partial `matches!` lists; adding a variant silently returns `false` |
| Missing arm in a `match` with a `_` fallback                | **No**                    | The `_ => {}` at `ownership.rs:687` silently ignores the new variant                                                                                                            |
| **Missed update across `ast::BinOp` / `const_data::BinOp`** | **Never**                 | The two have no conversion and no common parent type, so the compiler has no way to relate them                                                                                 |

The accurate statement is therefore not “11 missed updates that nobody would know about.” It is:
**the compiler can cover the exhaustive-match portion; the truly silent cases are `matches!` macros,
`_` fallbacks, and cross-enum updates.**

### Dead Code and Test Status

This is the item in this document that **most urgently needs to be addressed**.

#### Dead Code

- `precedence.rs:35-94` `Precedence` enum (60 lines) and `precedence.rs:98-133` `PrecedenceContext`
  struct (36 lines): zero production use; their only external referrer is the orphaned file
  `pratt/tests/precedence_inline.rs` (95 lines / 6 tests, not declared by `pratt/tests/mod.rs:4-6`).
- `skip_old_function_syntax` (`declarations.rs:120-122`): an empty function; the call site at `:725`
  is followed directly by `return None`, and no token is consumed.
- `BP_RANGE` (`precedence.rs:22`): zero production use (it survives only in the comment at
  `led.rs:157-159`).

#### Only One Lexer Test File Runs

**The only test declaration under `lexer/mod.rs:104-106` is:**

```rust
#[cfg(test)]
#[path = "tests/fstring.rs"]
mod fstring_tests;
```

A `grep 'mod tests'` over the entire `src/frontend/core/lexer/` directory matches only this
location. **The `lexer/` directory has never declared `mod tests;`.**

The entire `src/frontend/core/lexer/tests/` subtree has therefore **never participated in
compilation**. The directory actually contains **14 files** (including `mod.rs`):

| File                                                                              | Lines          | Status                                          |
| --------------------------------------------------------------------------------- | -------------- | ----------------------------------------------- |
| `mod.rs`                                                                          | 38             | Present; declares 11 submodules                 |
| `literals.rs`                                                                     | 222            | Real tests, **orphaned**                        |
| `rfc010_lexer.rs`                                                                 | 167            | Real tests, **orphaned**                        |
| `fstring.rs`                                                                      | 90             | Real tests, **already wired through `#[path]`** |
| `lexer_mod.rs`                                                                    | 89             | Real tests, **doubly orphaned**                 |
| `rfc004_lexer.rs`                                                                 | 81             | Real tests, **orphaned**                        |
| `symbols.rs`                                                                      | 70             | Real tests, **doubly orphaned**                 |
| `basic.rs` `comments.rs` `delimiters.rs` `errors.rs` `keywords.rs` `operators.rs` | 1–3 lines each | 7 empty shells                                  |
| `debug_lexer.rs`                                                                  | 1              | Empty shell                                     |

**Real but never-running tests: 629 lines / 5 files** (222+167+89+81+70). The only file actually
running in the lexer layer is the f-string file.

**One wiring trap must be stated explicitly: `tests/mod.rs` exists, but it is not fully wired
itself.**

`lexer/tests/mod.rs:15-25` declares 11 submodules (`basic` / `literals` / `operators` / `delimiters`
/ `keywords` / `comments` / `errors` / `rfc004_lexer` / `rfc010_lexer` / `debug_lexer` / `fstring`),
and `:28-38` then `pub use`s all of them as “backward-compatible re-exports.”

**However, it does not declare `lexer_mod` or `symbols`.** Therefore:

> **Adding only one `mod tests;` line is not enough.** Reviving `lexer/tests/` requires **two
> changes**: adding `mod tests;` to `lexer/mod.rs`, **and** adding `mod lexer_mod;` and
> `mod symbols;` to `tests/mod.rs`. Otherwise, those 159 lines still will not run.

**The trap of the 7 empty shells**: statements such as `pub use basic::*;` in `tests/mod.rs:28-38`
**produce no compilation error or warning when they refer to a module with zero assertions**. After
adding `mod tests;`, CI will report that all tests pass, even though the seven modules `basic` /
`comments` / `delimiters` / `errors` / `keywords` / `operators` / `debug_lexer` contain **not a
single assertion**. **This creates the false impression that the lexer layer is covered**, which is
more dangerous than not wiring it at all.

**Uncovered paths with the highest risk** (wiring them will immediately expose these paths):

| Path                                                                                | Location                                                                      | Risk                               |
| ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ---------------------------------- |
| Overflow paths of the four radix scanners                                           | `literals.rs:134-141` / `220-227` / `306-313` + corresponding decimal section | Integer overflow is a silent error |
| “Continue consuming without reporting an error” branch after `checked_mul` overflow | 4 isomorphic locations                                                        | May misalign the token stream      |
| The **entire** `scan_leading_dot` function                                          | `literals.rs:519-635` (117 lines)                                             | Zero coverage                      |
| Invalid `\x` / `\u` escape paths                                                    | `literals.rs:730-749` / `1051-1070`                                           | Error paths are difficult to test  |

**Wiring on the parser side is normal**: `parser/mod.rs:8-9`, `pratt/mod.rs:8-9`, and
`statements/mod.rs:11-12` all correctly declare `mod tests;`. `pratt/tests/mod.rs:4-6` declares
`led` (335 lines), `nud` (269 lines), and `precedence` (13 lines).

**However, the quality of parser-side coverage has the same problem**:

- the only assertion in `pratt/tests/precedence.rs` (**13 lines**) is
  `assert!(bp_lowest < bp_highest)`, which is **almost a no-op**—it cannot even detect the four
  cross-ladder collisions listed above;
- `pratt/tests/precedence_inline.rs` (**95 lines / 6 tests**) is not declared by
  `pratt/tests/mod.rs` and **has never run**—and all of it tests the zero-reference `Precedence`
  enum and `PrecedenceContext`;
- **the two ladders actually in use** (`BP_OR`…`BP_MUL` and
  `BP_LOWEST`/`BP_ASSIGN`/`BP_UNARY`/`BP_CALL`/`BP_CAST`/`BP_HIGHEST`) **have no direct unit
  tests**.

## Target Design

### Lexer: Declarative Form

#### Evaluation of Three Options

| Option                                                   | Cost of adding a token         | Can eliminate the three forms of duplication in the lexer layer? | Can solve nested f-string compilation?            | Introduced dependency                                                          |
| -------------------------------------------------------- | ------------------------------ | ---------------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------ |
| **A. Generate a DFA with `logos`**                       | 1 location (token declaration) | **Yes** (one copy each for escapes / numbers)                    | No (interpolation must still be handled manually) | Adds `logos`                                                                   |
| **B. Handwrite a DFA with `regex`**                      | 1–2 locations                  | Partially                                                        | No                                                | Adds `regex` (whether it is already a transitive dependency is **unverified**) |
| **C. Retain handwritten code and enforce deduplication** | 1 location                     | **Yes** (extract common functions manually)                      | **Yes** (requires an explicit design)             | None                                                                           |

**Position: adopt C as the baseline, A as a conditional fallback, and reject B.**

Rationale:

1. **C can eliminate all approximately 500 lines of duplication in the lexer layer with zero new
   dependencies**, while remaining entirely under our control. The three escape decoders
   `scan_string` / `scan_char` / `push_fstring_escape` are merged into a **single**
   `decode_escape(lexer, &mut String, EscapeMode)`, and the four radix scanners are merged into a
   **single** `scan_radix_number(lexer, Radix, String)`. This is a purely mechanical refactor,
   judged by C5's “identical AST snapshots + identical diagnostics.”
2. **A (`logos`) has real capabilities**—it can converge escape decoding and number scanning to one
   implementation each. **However, it cannot solve nested f-string compilation**, which is the most
   important lexer-layer defect. Introducing another dependency would also change `Literals`' error
   type (the `InvalidEscape` / `InvalidNumber` variants of `LexError` would need to be remapped),
   which would **directly violate C5's “identical diagnostics” criterion** unless an additional
   adapter layer were written—and that would introduce yet another manual synchronization point.
3. **B (handwriting a DFA with `regex`) is rejected**: it requires a handwritten state machine, with
   workload comparable to A but far less controllability. Since the choice is between A and B, A
   must logically be selected; and since this document advocates C first, there is no reason to
   select B.

> **Design judgment (not a verified fact)**: A may be the better long-term form (a declarative token
> table is itself an enforced “change one location” mechanism). However, its migration cost and
> conflict with the “identical diagnostics” criterion make it unsuitable for this C5 change. If A is
> adopted later, it should be a separate proposal, using the test-revival results in this document
> as its safety net.

#### Nested f-String Compilation Must Be Handled Explicitly

Regardless of whether A or C is selected, nested compilation must be solved. **Position: eliminate
runtime nested `tokenize()` calls and instead produce the result in a single lexical pass.**

Specifically: when `scan_string` encounters the `f"` prefix, it should **within the same lexical
scan** record interpolation content as `FStringSegment::RawText(String)` while **not** recursively
calling `tokenize()`. The actual tokenization and parsing of interpolations should be deferred until
the parser first needs the f-string node, and should:

- **be completed in one pass** (for N interpolations, perform one tokenization of the interpolation
  section and cache the result as `Vec<Vec<Token>>`), reducing N+1 passes to 1;
- **have span mapping determined during the lexical phase** (recording each interpolation's absolute
  offset in the source file), rather than relying on the relative semantics of `Point`.

This change is **independent of the paradigm choice** and should be performed even if A is not
adopted.

### Syntax: Unambiguous Language Surface + a Single Declarative Precedence Table

**Target form**: the parser has only one Pratt implementation; binding powers and operator
attributes are declared only in one declarative table; the language surface itself is unambiguous,
so “adding a binary operator” requires changing only the table, SPEC, and tests.

**Language surface (converged on 2026-11-25)**: SPEC syntax §2.8 / §2.9 / §2.10 / §3.1 / §3.2.1
agrees with the implementation—

- match branch arrows are `->` (`=>` belongs only to lambda), and branches are separated by newlines
  or `,`;
- statements are separated by newlines or `;`; adjacent statements without a separator are a syntax
  error (E0012);
- destructuring is written only as `(a, b) = e`; the bare-identifier form is not syntax;
- both the bare single-parameter lambda `x => e` and the parenthesized form exist.

**Precedence table**: `pratt/precedence.rs` is the sole declaration point—`INFIX_OPS` (27 lines = 25
single-token + 2 two-token operators) and `PREFIX_OPS` (6 lines) provide the token, left and right
binding powers, `ast::BinOp`, and parsing strategy (`Binary` / `Assign` / `Shift` / `In` /
two-token) line by line. `nud.rs` / `led.rs` only construct and dispatch; they do not hold
operator-level binding powers. `parse_assign` also obtains the operator from the table.

**Two `BinOp` representations**: the correspondence between `ast::BinOp` and
`types::const_data::BinOp` is derived from the table's `op` field. The sole production mapping point
is `types/eval/const_eval.rs::convert_ast_binop`; on the test side,
`pratt/tests/operator_sources.rs` uses a cross-validation table to check each operator and
exhaustively enumerate the variants, preventing the two representations from drifting apart.

**Equivalence criteria**: full C5—regenerate corpus differentials and IR snapshots in the same
batch, and compare diagnostic code + span entry by entry. Existing precedence defects (the levels of
`as` and `*`, `as` target types swallowing subsequent expressions, and the levels of `==` / `!=`
relative to comparisons) are semantically corrected through the A/B/C dispatch migration: reproduce
the red-state proof at the parent revision, and permanently place green-state assertions in
`parser/tests/associativity.rs`.

**Boundary**: no syntax generator is introduced; lexing remains handwritten. Error recovery
(`synchronize()` / `Expr::Error` / `StmtKind::Error`) is outside this change's scope.

### Handling of `parse_assign_after_target`

**Position: split it into 8 named functions, with the original function body doing nothing but
dispatch.**

A 507-line function with 8 responsibility sections forces every local change to be located within
500 lines. The target form after the split is:

| Extracted function             | Responsibility                                           | Approximate lines | Ownership                                                                               |
| ------------------------------ | -------------------------------------------------------- | ----------------- | --------------------------------------------------------------------------------------- |
| `probe_old_function_syntax`    | Legacy-syntax detection                                  | 36                | **Deleted in this document**                                                            |
| `resolve_annotation_ambiguity` | Annotation disambiguation (three-level nested lookahead) | To be verified    | This document (substantially shortened after extracting a standalone lookahead utility) |
| `check_declaration_legality`   | Declaration legality                                     | To be verified    | This document                                                                           |
| `apply_semantic_side_effects`  | Semantic side effects                                    | To be verified    | **03-type-unification.md** (including the hard-coded `"Terminates"` at `498-509`)       |
| `parse_type_body`              | Type-body parsing fallback                               | To be verified    | This document                                                                           |
| `rebuild_lambda_params`        | RFC-010 lambda signature parameter reconstruction        | To be verified    | This document                                                                           |
| `parse_meta_type_def`          | MetaType definition                                      | To be verified    | This document                                                                           |
| `parse_plain_init`             | Ordinary initialization                                  | To be verified    | This document                                                                           |

Supporting change: converge the 5 occurrences of “skip balanced parentheses” (4 in
`declarations.rs` + `statements/types.rs:663`) into a single `ParserState` method named
`skip_balanced_parens()`.

**Net effect (design judgment)**: 507 lines → 8 single-responsibility functions + 1 lookahead
utility; lookahead code drops from 48 lines to approximately 12; after moving type-layer logic out
(approximately 80 lines), the portion actually owned by this document is approximately 300 lines.

### Dead Code Cleanup (C6, No Equivalence Criteria Required)

According to C6 as defined in 07-equivalence-oracle.md (“pure deletion; no equivalence criteria
required, only confirmation that there are no references”):

| Cleanup item                                     | Location                                   | Lines | Prerequisite                                                                                                             |
| ------------------------------------------------ | ------------------------------------------ | ----- | ------------------------------------------------------------------------------------------------------------------------ |
| `Precedence` enum                                | `precedence.rs:35-94`                      | 60    | **Must simultaneously handle** `pratt/tests/precedence_inline.rs` (the sole referrer, itself an orphan)                  |
| `PrecedenceContext` struct                       | `precedence.rs:98-133`                     | 36    | Same as above                                                                                                            |
| 6 zero-reference constants from the first ladder | `precedence.rs:8-13`, `:11` (comment only) | 6     | Zero production references; delete directly                                                                              |
| `BP_RANGE`                                       | `precedence.rs:22`                         | 1     | Zero production references (survives only in the comment at `led.rs:157-159`); first change `..` to use a named constant |
| `skip_old_function_syntax`                       | `declarations.rs:120-122`                  | 3     | Empty function; delete its call site at `declarations.rs:725` at the same time                                           |
| `is_old_function_syntax`                         | `declarations.rs:82-117`                   | 36    | See below                                                                                                                |
| `declarations.rs:145-167`                        | Same file                                  | 23    | Same as above                                                                                                            |
| Raw magic number `(6,7)`                         | `led.rs:40`                                | —     | Promote to the named constants `BP_RANGE_L` / `BP_RANGE_R`                                                               |
| Raw magic number `(11,1)`                        | `led.rs:85`                                | —     | Promote to `BP_LAMBDA_L` / `BP_LAMBDA_R`                                                                                 |
| Raw magic number `12`                            | `nud.rs:1041`                              | —     | Promote to `BP_PATTERN_PROBE`, and **record in a comment that it was found experimentally**                              |

> **Note**: `BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST` / `BP_HIGHEST` are live
> constants in the `precedence.rs` table and are maintained with that table. Phase 0 deletes only
> the `Precedence` enum and `PrecedenceContext`, not these constants.

**Handling of `is_old_function_syntax`**: it is a still-running “reject removed syntax” gate
(`declarations.rs:689`). The prerequisite for deleting it is proof under C5 that the diagnostic code
and span remain unchanged—this requires measuring `f(Int) -> Int = x => x` before and after
deletion. The current implementation must be retained until this has been measured.

### Test Reconstruction

**This is the first priority and must precede any paradigm change.**

**Phase 1: revive `lexer/tests/`.** This requires **two changes**, not one:

1. Add `#[cfg(test)] mod tests;` to `src/frontend/core/lexer/mod.rs` after `:106`.
2. Add `mod lexer_mod;` and `mod symbols;` to `src/frontend/core/lexer/tests/mod.rs` (otherwise
   those 159 lines still do not run).

**Phase 2: handle the 7 empty shells.** The key constraint is that statements such as
`pub use xxx::*;` in `tests/mod.rs:28-38` **produce no compilation error or warning when referring
to an empty module**. After wiring succeeds, CI will show “all tests pass” even though the seven
modules `basic` / `comments` / `delimiters` / `errors` / `keywords` / `operators` / `debug_lexer`
contain **not a single assertion**. **This creates the false impression that the lexer layer is
covered**, which is more dangerous than not wiring it at all. Options:

| Option                   | Action                                                                                            | Assessment                                                                                                                                       |
| ------------------------ | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Delete (recommended)** | Delete the 7 empty-shell files + corresponding `mod` declarations + corresponding `pub use` lines | **Clean.** The only value of an empty shell is “to fill it in later,” and `literals.rs` / `rfc004_lexer.rs` already cover those responsibilities |
| Populate                 | Write real assertions for each empty shell                                                        | The content of 7 files is unknown, and **what should be tested cannot be verified** (unverified)                                                 |
| Retain + mark            | Retain them, but add `// TODO` and a CI count warning                                             | Creates the false impression of coverage; **rejected**                                                                                           |

**Deletion is recommended.** At the same time as the dead-code cleanup, delete the entire `pub use`
re-export block in `tests/mod.rs:28-38`. It existed to support a nonexistent re-export design and
was precisely what concealed the empty shells.

**Phase 3: add associativity test cases.** Add `parser/tests/associativity.rs`, using only the
public entry points `parser::parse` / `parse_with_probe` to assert **language-level AST shapes**.
The cases do not reference Pratt internals (binding-power constants, the `pratt` submodule path, or
`ParserState`), and are therefore decoupled from Pratt internals. They protect C5's equivalence
surface, “the AST shape of valid programs remains unchanged”:

- for each pair of adjacent levels, write one minimal expression and assert its associativity
  direction (for example, `a - b - c` → `(a-b)-c`; see SPEC syntax §2.2 for the level and
  associativity columns);
- add one case each for `..` (`a..b..c` → `(a..b)..c`, and `0..n+2` has an upper bound that consumes
  the addition), right-greedy `=>` bodies, right-associative assignment, `?` and call-chain
  suffixes, and pattern `|` chain collection. The `..` and `=>` binding-power pairs are the two
  easiest omissions in this migration;
- **do not use “binding powers strictly increase within a level, with no duplicates” as a gate
  assertion**: under coding-rules 7.1, a correct implementation that reorders the numeric values
  within a level would turn red. This would freeze an implementation choice and can only serve as
  characterization. The level relationships are protected by the two groups of language-level AST
  shapes above.

**Phase 4: add literal error-path test cases.** Add a case for each of the four categories in the
uncovered-path table: overflow in all four radices, the branch that continues consuming after
`checked_mul`, `scan_leading_dot` as a whole, and invalid `\x` / `\u` escapes.

**Phase 5: delete `precedence_inline.rs`** (along with the dead code), and add wiring self-check
assertions to `parser/tests/wiring.rs` (`mod` ↔ file, no orphans) to prevent recurrence.

### How Many Locations Must Change When Adding an Operator: Before and After

| #   | Current state                                                                 | Current enforcement                                 | Target                                             | Target enforcement                               |
| --- | ----------------------------------------------------------------------------- | --------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------ |
| 1   | `lexer/state.rs:21` `keyword_from_str` gains a match arm (keyword form only)  | None                                                | 1 row in the operator declaration table            | Compile time                                     |
| 2   | `lexer/tokens.rs:81-162` `TokenKind` gains a variant                          | Compile time                                        | **Generated from the table**                       | Compile time                                     |
| 3   | `pratt/precedence.rs:6-17` and `22-31` choose one ladder and add BP constants | None                                                | **Generated from the table**                       | Compile time (within-level uniqueness assertion) |
| 4   | `pratt/led.rs:30-88` `infix_info` gains an arm                                | Compile time (exhaustive)                           | **Generated from the table**                       | Compile time                                     |
| 5   | `pratt/led.rs:116-136` `parse_binary` gains an operator-mapping arm           | Compile time (exhaustive)                           | **Generated from the table**                       | Compile time                                     |
| 6   | `ast.rs:191-213` `BinOp` gains a variant                                      | Compile time                                        | **Generated from the table**                       | Compile time                                     |
| 7   | New symbolic character: `tokenizer.rs:218` `next_token_inner`                 | None                                                | **Generated from the table**                       | Compile time                                     |
| 8   | `const_data.rs:234` `const_data::BinOp` gains a variant                       | **None (cross-enum; the compiler cannot catch it)** | **Generated from the same source as `ast::BinOp`** | Compile time                                     |
| 9   | Sites in 17 downstream production files relying on `matches!` / `_` fallbacks | **None (silent)**                                   | Generated accessors                                | Compile time                                     |

**Summary:**

| Stage                                | Manual change locations                                                                                        | Automatically generated locations |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| Current state                        | **11–12** (6–7 within L2 + approximately 5–6 downstream production files that must be synchronized)            | 0                                 |
| Target (brand-new symbolic operator) | **1–2** (1 row in the operator declaration table; add 1 row to `keyword_from_str` if it uses the keyword form) | 7–8                               |
| Target (reuse an existing token)     | **1**                                                                                                          | 6–7                               |

All 1–2 target locations are **declarative data rows**, not logic code—the review cost drops from
“reasoning about the semantics of each `match` arm” to “reading one declaration.”

## Detailed Design

### Interface Boundaries with the Type System

**Boundary declaration (important)**: convergence of `ast::Type` (26 variants, `ast.rs:427-541`),
elimination of parallel type representations, and ownership of `is_type_param_annotation` /
`name_used_as_type` **all belong to [03-type-unification.md](03-type-unification.md)**. This
document handles only three interfaces directly related to the frontend paradigm:

**Interface 1: the relationship between `const_data::BinOp` and `ast::BinOp`.** This belongs to
**this document**, because it is a direct component of the change surface for “adding an operator.”
Handling: **generate both enums from the operator declaration table** (or generate one and derive
the other), eliminating the import aliases at `const_eval.rs:19` / `ir_gen.rs:2317`. The reason this
belongs to this document rather than 03 is that it is an L2 artifact copied in parallel by L3, not
an issue with type representation itself.

**Interface 2: the hard-coded `"Terminates"` at `declarations.rs:498-509` and the call to
`typecheck::operator_interfaces::spec()`.** This belongs to **03-type-unification.md /
02-stage-contract.md** (eliminating the parser → typecheck reverse dependency, RFC-039 routing table
C row 1). This document isolates this code into `apply_semantic_side_effects` during the function
split as a handoff point, but does not change its contents.

**Interface 3: whether an operator's precedence level needs type-layer information.** It does not
currently—the `infix_info` function is purely syntactic. **Design judgment**: after the precedence
table is introduced, this property should be preserved, and the operator declaration table **must
not contain any type-related fields**; otherwise L2 would depend on L3 again, violating RFC-039's
dependency-direction rules.

### Runtime Behavior

**Target: runtime behavior remains bit-for-bit identical.** Under C5 as defined in
07-equivalence-oracle.md, the third layer (end-to-end corpus differential) compares exit codes and
stdout/stderr for 293 `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx`.

The three **identified runtime impacts** must be handled explicitly:

| Change                                                                      | Runtime impact                                     | Handling                                                                                  |
| --------------------------------------------------------------------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Merge f-string interpolation into 1 tokenization pass                       | **Performance improvement**, with unchanged output | Measure the time savings and record them                                                  |
| Operator table generates BP values / merging and reordering the two ladders | **May change associativity**                       | **Must write equivalence cases for every pair of levels** (Test Reconstruction · Phase 3) |
| Delete `is_old_function_syntax`                                             | Diagnostic code/span for legacy syntax may change  | Use a corpus differential to prove they remain identical                                  |

**Explicit non-goals**: do not change the **semantics** of operator precedence. BP numbering may be
reordered to eliminate dead code and collisions, but relationships such as “multiplication binds
more tightly than addition” **must remain unchanged**.

### Compiler Change List

File by file, with line numbers. C6 cleanup (Phase 0, independently committable; **8.0.1 / 8.0.2
were executed on 2026-11-22; the line numbers below refer to the tree before execution, and the
final state is recorded in the commit message for task 8.0**):

| File                                                        | Line                                  | Change                                                                                                                  |
| ----------------------------------------------------------- | ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/parser/pratt/precedence.rs`              | `8-13`, `11`                          | Delete the 6 zero-reference constants from the first ladder                                                             |
| Same                                                        | `22`                                  | Change `BP_RANGE` to named `..` binding powers (synchronize `:40`), or delete it                                        |
| Same                                                        | `35-94`                               | Delete the `Precedence` enum                                                                                            |
| Same                                                        | `98-134`                              | Delete the `PrecedenceContext` struct                                                                                   |
| Same                                                        | `6-17`, `22-31`                       | Retain live constants and merge them with the second ladder into conflict-free within-level numbering                   |
| `src/frontend/core/parser/pratt/led.rs`                     | `33`                                  | Repoint `BP_ASSIGN` to the reordered assignment-level constant                                                          |
| Same                                                        | `40`                                  | `(6,7)` → `BP_RANGE_L` / `BP_RANGE_R`                                                                                   |
| Same                                                        | `75`, `77`, `79`, `83`                | Repoint `BP_CALL` to the reordered postfix-level constant                                                               |
| Same                                                        | `81`                                  | Repoint `BP_CAST` to the reordered cast-level constant                                                                  |
| Same                                                        | `85`                                  | `(11,1)` → `BP_LAMBDA_L` / `BP_LAMBDA_R`                                                                                |
| `src/frontend/core/parser/pratt/nud.rs`                     | `33`, `36`, `84`, `102`, `228`, `248` | Repoint `BP_UNARY` to the reordered prefix-level constant                                                               |
| Same                                                        | `39-70`                               | Repoint `BP_HIGHEST` to the reordered highest-level constant                                                            |
| Same                                                        | `1019`                                | `parse_expression(12)` → `parse_expression(BP_PATTERN_PROBE)`, and add a comment explaining the provenance of the value |
| `src/frontend/core/parser/statements/declarations.rs`       | `85-87`                               | Delete `skip_old_function_syntax`                                                                                       |
| Same                                                        | `695`                                 | Delete its call site (deletion of `is_old_function_syntax` is covered in Phase 2)                                       |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs` | Entire file                           | Delete (the orphan file that is the sole referrer to the dead code)                                                     |

Supporting renames (the connected surface of the BP merge, approximately 89 locations):
`parser/mod.rs:113`, 8 locations in `statements/control_flow.rs`, `statements/declarations.rs:19` /
`287` / `577` / `705` / `785` / `821` / `940` / `972`, `statements/functions.rs:9` / `:107`,
`statements/bindings.rs:170`, `statements/types.rs:16` / `:782` / `:794`, `pratt/led.rs:99` / `:227`
/ `:315` / `:321` / `:409`, `pratt/nud.rs:200` / `:268` / `:418` / `:471` / `:478`.

Test revival (Phase 1, independently committable):

| File                                                 | Line                | Change                                                                   |
| ---------------------------------------------------- | ------------------- | ------------------------------------------------------------------------ |
| `src/frontend/core/lexer/mod.rs`                     | `167-168`           | Add `#[cfg(test)] mod tests;`                                            |
| `src/frontend/core/lexer/tests/mod.rs`               | `12-18`             | Add `mod lexer_mod;` and `mod symbols;`                                  |
| Same                                                 | Entire file         | Delete the `mod` declarations and `pub use` lines for the 7 empty shells |
| Same                                                 | Entire file         | Delete the `pub use ... ::*;` re-export block (`28-38`)                  |
| `src/frontend/core/lexer/tests/`                     | 7 empty-shell files | Delete the files                                                         |
| `src/frontend/core/parser/tests/wiring.rs`           | New                 | Add wiring self-check assertions (`mod` ↔ file, no orphans)              |
| `src/frontend/core/parser/pratt/tests/precedence.rs` | `6-13`              | Replace the no-op assertion with real associativity assertions           |

Paradigm changes (Phases 2–4):

| File                                                           | Change                                                                                                                                                                                                                                     |
| -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `src/frontend/core/lexer/literals.rs`                          | Merge the four radix scanners into `scan_radix_number(lexer, Radix, String)`; merge the three escape decoders into a single `decode_escape(lexer, &mut String, EscapeMode)`; merge `scan_multi_line_string` with `scan_fstring_multi_line` |
| `src/frontend/core/parser/pratt/nud.rs:367` / `:398`           | Remove runtime nested `tokenize()` calls; produce the result in one lexical pass                                                                                                                                                           |
| `src/frontend/core/parser/pratt/led.rs:30-88` / `nud.rs:27-76` | Replace the two handwritten tables with generated mapping tables                                                                                                                                                                           |
| `src/ast/mod.rs:194-218`                                       | Generate `BinOp` and `const_data::BinOp` from the same source                                                                                                                                                                              |
| `src/frontend/core/types/const_data.rs:290`                    | Same as above                                                                                                                                                                                                                              |
| `src/frontend/core/parser/statements/declarations.rs:101-620`  | Split into 8 functions + `ParserState::skip_balanced_parens()` (change the 4 locations at `61-70`/`112-120`/`156-164`/`186-194` to calls)                                                                                                  |
| `src/frontend/core/parser/parser_state.rs`                     | Add `skip_balanced_parens()` (`synchronize()` at `:330` remains unchanged)                                                                                                                                                                 |

**Files with no changes in this document**: the **bodies** of `src/middle/core/ir_gen.rs`,
`src/frontend/core/typecheck/**`, `src/backends/**`, and `src/frontend/core/formatter/**`. They
change only when the “generated accessors” replace `matches!` macros, and those changes are
mechanical replacements.

### Backward Compatibility

Error recovery is unchanged in this round. Three recovery contracts must be preserved:

**Contract 1: `ParserState::synchronize()` (`parser_state.rs:170-186`).** After statement parsing
fails, it skips tokens forward until a synchronization point. **The C5 criterion requires retaining
it and requires its triggering timing and skipped-token set to remain exactly the same.** The
function's call sites and synchronization-point set remain unchanged.

**Contract 2: `Expr::Error` (`ast.rs:1048`, consumed at `pratt/mod.rs:72`) and `StmtKind::Error`
(constructed at `parser/mod.rs:50`).** These two placeholders allow the parser to continue
constructing a “partial AST” after an error, with downstream code skipping the `Error` branch. **The
variants must be retained, and their positions in downstream matches must also be retained**—if
downstream code places `Expr::Error` in a wildcard branch, the error will be silently swallowed.

**Contract 3: diagnostic code, span, and ordering.** The comparison rules for the third layer in
07-equivalence-oracle.md are “sort the diagnostic list by `(code, span.file, span.line)`; **message
text does not participate in comparison**.” This gives this document some latitude over wording, but
**code and span are immutable**.

**Special note on f-strings**: the interpolation refactoring changes spans from “relative to the
interpolation text” to “absolute offsets in the source file.” To satisfy Contract 3, **spans must be
recorded as absolute offsets during the lexical phase** (the f-string span decision)—diagnostic
`span.file/line` values inside interpolations must not change as a result of this refactoring.

> **Handling**: before Phase 2, establish a baseline snapshot for “diagnostic spans inside f-string
> interpolations,” then compare them entry by entry after the refactoring. Any `span.file/line`
> discrepancy is an implementation defect and must be fixed; there is no option to “accept a span
> change.” (If measurement proves that the original interpolation spans were already incorrect, the
> baseline-establishment phase will expose that. It is an independent pre-existing defect and must
> be fixed separately, without being included in this phase or used as a reason to relax the
> criterion.)

## Implementation Essentials

This document corresponds to five phases. **Each phase can be committed and rolled back
independently.** Phases 0 and 1 are C6 and test revival and require no equivalence criteria; Phases
2–4 are C5 and are governed by the criteria throughout.

| Phase | Content                                                                                                                                                | Category | Acceptance criteria                                                                                                                        | Rollback point                            |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| **0** | Dead-code cleanup (`Precedence` enum + `PrecedenceContext`, 96 lines)                                                                                  | C6       | `cargo build` passes; `cargo clippy` introduces no new warnings                                                                            | Single commit; `git revert` is sufficient |
| **1** | Test revival and completion                                                                                                                            | —        | The lexer layer actually runs tests in ≥ 5 files / 629 lines; the 7 empty shells are deleted; associativity cases are **red before green** | Single commit                             |
| **2** | Lexer deduplication + elimination of nested f-string compilation                                                                                       | C5       | Identical AST snapshots + identical diagnostics + identical behavior; `literals.rs` shrinks by approximately 500 lines                     | Committed separately from Phase 3         |
| **3** | Syntax surface + precedence convergence (canonical SPEC form, single `pratt/precedence.rs` table, cross-validation of the two `BinOp` representations) | C5       | Zero drift in corpus differentials and IR snapshots; diagnostic code+span unchanged; D1–D3 are red before green                            | Independent commit                        |
| **4** | Split `parse_assign_after_target`                                                                                                                      | C5       | The function only dispatches; `skip_balanced_parens` has a single implementation                                                           | Independent commit                        |

**Internal dependency order in this document**: Phase 1 **must precede** Phases 2/3/4—“refactor
first, add tests later” is a pitfall this project has already encountered. Phases 3 and 4 are
separate commits.

**One clarification for Phase 0**: `BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST` /
`BP_HIGHEST` are level constants in `precedence.rs` and belong to the precedence table. Phase 0
deletes only the `Precedence` enum and `PrecedenceContext` (96 lines, zero production references).

**How the criteria are executed**: see [07-equivalence-oracle.md](07-equivalence-oracle.md) for the
definitions of the three criterion layers and the regression gate. **Everything follows the complete
C5, including diagnostic code+span. There are no relaxations whatsoever.**

**Scope limitation**: this document **does not include** a `logos` migration (lexing remains
handwritten + deduplicated). The syntax surface and precedence-table convergence are included; see
“Syntax: Unambiguous Language Surface + a Single Declarative Precedence Table.”

## Key Decisions and Rationale

### Three Selected Decisions

| Decision                         | Resolution                                                                                                                                | Rationale                                                                                                                                                                                                                                                                      |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Lexer approach                   | Adopt “retain handwritten code + enforce deduplication”; list `logos` as a conditional fallback                                           | Eliminates approximately 500 lines of duplication with zero new dependencies; `logos` changes the `LexError` error type and cannot solve nested f-string compilation                                                                                                           |
| **Syntax approach**              | Retain Pratt; converge binding powers and operator attributes into a single table in `pratt/precedence.rs`; introduce no syntax generator | The single table is the sole declaration point, so “adding a binary operator” requires changing only the table + SPEC + tests; the two `BinOp` representations are derived from the same table's `op` field and cross-validated; the error-recovery contract remains unchanged |
| Ownership of `const_data::BinOp` | This document                                                                                                                             | It is a direct component of the change surface for “adding an operator”; it is handled separately from `ast::Type` convergence (03)                                                                                                                                            |

### Delivery Form

- Binding powers and operator attributes are declared in exactly one place: `pratt/precedence.rs`;
  `nud.rs` / `led.rs` only construct and dispatch.
- `parse_assign` / `parse_call` obtain operator trees from the table rather than hard-coding them at
  call sites.
- The two `BinOp` representations are derived from the table's `op` field, then cross-validated and
  exhaustively enumerated in tests.
- The language surface converges to the canonical SPEC form, with the corpus and documentation
  migrated in the same batch.
- Equivalence is guaranteed by full C5: corpus differentials, IR snapshots, and diagnostic code +
  span.

## Known Limitations and Risks

### Design Risks

- **The operator table is a new “thing that must be maintained.”** It changes “modify 11 locations”
  into “modify 1 location + maintain a table.” **If the table's fields are poorly designed, it will
  become a new centralized maintenance burden.** This is the primary risk of the approach, mitigated
  by protecting every column of the table with compile-time assertions.
- **The risks of renumbering BP values are asymmetric.** Merging the two ladders requires renaming
  approximately 89 production references. If any location is missed, **associativity will change
  silently**—there will be no error, only a different expression parse result. This is the silent
  regression most likely to be introduced by this document and must be covered by Phase 1's pairwise
  associativity cases.
- **The C5 criteria cost is high in Phases 2–4.** Using all three criterion layers means every phase
  must run the full corpus (293 `.yx` files) + AST snapshots + diagnostic comparison. This makes
  every commit in Phases 2–4 relatively heavy.
- **The f-string span change may not be entirely avoidable.** See “Backward Compatibility”; one
  known behavior change may need to be accepted and the baseline updated.

### Open Questions

>

## Verification Record

All code facts in this document were verified through **direct disk reads**. The verification method
was to use the `read` tool to read the target file's line ranges directly; line counts were obtained
with `Get-Content`; reference surfaces were scanned repository-wide with the `grep` tool and
classified as production / test / orphan. **`cargo test` / `cargo build` were not used**—this is a
pure document, and criteria execution belongs to the implementation phase.

### Item-by-Item Measurement Results

| Verified item                                     | Measured result                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Total lines in `literals.rs`                      | **1568**                                                                                                                                                                                                                                                                                                             |
| Total lines in `tokenizer.rs`                     | **554**                                                                                                                                                                                                                                                                                                              |
| `next_token_inner` line number                    | **`:218`**                                                                                                                                                                                                                                                                                                           |
| Four radix-scanner line ranges                    | `77-161` (85 lines) / `164-247` (84) / `250-333` (84) / `336-516` (181)—matches the table in this document                                                                                                                                                                                                           |
| Three escape decoders                             | `694-827` (134 lines) / `1015-1141` (127 lines) / `push_fstring_escape:1374`—matches the table in this document                                                                                                                                                                                                      |
| `scan_leading_dot`                                | `519-635`, **117 lines**                                                                                                                                                                                                                                                                                             |
| `Expr` variant count                              | **22** (including `Error`), `ast.rs:16-163`                                                                                                                                                                                                                                                                          |
| Number of files in `lexer/tests/`                 | **14** (including `mod.rs`)                                                                                                                                                                                                                                                                                          |
| Orphaned real-test line count                     | **629** (222+167+89+81+70); the 90-line `fstring.rs` is already wired and running through `#[path]`, so it is not counted as orphaned                                                                                                                                                                                |
| Changes required to revive `lexer/tests/`         | **Two**: add `mod tests;` to `lexer/mod.rs`, **and** add `mod lexer_mod;` `mod symbols;` to `tests/mod.rs`. Adding only one leaves the latter 159 lines not running                                                                                                                                                  |
| Dead code in `precedence.rs`                      | **96 lines** (`Precedence` enum `35-94` + `PrecedenceContext` `98-133`), with zero production use—**confirmed**; however, its sole external referrer, `precedence_inline.rs` (95 lines / 6 tests), is itself an orphan—**deleting the dead code requires deleting that file at the same time**                       |
| Line counts of the 7 empty shells                 | 1–3 lines each (`debug_lexer.rs` has 1 line, the others 3)                                                                                                                                                                                                                                                           |
| Shape of the blank-line residue                   | **3 consecutive blank lines between each field, spanning 11 lines** (`777-787` / `1098-1108`)                                                                                                                                                                                                                        |
| `pratt/tests/precedence.rs` line count            | **13**, with the only assertion being `assert!(bp_lowest < bp_highest)`                                                                                                                                                                                                                                              |
| The 4th occurrence of “skip balanced parentheses” | `224-233`                                                                                                                                                                                                                                                                                                            |
| Downstream change surface                         | **17 production files** match `BinOp::` (repository-wide: **534 matches / 47 files**)                                                                                                                                                                                                                                |
| Whether `src/backends/` consumes `BinOp`          | **No**—`src/backends/` has **zero matches** for `BinOp` or `ast::`; the interpreter consumes IR / bytecode and never sees the AST                                                                                                                                                                                    |
| “Can a missed update go completely unnoticed?”    | **Must be tiered**: a missed arm in an exhaustive `match` **is detected by the compiler**; the silent cases are `matches!` macros, `_` fallbacks, and **cross-enum** updates. This document expresses the findings in those measured tiers                                                                           |
| `matches!` blocks in `const_data.rs`              | `263-288` (the `is_arith` / `is_comparison` / `is_logical` / `is_bitwise` function range)                                                                                                                                                                                                                            |
| `impl Display for BinOp`                          | Starts at `291`; 18-arm exhaustive match with no `_` fallback                                                                                                                                                                                                                                                        |
| The two functions in `parse_assign_after_target`  | **Not dead code**: both are still called from `declarations.rs:719` / `:725` and form a running “reject removed syntax” gate; moreover, `skip_old_function_syntax` (`120-122`, whose function body contains only one comment) **consumes no tokens after being called** (`:725-726` directly executes `return None`) |
| Second `BinOp` enum                               | `const_data.rs:234` does exist and has **no `From` conversion whatsoever** to `ast::BinOp`, forcing files such as `const_eval.rs:19` / `ir_gen.rs:2317` to use import aliases                                                                                                                                        |
| Re-export block in `lexer/tests/mod.rs`           | Exists (38-line file); `:28-38` contains `pub use ... ::*;`, directly causing the empty shells to masquerade as coverage                                                                                                                                                                                             |

### Three Corrections Made During This Verification Round

The following three points contradict the intuition that “the first BP ladder is dead”; the
measurements take precedence:

1. **The two ladders are intertwined, not “one live and one dead.”** `infix_info` (`led.rs:30-88`)
   itself references 5 constants from the first ladder (`BP_ASSIGN:33`, `BP_CALL:75/77/79/83`,
   `BP_CAST:81`) and 8 constants from the second. Of the first ladder's 12 constants, **only 6 truly
   have zero references** (`BP_LOGICAL_OR` / `BP_LOGICAL_AND` / `BP_EQUALITY` / `BP_TERM` /
   `BP_FACTOR`, plus `BP_COMPARISON`, which survives only in the comment at `declarations.rs:742`);
   the other 6 (`BP_LOWEST` / `BP_ASSIGN` / `BP_UNARY` / `BP_CALL` / `BP_CAST` / `BP_HIGHEST`) have
   approximately **89 production references across 8 files**. Therefore, “delete the first BP
   constants” is not a 12-line C6 deletion; it is a cross-file rename in the C5 category.
2. **The second ladder also has a dead member.** `BP_RANGE` (`precedence.rs:22`) has zero production
   use—`..` uses the raw literal `(6, 7)` at `led.rs:40`, and `BP_RANGE` appears only in the comment
   at `led.rs:157-159`.
3. **The “self-contradictory comment” is at `precedence.rs:33`, not `:11`.** `*:11` is
   `pub const BP_COMPARISON: u8 = 5;`. The comment (_"Precedence rules for the Pratt parser"_)
   describes the zero-reference `Precedence` enum.

Additional correction: `bp_right = bp_left + 1` produces **left associativity** (`a - b - c` →
`(a-b)-c`), not right associativity; `(11, 1)` at `led.rs:85` is the only explicit form in which the
right operand greedily consumes the remainder. There are also collisions beyond the two cross-ladder
collisions: `BP_UNARY=8 == BP_CAST=8` (an internal collision in the first ladder, with both
constants alive) and `BP_RANGE=7 == BP_ADD=7` (an internal collision in the second ladder).

### Unverified Items

The main text marks each of the following as “unverified” at the relevant location:

- The exact number of arms and each binding power in the `prefix_info` table body (`26-75`) in
  `pratt/nud.rs`
- The exact line boundaries of the 8 responsibility sections in `declarations.rs:136-642`
- The complete variant set of `const_data::BinOp` (`const_data.rs:234`)
- Whether `logos` / `regex` are already present in `Cargo.toml` (as transitive dependencies)
- All call sites of `synchronize()` apart from `parser_state.rs:170-186`
- Whether this project is a published library (affecting the risk assessment for removing public API
  surface)

## See Also

### Companion Design Documents from the Same Batch

- [01-routing.md](01-routing.md) — Where to change when adding a feature (functional routing tables
  A/B/C, dependency-direction rules)
- [03-type-unification.md](03-type-unification.md) — Convergence of `ast::Type`; interface
  boundaries with this document
- [04-ssa.md](04-ssa.md) — Another user of the C4/C5 criteria
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — Complete inventory of the 8 orphaned test
  trees
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — Definitions of the C5/C6 categories, the
  three criterion layers, and the regression gate

### Main RFC Text and Related Proposals

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — Overarching
  blueprint; four-layer model, terminology, functional routing tables A/B/C
- [RFC-013 Error Code Specification](../../rfc/accepted/013-error-code-specification.md) —
  Build-time gate for error codes; the enforcement pattern borrowed by this document
- [RFC-010 Unified Type Syntax](../../rfc/accepted/010-unified-type-syntax.md) — Origin of
  `ast::Type`

### Code Location Index

- `src/frontend/core/lexer/literals.rs:77-161` / `164-247` / `250-333` / `336-516` — Four radix
  scanners
- `src/frontend/core/lexer/literals.rs:694-827` / `1015-1141` / `1374` — Three escape-decoding
  implementations
- `src/frontend/core/lexer/literals.rs:519-635` — `scan_leading_dot` (zero coverage)
- `src/frontend/core/lexer/mod.rs:104-106` — The lexer's only test declaration
- `src/frontend/core/lexer/tests/mod.rs:15-25` / `28-38` — Submodule declarations and the `pub use`
  re-export block
- `src/frontend/core/parser/pratt/nud.rs:441-446` — Runtime nested `tokenize()` for f-string
  interpolation
- `src/frontend/core/parser/pratt/nud.rs:896-901` / `1041` — Provenance and use of the magic number
  `12`
- `src/frontend/core/parser/pratt/precedence.rs:6-17` and `22-31` — The two BP ladders
- `src/frontend/core/parser/pratt/precedence.rs:33` / `35-94` / `98-133` — Diverged comment,
  zero-reference enum, and struct
- `src/frontend/core/parser/pratt/led.rs:30-88` — Handwritten `infix_info` table
- `src/frontend/core/parser/pratt/tests/mod.rs:4-6` — Orphaned wiring caused by the missing
  `precedence_inline` declaration
- `src/frontend/core/parser/statements/declarations.rs:719-727` — Legacy-syntax rejection gate and
  its “skip without consuming” defect
- `src/frontend/core/types/const_data.rs:234` — The second operator enum parallel to `ast::BinOp`
- `build.rs:19-55` — Build-time error-code gate; an existing enforcement-mechanism example in this
  repository
- `src/middle/core/tests/bytecode.rs:369-657` — `test_every_opcode_roundtrips_not_silently_nop`, an
  existing “per-item round trip” criterion example in this repository

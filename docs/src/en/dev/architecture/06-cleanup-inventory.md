# Dead Code and Hollow Design Cleanup

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance criteria tiers, and execution phase ordering are covered in the main RFC-039
> text; see the [index of this directory](index.md) for the positioning of each companion document.

## Positioning and Scope

This document provides an inventory of dead code and hollow designs in the YaoXiang repository, the
methods used to identify them, the item-by-item disposition decisions, and the execution order.
There are four categories of cleanup targets:

| Category                                                                 | Size                                                                       |
| ------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| Files that have never participated in compilation                        | 24 files / 2628 lines (of which 23 files / 1081 lines are genuine orphans) |
| Dead code that is compiled but never called                              | 1500+ lines                                                                |
| Design documents describing an architecture that never existed           | Three documents under `docs/src/dev/design/check/`                         |
| Features attached to the default entry point with no tests and no output | 1152 lines under `src/repl/`                                               |

**The authorized scope is “permission to delete outright”** (decision dated 2026-10-03). However,
this document recommends dispositions for several items that are **the opposite of “delete
directly”**—see [Key Decisions and Rationale](#key-decisions-and-rationale).

This document **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
stage contracts (see `02-stage-contract.md`), or criteria design (see `07-equivalence-oracle.md`).
The entire unwired `layers/dispatch.rs` chain recorded in B3 is handled as part of S2.

## Current State

### Three Debt Forms of Dead Code

**Form 1: Placeholder.** The code exists and appears to be doing something, but does nothing.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero call sites** in
  the compiler. It is the “runtime check insertion” mechanism designed in `RFC-027 §4.1`, and is
  **completely unwired**.
- `check_type_equivalence` (`ProofContext` entry point) at
  `src/frontend/core/sema/layers/equivalence.rs:391` is called only by three test modules within the
  crate; it has **been narrowed to `pub(crate)` (1d0b767, P10 S5)**. **Note** that `is_subtype` in
  the same file is used in production by `inference/assignment.rs:17`, so the **entire file cannot
  be deleted**.
- `src/backends/runtime/engine.rs` (1047 lines) is a pure DAG task scheduler whose `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It is **not a second execution backend**—the
  `Executor` trait in `backends/mod.rs:356` currently has only one implementor (the interpreter).
  This point needs clarification because the directory name can be misleading.

**Form 2: Residue.** An upstream decision has been made, but its removal was only half completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) retains six types: `FunctionInstance`
  (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. **The source is clear**: when `RFC-023`
  deprecated the “closure capture model,” it declared that “**roughly 850 lines of code would be
  deleted along with the closure model**.” These 415 lines are the surviving residue from those 850
  lines—**the deletion was only half completed**. **Verification**: A repository-wide word-boundary
  search for these six types produces **zero matches** outside `instance.rs` (including tests). The
  glob re-export in `middle/mod.rs:40`, `pub use passes::mono::instance::*;`, is only pass-through
  and does not constitute consumption.

**Form 3: False Coverage.** This is the most dangerous form because **it makes the repository appear
more reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` has only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nowhere is
`mod tests;` declared**, so the entire 13-file, 686-line subtree under `lexer/tests/` **has never
participated in compilation**.

Seven of these are empty shells (`basic.rs` 3 / `comments.rs` 3 / `debug_lexer.rs` 1 /
`delimiters.rs` 3 / `errors.rs` 3 / `keywords.rs` 3 / `operators.rs` 3, totaling 19 lines and 0
assertions). **629 lines / 55 real tests have never run**:

| File              | Lines   | `#[test]` |
| ----------------- | ------- | --------- |
| `literals.rs`     | 222     | 30        |
| `rfc010_lexer.rs` | 167     | 12        |
| `lexer_mod.rs`    | 89      | 5         |
| `rfc004_lexer.rs` | 81      | 5         |
| `symbols.rs`      | 70      | 3         |
| **Total**         | **629** | **55**    |

(`fstring.rs`, 90 lines / 11 tests, is genuinely compiled, but through the `#[path]` bypass rather
than `mod tests;`; `mod.rs`, at 38 lines, is a declaration file with no assertions.)

**Only one file, with 12 tests, is actually running at the lexer layer, and all of them test only
the raw f-string brace protocol.**

The danger of this class of problem lies in the fact that `cargo test` does not fail—tests that
never ran cannot fail—and CI has no test-count baseline or wiring check.

### Hollow Designs

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “the design was completed but not implemented”; rather, **the
documents describe a different system that never existed**, and they present “a possible future
design” as “a defect in an implemented system.”

## Methodology and Confidence Declaration

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, this method resolves the `mod` /
`pub mod` / `#[path]` declarations in all 509 `.rs` files, constructs a module graph, and performs a
BFS reachability analysis. `include!` targets are assessed separately and are not counted as
reachable.

**This method has known false-positive patterns, and two were actually triggered while this document
was being written:**

1. `Split-Path` returns `\` on Windows, which does not match forward-slash keys → this temporarily
   produced a false report of 499 orphans.
2. **For a non-`mod.rs` file, the submodule directory is `the file's own name/`, not
   `the parent directory/`** → the `mod tests` in `orchestrator.rs` was resolved to
   `src/frontend/module/tests/`, nearly classifying 753 lines of live tests as dead code.

Therefore, **every conclusion was confirmed twice, by both reading the actual file and actually
searching for references**. Items that failed secondary confirmation are not included in this
document.

### Line Count Definition

All line counts in this document were produced with `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by about 5%** (for example,
`manifesto.md` is reported as 658 lines with `-Line`, whereas the actual count is 893). An earlier
round of analysis in this repository produced a low total because of this counting method; the
figures here have been corrected.

### Known Limitations

- **Reachability analysis can only discover “unreachable” code; it cannot discover code that is
  “reachable but meaningless.”** Forms other than Form 2 require item-by-item manual judgment.
- **`pub` items do not trigger Rust's `dead_code` warning**, so zero-call `pub` types must be found
  through searches, which this method does not cover.
- This document does not run the compiler, so all conclusions of the “never ran” variety are static
  determinations.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2628 lines.** `semantic_tokens.rs` belongs to Form 4 (see Section F); the
remaining **23 files / 1081 lines are genuine orphans**.

| Path                                                          | Size                    | Content                                                                       | Basis for determination                                                                                                                                                                                                 |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entire 13-file subtree under `src/frontend/core/lexer/tests/` | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod` declarations; `:104-106` is the only test declaration and uses `#[path]` to point to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| 3 files under `src/frontend/pipeline/tests/`                  | 14 lines                | All are placeholder documentation comments, with 0 assertions                 | The full 740-line `src/frontend/pipeline.rs` contains no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declarations (`Select-String` returns zero matches)                                                             |
| 3 files under `src/package/template/tests/`                   | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | The 7-line `src/package/template/mod.rs` declares only `mod gitignore; mod main_yx;`, with no `mod tests;`                                                                                                              |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                                         |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same as above                                                                 | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                                            |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same as above                                                                 | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                                                    |

**The last three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories whose `mod.rs` files look complete, making them more deceptive than an
entire orphan directory.

Two other files under `lexer/tests/` also fall into the “declared but omitted” category, but they
are already included in the 629 lines in the first row and **are not counted again**: `lexer_mod.rs`
(89 lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod` declarations but no `mod lexer_mod;`)
and `symbols.rs` (70 lines / 3 tests, same issue).

**The real tests that have never run total 1005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay special attention to `precedence_inline.rs`**: it tests the production-zero-use `Precedence`
enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if it were wired up,
it would still be testing a dead path.

Another item hidden among the 23 genuine orphans is
`src/frontend/core/typecheck/tests/semantic_db.rs` (5 lines, 0 tests): `typecheck/tests/mod.rs`
declares 23 test modules but omits this one—the file has been reduced to a single `use` statement
and is pure residue. It should be deleted along with the wiring, or given assertions, when S1
revives the tests.

## B. Dead Code That Is Compiled but Never Called

| #   | Location                                                                                            | Size                | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | --------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                        | 415 lines / 6 types | **Deleted (8571889e0, P10 S2)**: A repository-wide word-boundary search found zero matches outside `instance.rs` (including tests). RFC-023 called for deleting about 850 lines, but only half were removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B2  | `src/frontend/core/sema/inference/types.rs` (formerly `typecheck/inference/types.rs`)               | 36 lines            | `TypeSystem` + **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original note of “four pure functions” was inaccurate). The only reference chain is the `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs` (both pass-throughs), with zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**, along with the two declaration lines                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B3  | Entire chain in `src/frontend/core/typecheck/layers/dispatch.rs`                                    | —                   | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` have zero call sites. The runtime check insertion specified in RFC-027 §4.1 was never wired. Note that it was declared by `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (formerly `typecheck/layers/equivalence.rs:216`) | —                   | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no current production callers” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be retained** (used in production by `inference/assignment.rs:17`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                             | Strategy 2          | Described in its own source as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                    | 96 lines            | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired by `0865d690d`, and `pratt/tests/mod.rs` now declares the module)**: the `Precedence` enum + `PrecedenceContext`. **Its only external referrer is `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—and that test file itself has never been compiled** (`pratt/tests/mod.rs` declares only `led`/`nud`/`precedence`). Therefore, **the two must be deleted together**: deleting only the tests leaves 96 lines of dead code, while deleting only the enum causes the tests to fail to compile                                                                                                                                                                                                                                                                                                                                                                                           |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                    | About 120 lines     | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active gates that reject the old syntax, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) consists of a single comment, `// 旧语法已移除`, but **the function consumes no tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The disposition is to review the behavior together with 05-frontend-paradigm.md (decision on the old syntax: remove it naturally as the grammar is migrated), rather than delete it directly as dead code**                                                                                                                                                                                                                                                                                    |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                   | —                   | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide occurrences are match arms; there are no construction sites. The “no generation point (dead path)” comment at `bytecode.rs:2156` is **accurate** (the encoding branches at `translator.rs:530`/`1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| B9  | `Switch` opcode                                                                                     | —                   | **Completed (7e.1 `92b3229` reclaimed the opcode value and removed the variant)**. `backends/common/opcode.rs` defines it, and it has a variant, `opcode()`/`size()` arms, and a decoding arm, **but there are zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It has been explicitly registered by tests as a known dead path**: `tests/bytecode.rs:1035-1040` contains `WHITELIST: &[&str] = &["SWITCH"]` (the check fails if the difference is non-empty)                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| B10 | `UnaryOp::Not` (bytecode unary logical negation)                                                    | —                   | **Fixed (2026-11-14, issue #562 closed)**. The original defect was that the `opcode` encoding ignored the `op` field (Not and Neg both emitted `I64_NEG`), and the decoder also constructed only `Neg`—the encoding/decoding round trip rewrote logical negation as negation (when `.42` was run directly, `!x` became `-x`; the interpreter's in-memory path happened to produce the correct answer through its Neg-on-Bool compensation arm, so the defect surface was encoding fidelity rather than incorrect current results). The fix was to add a dedicated instruction code `I64_NOT` (0x2C): `opcode` branches on the `op` field + the decoder reconstructs `Not` in a new arm + the translator's `Not` arm emits the new instruction + `opcode_name` is updated; the executor's existing `Not` execution arm connects naturally; the old `.42` behavior of decoding `I64_NEG` remains unchanged. See the commit message for task 3.20.29 for the criteria chain |
| B11 | Four occurrences of `#[allow(dead_code)]`                                                           | —                   | `ownership.rs:36` `ParamOwnership` / `emitter/text.rs:237` `hint_prefix` (both are genuine dead code); `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` (a conservative exemption for an extern binding, **properly retained**); `std/tests/stdlib_docs.rs:250` `docs_path_for` (test helper)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                               | —                   | **Zero production construction sites** (the only construction site manually creates the node in the test at `parser/tests/ast.rs:828`), but it has **12 production consumers + 2 exhaustive arms** (the complete list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, and `layers/termination.rs:752`, plus `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions go through `Expr::Lambda`(`nud.rs:425-429`) + `StmtKind::Assign`(`declarations.rs:462-479`). Deletion belongs to P6 (the 16-item change list in 03 §5.5)                                                                                    |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                             | —                   | The only repository-wide occurrences are consumer arms, with **no construction sites** (the same pattern as B8), and the payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits a no-op `vec![0, 0, 0]` operand placeholder. **Deleted** (both variants + all consuming arms in `normalize`/`verify`/`mono`/`translator` + the resulting loss of the sole callers `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast`); grep finds zero matches for this form in 216 IR snapshots. **The deletion does not affect the language's `as` support**, but makes the existing gap that “`as` semantics are not implemented” more visible ⇒ the gap and its evidence chain are recorded in the commit message for task 6.6.11, and see the note in `docs/src/reference/language-spec/syntax.md` §2.6 on the SPEC side                                                                      |

## C. Hollow Designs

| #   | Object                                                                          | Size                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                   | **Deleted (caebf3f, P10 S3)**: The `CheckSession` it describes (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` have **zero repository-wide matches**. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` internally (the full path); `:46` also references the busy-wait debounce in `command.rs`—**`command.rs` contains neither `Instant` nor `recv_timeout`** (repository-wide, `recv_timeout` appears only in `backends/runtime/tests/facade.rs`)                         |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                   | **Deleted (caebf3f)**: `:37` claims that the placeholder implementations under `traits/` (coherence / impl_check / object_safety / resolution) are incomplete—**the `traits/` directory does not exist** (`Test-Path` = False), and these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates an independent Compiler for each file—**that function does not exist**; it appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                                           |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                   | **Rewritten (caebf3f)**: It was rewritten around the 12-stage table and actual entry points, correcting the two hard errors claiming that it “only performs the first two steps” and “watches incrementally.” Original evidence: `:14` claims that “watch mode rechecks only affected files,” and `:27` claims that “check only performs the first two steps.” In reality: `check_project` also performs vendor consistency checks, project role classification, dead code analysis, and W1006; the `Check` subcommand in `main.rs` has **no `--watch` flag** (all `#[arg]` declarations were checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1037 lines of design / **0 lines of code** | **Status correction implemented (444a9771a, P10 S4)**: RFC-018 was moved back to `draft/` in accordance with its status, and `index.md` plus repository-wide links were synchronized. Original evidence: every AOT match at `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` is **in a comment**. `Cargo.toml` has no cranelift / llvm / inkwell. `:861-876` retains an implementation checklist with every item set to `- [ ]`, yet the status is marked `accepted`                                                                                                                  |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**  | **Status correction implemented (444a9771a)**: Added `impl_status: 'not-started'`; `TRACKING.md` shows “not started.” Original evidence: `028-jit-compiler.md:99-126` requires 6 files under `src/backends/jit/` + `middle/passes/ir_normalize.rs`, **none of which exist**. The status is `draft` (which is more accurate)                                                                                                                                                                                                                                                                                         |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                               | **Deleted (22927b127, P10 S2)**: **Physical evidence**: the filenames correspond precisely to the `ModuleCache` and incremental scheduler described in the C1 design. **Someone created test skeletons according to the design, found that the pipeline had no corresponding implementation, and left them unfinished**                                                                                                                                                                                                                                                                                             |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                          | The references at `util/diagnostic/tests/mod.rs:4` to `//! §6.1: CheckSession 增量检查` and at `mod_tests.rs:4` to `§4.4` / `§5.2` point to this **gitignored planning document** (`.gitignore` contains `superpowers/`). These § references are **archaeological references to an obsolete API**                                                                                                                                                                                                                                                                                                                   |

### Actual Implementation Location of Cross-File Analysis

The cross-file analysis capabilities described by C1-C3 **do genuinely exist**, but under entirely
different paths:

| Component           | Location                              | Lines          |
| ------------------- | ------------------------------------- | -------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439            |
| Resolver            | `src/frontend/module/resolver.rs`     | 195            |
| Role classification | `src/frontend/module/roles.rs`        | 388            |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206            |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1528           |
| **Total**           |                                       | **About 2670** |

Therefore, the disposition for C1-C3 is **not to delete the capability, but to delete the misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### The Disposition of RFC-019 Requires Clarification

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` is **already under the `deprecated/`
directory**, and the residual inspection results are **clean** (`homoicon` has zero repository-wide
matches, and the end of the document contains the honest conclusion that, if the work is ever
restarted, it should begin with proof/prototype experiments rather than from the RFC). **It requires
no additional disposition**—this item is in the authorization inventory, but inspection confirms
that it is already in its terminal state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains 4 files totaling **1152 lines**, with **zero `#[cfg(test)]` and zero
`#[test]`**. Meanwhile, `src/main.rs:440` is `args.command.unwrap_or(Commands::Repl)`—**running
`yaoxiang` without arguments directly enters the REPL**.

| #   | Facts                                        | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed** | It appears only twice under `src/repl/`: its definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code; **the REPL never echoes any evaluation result**                                                                                                                                                                                                 |
| D2  | **No cross-turn state**                      | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` also does not inject historical definitions. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` serves completion only and does not participate in evaluation                                            |
| D3  | **The wrapping syntax appears obsolete**     | `eval.rs:314`/`316` produce `main() -> () = () => { code }` (the old-style `name() -> Ret` function declaration header), whereas the current canonical form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`, and the RFC-007:94 canonical table consists entirely of `name: (a: Type) -> Ret`). **This was not empirically tested by running the compiler; if true, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                           | `mod.rs:454-466` only prints two prompt lines and returns; breakpoints are stored (`mod.rs:319`) but **the interpreter never queries them**                                                                                                                                                                                                                                                                                     |
| D5  | `:history` is a stub                         | `mod.rs:387` prints "not yet implemented"                                                                                                                                                                                                                                                                                                                                                                                       |
| D6  | Duplicates `lib.rs`                          | `eval_code` at `lib.rs:85` and `repl/eval.rs:wrap_code` are **two independent implementations of “automatically wrapping main”**, and their wrapping forms differ                                                                                                                                                                                                                                                               |

## E. Local Cleanup Items

| #   | Location                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists (the current tree has no such directory)**: an empty directory tree at the root. It is almost certain that the string `"undefined"` was mistakenly concatenated into a path somewhere. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                                 |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic path is foreseeable. It should be changed to meaningful fallback output                                                                                                                                                                                                                                                                                                                                               |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **about 60 nearly duplicated lines**, differing only in their dependency source and in two path-dependency skips. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                        |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Old function syntax detection and rejection, about 120 lines. The body of `skip_old_function_syntax`(`:120-122`) consists of a single comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                               |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “Tool Design” sidebar explicitly lists `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1-C3 documentation is deleted, this location must be cleaned up in sync**, or the documentation site will contain 404 links. **Cleaned up (caebf3f)**: the actual behavior at `:413-414` now leaves only `check command` and `Diagnostic System` in the sidebar                                                                                                                                                                                                                |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent widths (f32 × f64)**; there is no `From` / `TryFrom`, and conversions are handwritten and scattered across call sites (`const_eval.rs` / `ir_gen.rs`). The `kind()` at `const_data.rs:44` has a live `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: merge into one definition + add explicit conversions + change `todo!()` to fallback output; assign to P10 (local cleanup items)**. Registered at the P0 gate on 2026-10-06 (criterion A, J=0.56)                                      |
| E8  | Semantically duplicate downstream mappings of `Literal` (Ban 3 A)                                       | There are at least three identical `Literal → MonoType` arms (`inference/expressions.rs`, `checker.rs`, and the deleted `inference/patterns.rs`—the third disappeared with the orphan module removed in #596); `Literal → ir::ConstValue` (19 handwritten cases in `ir_gen.rs`) and `Literal → const_data::ConstValue` (4 handwritten cases in `const_eval.rs`) have no shared conversion point. **Disposition: move the three typecheck-side locations to a shared layer under P6; consolidate the `ir_gen` / `const_eval` side together with the E7 `ConstValue` merge under P10**. Registered at the P0 gate on 2026-10-06 |

### Data Loss: Two Locations, Not Three

The original `impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) had three hardcoded
discards. After the 7e review, there were two genuine losses and one false positive:

| Line (old) | Discarded content                | Review conclusion                                                                                                                                                                                 |
| ---------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Genuine loss**: Persisted with v5 (7e.1)                                                                                                                                                        |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: The field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030/036) ⇒ it is a dead field and is not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: Persisted with v5 (7e.3), with the carrier unified as `MonoType` (7e.4)                                                                                                         |

Criterion: an empty table with no producer is not lost data; it is a dead path (the same criterion
as for dead opcode paths). The `.42` `VERSION` was raised from 4 to 5 in one change covering both
genuine losses (the .42 data-fidelity decision). This section exists only to prevent these locations
from being mistakenly cleaned up as “dead code.”

## F. Do Not Delete, but Mark or Decide

| #   | Object                                                                                                                                                                                                                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**now a real `mod`**: 1553 lines)                                                                                                                                                                                                           | **Not dead code.** It was originally appended to the end of `checker.rs` through `include!` (the repository's only `include!`), and the file **was not declared as any module** (a repository-wide `grep 'mod semantic_tokens'` returned zero matches). It starts directly with `impl TypeChecker {`, has no `use` header of its own, and is the only file under the `checker/` directory. Consequences: it has no module identity, visibility isolation is ineffective, rust-analyzer navigation and symbol search fail, and the toolchain treats it as part of `checker.rs`. At the time, the real size of the `checker` module was 5618+1547 ≈ 7165 lines (now `checker.rs` is 4167 lines + three submodules under `checker/` of 1553/1107/470 lines). **The fix is to convert it to a real `mod`** (clearing the B1 inventory of `check-boundary`), not to delete it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F2  | wasm attributes (both positive and negative attributes on the same line count): the current tree under `src/` contains the literal `wasm32` in **29** files, with **22** containing actual attributes and **7** only mentioning it; `orchestrator.rs` has **10** attributes (4 positive + 6 negative) | **Not dead code.** The wasm target is supported by an **independent shim crate**: `wasm/Cargo.toml:10-11` has `crate-type = ["cdylib"]`, `:18` has `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; `exclude = ["wasm", ...]` at the root `Cargo.toml:3` explicitly shows that it is an independent crate. Looking only at `crate-type = ["rlib"]` in the root `Cargo.toml:31` would lead to a mistaken conclusion that these branches are defensive dead code—**that inference is invalid**. The CI wasm build is at `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), with callers at `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152** lines) can call on the wasm target (`src/lib.rs:151` / `:170` / `:187` gate off `run_file` / `run_project` / `build_bytecode` as a whole). **Cleanup scope has been determined**: four wasm arms are unreachable in the playground runtime scenario but are load-bearing at compile time (their call sites are not gated); six `not(wasm32)` arms are load-bearing on the native side across the three stage tables ⇒ **there are no directly deletable low-risk items**—the item-by-item determination and evidence appear in “F2 Assessment” below (wasm branch decision: delete unreachable items, retain reachable ones) |
| F3  | Column structure of `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                                        | **Implemented (444a9771a)**: `TRACKING.md` gained an “Implementation Status” column, generated by `check_tracking.py` from the frontmatter's `impl_status` (a vocabulary of 5 values, defaulting to `--`, with unknown values displayed verbatim and a WARNING). Original evidence: there was only a “Status” column (document status), with **no “Implementation Status” column**—it **could not express** the error where an RFC is marked complete but the code does not exist. Only 5 of 52 RFCs repository-wide have an `impl_status` field (`027` in-progress, `017`/`014`/`014b` complete, `review/027a` partial). **All 26 accepted RFCs record no implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                                        | **Handled (4.4.1)**: The README now describes the actual call order of `checker.rs::check_module_impl` (refinement traversal `predicate` → `termination` → `ownership` → type-constraint solving), with the line numbers in parentheses taken from the current tree and function names/driver points used as location anchors; it no longer claims that “lower layers do not run after an upper layer fails” (there is in fact no short-circuit); `equivalence` is described according to its true identity as a “shared type-comparison utility + proof entry point used only by tests.” This row is retained only as a record of the completed work and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                               | `:79` places RFC-026a in the “Accepted RFCs” table, but its status column says “RFCs Under Review”; the “RFCs Under Review” section at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                           | **Neither is tracked by git** (`git ls-files` returns empty), and both are excluded by `.gitignore`. **Not a problem**; recorded only to prevent a later audit from mistakenly classifying them as “committed binaries”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                                  | **Implemented (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-leading prefix matcher** (`trim_start().strip_prefix("(\"")` takes the text through the next quote), dependent on the `("E1001", ...)` tuple syntax, and is **not a parser**. Its architecture (`parse` + `validate` + a build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode form (about 30 lines)**. Assign this to follow-up work in 06-cleanup-inventory.md or to a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                           | **Implemented (a2e570c, P10 S6.2)**. There are 80 constants, 0 duplicates, and a range of `0x00..0xE2` (span 227, **144 holes**). The same opcode facts were once expressed in **5 places** (converged into the single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()`(`bytecode.rs:558-646`)/ `size()`(`649-803`)/ `opcode::opcode_name()`(`opcode.rs:120-206`)/ the decoding match(`bytecode.rs:978-2302`)/ 48 `translate_*` functions(`translator.rs:676-1577`). The compiler currently enforces only 2 of these locations (the dispatch table at `backends/.../executor/debug.rs:194` + the exhaustive matches in the `ops/*.rs` function families); a missing location in `opcode()` / `size()` / a decoding arm / an encoder **only crashes when running a `.42` artifact**. The comments in the `size()` table(649-803) contradict the actual encoding (`bytecode.rs:2181-2182`), and there is **no systematic differential test** (80 fully covering differential tests have now been added). Operator semantics follow a third parallel enumeration here (`BinaryOp`/`UnaryOp`/`CompareOp`, `bytecode.rs:70/97/106`, with yet another naming scheme for `Rem`/`Xor`/`Sar`), to be consolidated together with the opcode-generation gate. The target location in the vocabulary is `middle/bytecode/opcode.rs` (migrated with the bytecode-domain consolidation, eliminating the L3→L4 reverse dependency; see 01)                                                   |

### F2 Assessment: Reachability of wasm Attributes in `orchestrator.rs` (Assessment dated 2026-10-18; no cleanup)

**Assessment surface** = the wasm production build (the shim crate built by `wasm-pack`, see the F2
row); **assessment revision** `b5e68b3c9`. This section records only the assessment conclusion and
creates no cleanup commitment (cleanup belongs to P10 / the wasm branches).

#### I. Counting Definition (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current tree's `orchestrator.rs` has **10 wasm attributes** in total = 4 positive
  (`target_arch = "wasm32"`) + 6 negative (`not(...)`).
- The counting definition = **the `#[cfg(...)]` attribute text on the same line**, counting both
  positive and negative forms (this is also the definition used by 02 for “12”); runtime `cfg!(...)`
  macros are not counted—a repository-wide `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'`
  returns zero matches.
- “12” is not a discrepancy; it is **a fact from an older revision**: at `544695ea9` (when the
  RFC-039 design document was first committed), there were 5 positive + 7 negative = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference comes from **a pair of attributes being moved out in their entirety**: `6ec330d22`
  (which reduced `check_project` to a `Program` constructor and deleted a net 252 lines from
  `orchestrator.rs`) moved `role_context`, together with its `not(wasm32)` implementation and its
  `wasm32` stub, **to** `src/driver/helpers.rs:360/394`—as a result, `orchestrator.rs` dropped from
  12 to 10, while the mechanism itself did not disappear.
- The revision-by-revision review (actually executed for this assessment; `6ec330d22` is the old/new
  boundary is shown below):

```console
$ for rev in $(git log --format=%h -20 -- src/frontend/module/orchestrator.rs); do
    pos=$(git show $rev:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]')
    neg=$(git show $rev:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]')
    echo "$rev pos=$pos neg=$neg total=$((pos+neg))"
  done
… b8b3cc3f6 pos=4 neg=6 total=10   # current HEAD side
… 6ec330d22 pos=4 neg=6 total=10
… 5ba52eafb pos=5 neg=7 total=12   # earlier
```

#### II. The Three-Question Definition (Splitting It Up Prevents Misclassifying Load-Bearing Arms as Dead Code)

1. **Compile-time existence**—does the arm participate in compilation under that target?
2. **Runtime reachability**—under that target, is there a call chain originating from the playground
   entry point?
3. **Deletion cost**—would deleting it break compilation for that target (are the call sites
   likewise gated)?

#### III. Assessment Starting Point (Playground Entry Point and Stage Table)

- Entry point: `wasm/src/lib.rs` (now 152 lines), `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` uses `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`;
  `SingleFile | WasmPlayground` appear in the same table): Parsing / Typecheck / DeadCodeAnalysis /
  ProofExecution / IrGeneration / Monomorphization—**excluding** VendorConsistency / Discovery /
  Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### IV. Item-by-Item Assessment (10 Attributes in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated object                                                        | Compiled in the wasm build                  | Reachable in the playground runtime                                                                                                                                                                          | Deletion cost (are call sites gated?)                                                                 |
| --- | ---------------------------- | ------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| 1   | `:271` positive              | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)       | Yes                                         | **No**: The only call site, `src/driver/arms.rs:1195` (the VendorConsistency arm), is not in the playground stage table                                                                                      | High: `arms.rs:1195` is not gated; deleting the arm alone ⇒ the wasm build fails                      |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (`lock_versions` emptied) | Yes                                         | **No**: Call sites are `arms.rs:1221` (the Discovery arm) and `src/driver/helpers.rs:686` (the reference pool `collect_package_refs` for the Check form, called only from the Check branch at `arms.rs:521`) | High: Same as above                                                                                   |
| 3   | `:655` positive              | wasm stub for `member_context` (`:656-659`)                         | Yes                                         | **No**: The only call site is `:404` (inside the function from #2)                                                                                                                                           | High: `:404` is not gated                                                                             |
| 4   | `:753` positive              | wasm stub for `dep_import_surface` (`:754-756`)                     | Yes                                         | **No**: Call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), both rooted at `:468` (`resolve_module_path`, within the BFS of `discover_with_used`)                  | High: Same as above                                                                                   |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                    | No (does not participate in the wasm build) | Not applicable                                                                                                                                                                                               | Load-bearing on native: used at `:678` / `:747`                                                       |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                           | No                                          | Not applicable                                                                                                                                                                                               | Load-bearing on native: VendorConsistency appears in the three stage tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock reading)                   | No                                          | Not applicable                                                                                                                                                                                               | Load-bearing on native: Discovery appears at `program.rs:62/99/114`                                   |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                      | No                                          | Not applicable                                                                                                                                                                                               | Load-bearing on native: call site `:404`                                                              |
| 9   | `:677` negative              | manifest-name reading in `resolve_in_package_root`                  | No                                          | Not applicable                                                                                                                                                                                               | Load-bearing on native: `:544/:547` ← `:468`                                                          |
| 10  | `:745` negative              | native `dep_import_surface`                                         | No                                          | Not applicable                                                                                                                                                                                               | Load-bearing on native: `:671` / `:813`                                                               |

#### V. Conclusions

1. **The four wasm arms are unreachable at runtime in the playground scenario** (#1-#4; evidence =
   their only call sites are in stages absent from the stage table), but they are **load-bearing at
   compile time**. Directly applying the literal wasm-branch instruction to “delete unreachable
   items” would fail to compile—the feasible form is to “gate the entire project-mode subtree (the
   discovery/resolution functions in `orchestrator.rs` + the VendorConsistency/Discovery arms in the
   driver + the reference-pool collection in `helpers.rs`) on wasm32”; the measured gain is 0.09%,
   with an upper bound of 0.42%, as detailed in Section VI.
2. **The six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time),
   and all are load-bearing on the native side (the MultiFile / Check / Lsp stage tables). The
   criterion “unreachable in the playground ⇒ delete” is **not applicable** to them: deleting by
   that criterion would directly break the CLI/LSP.
3. ⇒ There is **no “directly deletable, low-risk” item** in this directory; F2's cleanup benefit is
   limited to whether the wasm artifact becomes smaller, and this was measured to have an upper
   bound of 0.42% (see Section VI).

#### VI. Measurements (2026-11-30; assessment surface = the wasm artifact delivered to the documentation site)

1. **Upper bound on gating benefit: 0.42%**: The release artifact `yaoxiang_wasm.wasm` is 24,139,651
   bytes (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The total size of the gateable surface is approximately 100 KB: `frontend::module`
   62,107 (55 functions) + `driver::arms::Driver::linking` 33,388 + several KB for the remaining
   project arms; gating only the discovery/resolution family in `orchestrator.rs` yields 21,950
   bytes (17 functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles`
   504 are load-bearing through the typechecker and cannot be gated.
2. **Unreachable code has already been removed by whole-program optimization**: The delivered
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path`; the entire trees for `lsp` / `package` / `repl` and `std::fs` are 0
   bytes—`lto = true` + `codegen-units = 1` have already pruned them according to reachability.
3. **Method**: The same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes, with the difference residing in the name section); the name section was parsed to
   attribute each function body's bytes to its function name; the two versions' code-section
   function bodies total 22,455,849 / 22,456,012 bytes (a difference of 163 bytes and one function),
   so the attribution holds for the delivered artifact.
4. **Size profile** (for use by later size-reduction tasks): `yaoxiang` 3,365,487 bytes (13.9%),
   `core` 2,867,696, `alloc` 510,759, `std` 487,576, and the `wasm-bindgen` describe stub 107,103;
   `wasm-opt` is not enabled (`wasm/Cargo.toml`,
   `[package.metadata.wasm-pack.profile.release] wasm-opt = false`). In the 24 MB artifact, project
   mode accounts for less than half a percentage point; size is not the problem in this subtree.
5. **Still unverified (the only remaining item)**: Consumers outside the repository—the root crate
   does not set `publish = false`. If a third party compiles the main crate to
   `wasm32-unknown-unknown` and calls project-mode APIs, it receives a set of silent fallback stubs
   (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` reports empty lock
   versions). This is the only practical difference between “silent degradation” and “compilation
   error,” and is the only remaining reason to gate beyond size reduction. There are no known
   consumers of this surface, so the current behavior is retained and no gating is applied (closed
   on 2026-11-30).
6. **“Load-bearing” on the native side = static call chain + stage tables**: This assessment creates
   no code changes, so there is no need for end-to-end verification after gating.

#### VII. Appendix: Repository-Level Count Recheck (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # includes the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # with actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! criterion
```

The “wasm status” in `02` uses the same definition as the F2 row: the current tree contains the
literal `wasm32` in **29** files / **22** with actual `#[cfg(...)]` attributes / **7** mentioned
only in documentation; `orchestrator.rs` has **16** occurrences = **10** attributes (4 positive + 6
negative) + 6 comments (the 7 files that merely mention it: `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, and `src/util/wasm_z3_shims.rs`).

## G. Gate and Criteria Findings Registry (Continuously Updated from 2026-10-06 as Each Phase Is Implemented)

`scripts/ci/check-concepts.py` (Ban 1 A/B/C/D) was first run on 2026-10-06. Under the division of
responsibility in which “the gate reports only suspects and people adjudicate them” (see
[08](08-maintenance-mechanism.md) §Known Limitations), this section records the adjudication results
and disposition ownership. Unexpanded matches (25 suspected criterion-A violations, all criterion-B
suspects) are to be reviewed pair by pair as the corresponding phases are implemented.

| #   | Object                                                                                                                                           | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Disposition ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                                                                    | **Legitimate structure, not parallel representations**: a value/type tag pair maintained in a 1:1 relationship by the exhaustive `value_type()` (`value.rs:326-369`), so a missed update causes a compilation failure. However, the external consumption of `ValueType` is substantively limited to `{:?}` formatting on std/os/fs/net error paths and the constant assignment of `Void` at `executor.rs:410`; its 21 variants far exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | P10 S5 slimming candidate: reduce to `pub(crate)` and assess trimming; during S5, also adjudicate the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| G2  | Duplicate `ConstValue` (criterion A, J=0.56)                                                                                                     | **True positive**, including inconsistent f32/f64 widths and a live `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Recorded as E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| G3  | Type-name string dispatch at 11 locations (true criterion-D positive)                                                                            | **True positive, with a single root cause**: built-in container names have no single authoritative identification point. Inventory: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` at `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts decision 4 in #300), and `"Clone" \| "Dup"` at `trait_data.rs:187`                                                                                                                                                                                                                                                                                                    | **P6 extended verification item**: these locations are on the typecheck / eval / middle sides and are not covered by the parser data-flow scope in 03 §5.4; during P6, handle them according to the same principle as 03 §5.3 (`NameKind` is decided once, and match arms no longer perform string comparisons). The duplicate table has been corrected to seven locations (03 §2.3)                                                                                                                                                                                                                                                                    |
| G4  | Four criterion-D false positives                                                                                                                 | **Legitimate lookup / dispatch tables, not cases to consolidate**: tool installation guidance at `package/build/requirements.rs:17-25`, build-result display names at `package/vendor/mod.rs:134-139`, REPL command aliases at `repl/mod.rs:241-396` (8 arms; user-interface aliases are legitimate UX), and `parse_runtime_mode` at `util/diagnostic/mod.rs:462-468` (a historical alias with comments, located at a single boundary point)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | When P9 is converted to a hard gate, add a `// reason:` exemption to each location; the exemption count is reviewed as part of the gate report                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| G5  | Span-key mismatch in `ReleasePlan.drops` (P2 2.4.4 criterion measurement, not a P0 match)                                                        | **True positive, a contract defect—a PlanId-keyed prediction test**: ownership records keys by the span of the **last-used expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up by the span of the **statement**, so expression-level keys never match—across the full corpus, **168 files / 373 keys** went unconsumed and Drops were silently lost (see the file header of `src/middle/core/tests/release_plan_spans.rs` for case-by-case evidence)                                                                                                                                                                                                                                                                                                                                                                                                                                                         | **P4/PlanId keying** (Span key → PlanId, behavioral surface about 168 files; wait until the C2 criteria and corpus diff are in place); the `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`), and turns green when PlanId keying is implemented                                                                                                                                                                                                                                                                                                                                                                        |
| G6  | Three IR metadata defects (P2 2.1.2 criterion `verify_loose` measured while the corpus was running green; `verify_loose`'s prediction fulfilled) | **Three true positives, all fixed in the 2.1 batch** (corpus diff baseline self-comparison showed zero behavioral differences): ① The locals table of method IR was truncated to the parameter count (`ir_gen.rs`, originally `take_cur_locals(param_types.len())`)—`local_count` underestimated the count, and the runtime silently tolerated it through `Frame::set_slot` resizing (`frames.rs:103-105`); ② Unannotated parameters in the lambda/curry intermediate layer/function path were discarded by `filter_map` (three locations), causing a mismatch between the parameter count and frame layout—aligned with existing method-path practice by filling in `Int(64)` placeholders; ③ The match result slot depended on the frame's implicit Void pre-initialization (the fallback landing point when the final arm's guard fails has no defined path on the CFG)—`generate_match_expr_ir` now explicitly pre-initializes Void at its entry | **Fixed (same 2.1 batch)**. **The assessment surface has been narrowed** (the `verify.rs` file header is authoritative): temp-slot dominance is not checked (Void pre-initialization is frame semantics, on which `ir_gen` intentionally depends); the trusted sources for type consistency are narrowed to parameter-slot signatures + constants (`ir_gen` never writes `LocalSlot.ty`, and the entire table uses the `Int(64)` placeholder—the complete assessment surface belongs to P7 value table 04 §262); `init_locals` is the #368 debugging-view table, not an allocation upper bound, so `Local` bounds are not checked during initialization |

## H. Inventory of Giant Functions (Pre-Release Audit Definition, Effective 2026-10-16)

> **Definition (established by `/pre-release-audit` on 2026-10-16):** A function span > 150 lines is
> an **initial screening threshold**, not a command to “report every one” of them—listing everything
> would turn the inventory into a pile of line counts and drown out this release's new signal. Each
> report entry must contain three numbers: **host line count / lines inserted this time / line count
> before insertion**. Divide into two categories: **A. Existing giant functions into which branches
> were inserted** (>150 lines and >50 lines inserted this time); **B. Large functions newly added
> this time** (almost entirely new and >100 lines). Line numbers below are taken from audit revision
> `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Giant Functions into Which Branches Were Inserted

| Function                | Location                                                    | Host lines | Inserted this time | Before insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ------------------ | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1594       | 358                | 1236             |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                | 642              |

### B. Large Functions Newly Added This Time

| Function                     | Location                                            | Lines | Newly added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing giant functions not included in the inventory** (≤ 4 lines inserted this time; recorded
but not handled): `infer_expr` (`expressions.rs:2999`, 955 lines), `collect_function_signature`
(`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`, 441 lines),
`generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Approach

- **Category A**: Resolve them together with the subsequent split-up tasks for `infer_call_expr` /
  `generate_call_expr_ir`—these are the two heaviest hosts in the repository, and the current
  named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for `Task` worklist-style type formatting (its
  host is the actual 180-line addition), has **different responsibilities from and does not
  duplicate** `mono.rs:123 increment_level_string` (174 lines, which rewrites hierarchical names),
  and **should not be merged**; `consumer_stage_skipped` and `local_count_of` can be split
  independently.

## Key Decisions and Rationale

The authorization is “permission to delete outright,” but this document recommends **different
dispositions** for several items:

| Category                                                               | Disposition                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ---------------------------------------------------------------------- | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                      | B1 (415 lines), B3 (dispatch chain), B6 (96 lines), B7 (empty function), C6 (14 lines), E1 (empty directory)                                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Hollow design documents**                                            | **Delete or rewrite**                           | After deleting C1 and C2, rewrite them to point to the actual implementation; rewrite C3's boundary table; **the `config.js` cleanup must be performed in sync (E6)**—**implemented (caebf3f)**                                                                                                                                                                                                                                                                                                                                        |
| **RFCs whose status does not match implementation**                    | **Change status**                               | Move C4 (RFC-018) back to `draft`, or add `impl_status: 'not-started'`; add `impl_status: 'not-started'` to C5 (RFC-028). **Do not delete them**—the design itself may have value; the problem is that the status marker is inaccurate. **Both C4/C5 have been implemented (444a9771a)**                                                                                                                                                                                                                                               |
| **Orphan tests with real assertions**                                  | **Revive, do not delete**                       | Total: **1005 lines / 78 tests**: lexer 629 lines / 55 tests + 311 lines / 16 tests hidden in active directories (`precedence_inline` / `overload_inline` / `json`) + 65 lines / 7 tests in `package/template/tests/`. **The cost of revival is a one-line `mod` declaration, and the value is restoring these coverage paths to CI**. Deleting them would be a net loss                                                                                                                                                               |
| **Zero-call `pub` items that are semantically important**              | **Reduce visibility rather than delete**        | B2 (`TypeSystem`) and B4 (`check_type_equivalence`) should be moved to `pub(crate)` so the compiler can identify them, or given an implementation. **`is_subtype` in B4 must be retained**. Disposition result: after B2 was narrowed, the compiler reported it as never used, showing no remaining semantic value ⇒ it was deleted (1d0b767); after B4 was narrowed, it was likewise identified, but was retained and explicitly annotated because it is “semantically important” (1d0b767)                                           |
| **Opcodes / instructions that cannot produce a value**                 | **Add construction sites or delete the opcode** | B8 (`TailCall`) and B9 (`Switch`, whose opcode round-trip test is explicitly registered with `WHITELIST=["SWITCH"]`). B10 was completed according to the Not-encoding fix (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29) and was removed from this backlog. The remaining items have three possible choices and cannot remain as they are; the dead opcode path/Not encoding/TailCall deletion was decided and is to be handled with the `.42` version bump |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e**               | The two genuine losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                                                                                       |
| **Effective code with no module identity**                             | **Refactor, do not delete**                     | Convert F1 (`semantic_tokens.rs`) from `include!` to a real `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Items requiring a decision**                                         | **List as open questions**                      | F2's wasm32 cleanup was closed as **not implemented** after the 2026-11-30 measurement (the upper bound of 0.42% does not justify adding cfg to 31 call sites; the three unverified items have been completed; see “F2 Assessment” §VI); correcting the layer order will expose new diagnostics                                                                                                                                                                                                                                        |

### Rejected Directions

- **Treating everything as “delete outright,” including orphan tests**—the 1005 lines of tests with
  real assertions are assets. The deletion cost is a one-line `mod` declaration, and the benefit is
  that CI regains the coverage. The authorization means “you may delete,” not “you should delete.”
- **Adding only gates without changing code**—gates can prevent regression, but B1's 415 lines, the
  dispatch chain, and the 96-line dead ladder **already exist**; gates would merely freeze them in
  the baseline.
- **Retaining the `accepted` status of RFC-018 / RFC-028 and only changing
  documentation**—`rfc/index.md:131` defines “accepted” as “entering the implementation phase,” so
  readers will reasonably assume that an implementation exists. `TRACKING.md` already has an
  `impl_status` field as precedent (used by 5 RFCs), and the cost of adding the field is far lower
  than the cost of a misleading status.

## Implementation Essentials

**This document does not require an equivalence criterion** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item still requires confirmation
that it has no references**. In RFC-039's global phase sequence, S1 corresponds to P1, and S2-S6
correspond to P10.

| Phase | Content                                                                                                                                                                                  | Acceptance                                                                                                                                                                                                                                                                                |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphan tests with assertions (**1005 lines / 78 tests**)                                                                                                                          | The number of tests for the lexer / pratt / passes / emitter / template modules increases under `cargo test`; **real defects are expected to be exposed** (the overflow path in `literals.rs`, and the previously untested invalid `\x`/`\u` escapes), so time must be reserved for fixes |
| S2    | Delete pure-placeholder dead code (B1/B3/B6/B7 together with 05/C6/E1)                                                                                                                   | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                                  |
| S3    | Handle hollow design documents (C1-C3 + synchronized cleanup of `config.js` in E6)                                                                                                       | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                                       |
| S4    | Correct RFC status (C4/C5/F3—add an “Implementation Status” column to `TRACKING.md`)                                                                                                     | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically; **do not edit it manually**)                                                                                                                                                                   |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                                                                             | The compiler can identify genuine dead code                                                                                                                                                                                                                                               |
| S6    | Implement the decision for opcode items that cannot produce values (B8/B9/F8 pending, implemented according to the dead opcode path/Not encoding/TailCall deletion; **B10 is complete**) | Delete the dead `Switch` / `TailCall` paths; implement the F8 gate; B10 is complete (2026-11-14: `opcode` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29)                                                                               |
| S7    | Convert `include!` (F1) + correct the layer order (F4)                                                                                                                                   | See `02-stage-contract.md`                                                                                                                                                                                                                                                                |

**S1 must be done first, and time must be reserved for defect fixes.** Its value is not “cleanup”
but **restoring 1005 lines / 78 never-run tests to CI**—until then, every judgment about test
coverage is based on false numbers.

## Known Limitations and Risks

- **S1 will expose real defects**. The four radix scanners in `literals.rs` have four isomorphic
  branches that “continue consuming after an overflow without reporting an error,” the entire
  `scan_leading_dot` function, and the invalid `\x`/`\u` escape paths have all never been tested.
  After the tests are revived, the code will probably need to be fixed, delaying subsequent
  refactoring.
- **B9/B10 involve language-behavior decisions**. Whether `Switch` and `UnaryOp::Not` should “gain
  construction sites” or “have their opcodes deleted” requires considering whether they are part of
  the surface on which released corpora depend.
- **After C1-C3 are deleted, cross-file analysis capability documentation will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can only discover “unreachable” code, not code that is “reachable but
  meaningless.”** Judgments beyond Form 2 must be made item by item manually, and **this inventory
  does not constitute an exhaustive proof**.
- **`pub` items do not trigger Rust's `dead_code` warning**, so zero-call `pub` types (B2, B4)
  cannot be found automatically by the compiler and can only be found through searches.
- **Deleting the half-finished RFC-023 residue** (B1) fulfills the decision that “closures have been
  removed from the language”; **correcting status inaccuracies** (C4/C5/F3) restores the reference
  value of `TRACKING.md`.

>

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  Source decision for the B1 residue
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — The unwired `§4.1` runtime check insertion in B3
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Cache and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — Official vehicle for C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — Governing general framework
- [Refactoring Equivalence Criteria](07-equivalence-oracle.md) — Criterion requirements for the C6
  category
- `src/frontend/core/typecheck/layers/README.md` — Actual proof-layer call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — Example of a generation-time gate in this repository

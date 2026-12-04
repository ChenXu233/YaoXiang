# Dead Code and Paper-Only Design Cleanup

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria grading, and execution-phase order are covered in the main text of
> RFC-039; for the role of each companion document, see the [directory index](index.md).

## Positioning and Scope

This document provides an inventory of dead code and paper-only designs in the YaoXiang repository,
the methods used to identify them, item-by-item disposition decisions, and their execution order.
There are four categories of cleanup targets:

| Category                                                                  | Size                                                                      |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Files that have never participated in compilation                         | 24 files / 2,628 lines (of which 23 files / 1,081 lines are true orphans) |
| Dead code that is compiled but never called                               | 1,500+ lines                                                              |
| Design documents describing an architecture that never existed            | Three documents under `docs/src/dev/design/check/`                        |
| Features attached to the default entry point, with no tests and no output | 1,152 lines under `src/repl/`                                             |

**The authorized scope is “permission for outright deletion”** (decision dated 2026-10-03). However,
this document recommends dispositions for several items that are **contrary to “delete
directly”**—the reasons are given in [Key Decisions and Rationale](#关键决策与理由).

This document **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
stage contracts (see `02-stage-contract.md`), or criterion design (see `07-equivalence-oracle.md`).
The entire `layers/dispatch.rs` chain recorded under B3 is unwired; its deletion falls under S2.

## Current State

### Three Liability Patterns of Dead Code

**Pattern 1: Placeholder.** The code exists, appears to be doing something, but does nothing in
practice.

- The entire `src/frontend/core/typecheck/layers/dispatch.rs` chain (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero call sites** in
  the compiler. It implements the “runtime check insertion” mechanism designed in `RFC-027 §4.1`,
  but is **completely unwired**.
- `src/frontend/core/sema/layers/equivalence.rs:391`, `check_type_equivalence` (the `ProofContext`
  entry point), is called only by three test modules within the crate; it has **been narrowed to
  `pub(crate)` (1d0b767, P10 S5)**. **Note:** `is_subtype` in the same file is used in production by
  `inference/assignment.rs:17`, so **the entire file cannot be deleted**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It **is not a second execution backend**—the
  `Executor` trait in `backends/mod.rs:356` currently has only one implementor, the interpreter.
  This point needs clarification because the directory name is misleading.

**Pattern 2: Remnant.** An upstream decision has already been made, but its deletion was only
half-completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) retains six types: `FunctionInstance`
  (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. **The source is clear**: when `RFC-023`
  deprecated the “closure capture model”, it declared that it would **delete approximately 850 lines
  of code along with the closure model**. These 415 lines are the remnants that survived from those
  850 lines—**the deletion was only half-completed**. **Verification:** a whole-repository
  word-boundary search for these six types produced **zero matches outside `instance.rs`**
  (including tests). The `pub use passes::mono::instance::*;` in `middle/mod.rs:40` is merely a glob
  pass-through and does not constitute consumption.

**Pattern 3: False Coverage.** This is the most dangerous pattern—**it makes the repository appear
more reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` contains only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nowhere is
`mod tests;` declared**, so the entire 13-file, 686-line `lexer/tests/` subtree **has never
participated in compilation**.

Seven of these files are empty shells (`basic.rs` 3 / `comments.rs` 3 / `debug_lexer.rs` 1 /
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

(`fstring.rs`, 90 lines / 11 tests, is indeed compiled, but through the `#[path]` bypass rather than
`mod tests;`; `mod.rs`, 38 lines, is a declaration file with no assertions.)

**Only one lexer file is actually running, with 12 tests, and all of them test only the raw brace
protocol of f-strings.**

The danger of this kind of problem lies in the fact that `cargo test` will not fail (tests that
never ran cannot fail), and CI has neither a test-count baseline nor a wiring check.

### Paper-Only Designs

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “designed but not implemented”; rather, **the documents describe a
different system that never existed**, while presenting “a possible future design” as a defect in an
already implemented system.

## Methodology and Confidence Declaration

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, this analysis resolves the `mod`
/ `pub mod` / `#[path]` declarations in all 509 `.rs` files, constructs a module graph, and performs
BFS reachability analysis. `include!` targets are adjudicated separately and are not counted toward
reachability.

**This method has known false-positive patterns, two of which were actually triggered while writing
this document:**

1. `Split-Path` returns `\` on Windows, which does not match positive-slash keys → this temporarily
   produced a false report of 499 orphans.
2. **The child-module directory of a non-`mod.rs` file is `its own name/`, not
   `the parent directory/`** → the `mod tests` in `orchestrator.rs` was resolved as
   `src/frontend/module/tests/`, nearly causing 753 lines of live tests to be classified as dead
   code.

Consequently, **every conclusion was confirmed twice, by both reading the actual file and searching
for actual references**. Items that did not pass this second confirmation are not included in this
document.

### Line-Count Convention

All line counts in this document were obtained with `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by about 5%** (for example,
`manifesto.md` is reported as 658 lines with `-Line`, but actually has 893). An earlier round of
analysis in this repository produced an overly low total because of this counting convention; the
total has been corrected here.

### Known Limitations

- **Reachability analysis can only discover “unreachable” code, not code that is “reachable but
  meaningless.”** Forms other than Pattern 2 require item-by-item human judgment.
- **In Rust, `pub` items do not trigger `dead_code` warnings**, so zero-call `pub` types must be
  found through searches; this method does not cover them.
- This document does not run the compiler, so every “has never run” conclusion is a static
  determination.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** `semantic_tokens.rs` belongs to Pattern 4 (see Section F); the
remaining **23 files / 1,081 lines are true orphans**.

| Path                                                          | Size                    | Content                                                                       | Basis for Determination                                                                                                                                                                                             |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entire `src/frontend/core/lexer/tests/` subtree, **13 files** | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod` declarations; the only test declaration at `:104-106` is a `#[path]` pointing to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| 3 files under `src/frontend/pipeline/tests/`                  | 14 lines                | All are placeholder documentation comments, with 0 assertions                 | `src/frontend/pipeline.rs` (740 lines) contains no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declarations (`Select-String` returns zero matches)                                                               |
| 3 files under `src/package/template/tests/`                   | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | `src/package/template/mod.rs` (7 lines) declares only `mod gitignore; mod main_yx;` and has no `mod tests;`                                                                                                         |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                                     |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same as above                                                                 | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                                        |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same as above                                                                 | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                                                |

**The last three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories whose `mod.rs` files look complete, making them more deceptive than an
entirely orphaned directory.

Two other files under `lexer/tests/` also belong to the “declared but omitted” pattern, but are
already included in the 629 lines in the first row and **are not counted twice**: `lexer_mod.rs` (89
lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod` declarations but not `mod lexer_mod;`) and
`symbols.rs` (70 lines / 3 tests, same situation).

**Total real tests that have never run: 1,005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`**: it tests the **production-unused**
`Precedence` enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if it
were wired in, it would still be testing a dead path.

Another item hidden among the 23 orphans is `src/frontend/core/typecheck/tests/semantic_db.rs` (5
lines, 0 tests): `typecheck/tests/mod.rs` declares 23 test modules but omits this one. The file now
contains only a single `use` line and is a pure remnant. When S1 revives the tests, delete it or add
assertions together with its wiring.

## B. Dead Code That Is Compiled but Never Called

| #   | Location                                                                                            | Size                    | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --- | --------------------------------------------------------------------------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                        | 415 lines / 6 types     | **Deleted (8571889e0, P10 S2)**: a repository-wide word-boundary search found zero matches outside `instance.rs`, including tests. Source: RFC-023 declared the deletion of approximately 850 lines, but only half were removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| B2  | `src/frontend/core/sema/inference/types.rs` (formerly `typecheck/inference/types.rs`)               | 36 lines                | `TypeSystem` plus **3** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original record of “4 pure functions” was inaccurate). Its only reference chain is the pass-through `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs`; there are zero call sites in the repository. **Deleted (1d0b767, P10 S5)**, and the two declaration lines were removed with it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| B3  | Entire `src/frontend/core/typecheck/layers/dispatch.rs` chain                                       | —                       | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` have zero call sites. The runtime check insertion in RFC-027 §4.1 was unwired. Note that it was declared by `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (formerly `typecheck/layers/equivalence.rs:216`) | —                       | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no production callers for now” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be preserved** because it is used in production by `inference/assignment.rs:17`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                             | Strategy 2              | Described by its own source as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                    | 96 lines                | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired in by `0865d690d`, and `pratt/tests/mod.rs` now declares that module)**: the `Precedence` enum and `PrecedenceContext`. **Their only external referrer was `pratt/tests/precedence_inline.rs` (95 lines / 6 tests), and that test file itself was never compiled** (`pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`). Therefore, the two **must be deleted together**: deleting only the test would leave 96 lines of dead code, while deleting only the enum would cause the test to fail to compile                                                                                                                                                                                                                                                                                                                                                                    |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                    | Approximately 120 lines | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active gates that reject the old syntax, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) contains only the comment `// Old syntax has been removed`, but **the function consumes no tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The disposition is to review the behavior together with 05-frontend-paradigm.md (decision D27: remove it naturally as the grammar migration proceeds), rather than delete it directly as dead code**                                                                                                                                                                                                                                                                          |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                   | —                       | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide occurrences are match arms; there are no construction sites. The “no generation site (dead path)” comment at `bytecode.rs:2156` is **accurate** (encoding branches exist at `translator.rs:530` / `1109`, but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| B9  | `Switch` opcode                                                                                     | —                       | **Completed (7e.1, `92b3229`, reclaimed the opcode value and removed the variant)**. `backends/common/opcode.rs` defines it, the enum has a variant, and there are `opcode()` / `size()` arms and a decoding arm, **but there are no construction sites anywhere in the repository**. The interpreter has an active implementation at `ops/control.rs:90`. **It was explicitly registered as a known dead path by tests**: `WHITELIST: &[&str] = &["SWITCH"]` in `tests/bytecode.rs:1035-1040` (the test fails if the difference is non-empty)                                                                                                                                                                                                                                                                                                                                                                                                                     |
| B10 | `UnaryOp::Not` (bytecode unary logical negation)                                                    | —                       | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that `opcode()` ignored the `op` field when encoding (Not and Neg both emitted `I64_NEG`), and the decoder only constructed `Neg`—the encoding/decoding round trip rewrote logical negation as negation (when `.42` was run directly, `!x` became `-x`; the interpreter's in-memory Neg-on-Bool compensation arm happened to produce the correct answer, so the defect surface was encoding fidelity rather than an incorrect result in the current execution path). The fix added a dedicated instruction code, `I64_NOT` (0x2C): `opcode()` now branches on the `op` field + a new decoding arm restores `Not` + the translator's `Not` arm emits it + `opcode_name` records it; the executor's existing `Not` execution arm is connected naturally; the old `.42` decoding behavior for `I64_NEG` is unchanged. See the commit message for task 3.20.29 for the criterion chain |
| B11 | 4 occurrences of `#[allow(dead_code)]`                                                              | —                       | `ownership.rs:36` `ParamOwnership` and `emitter/text.rs:237` `hint_prefix` are genuine dead code; `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` is a conservative exemption for an extern binding and **should reasonably be preserved**; `std/tests/stdlib_docs.rs:250` `docs_path_for` is a test helper                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                               | —                       | **No production construction sites** (the only construction site is the manual node creation in the test at `parser/tests/ast.rs:828`), but there are **12 production consumers + 2 exhaustive-match arms** (the complete list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, `layers/termination.rs:752`, plus `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions use `Expr::Lambda` (`nud.rs:425-429`) + `StmtKind::Assign` (`declarations.rs:462-479`). Deletion is assigned to P6 (the 16-item change list in 03 §5.5)                                                                          |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                             | —                       | The repository contains only consumption arms and **no construction sites** (as with B8), and the payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits an empty `vec![0, 0, 0]` operand placeholder. **WBS 6.6.11 deleted them** (both variants + all `normalize` / `verify` / `mono` / `translator` consumption arms + the `substitute_block` / `substitute_instruction` / `substitute_type_ast` / `translate_cast` functions that consequently lost their sole callers); grep found 0 matches for this form in 216 IR snapshots. **The deletion does not affect syntax-level `as` support**, but it makes the existing gap that “`as` semantics have not been implemented” more visible ⇒ the gap and its evidence chain are recorded in the commit message for task 6.6.11, with a SPEC-side note in `docs/src/reference/language-spec/syntax.md` §2.6                                                  |

## C. Paper-Only Designs

| #   | Target                                                                          | Size                                        | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: `CheckSession` (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` had zero matches in the repository. The “known limitations” at `:46-47` admit that the internals of `check_incremental` still call `check_files_with_diagnostics` (the full path); `:46` also refers to the busy-wait debounce in `command.rs`—but **`command.rs` contains neither `Instant` nor `recv_timeout`** (the only repository-wide occurrence of `recv_timeout` is in `backends/runtime/tests/facade.rs`)            |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that the `traits/` placeholder implementations (coherence / impl_check / object_safety / resolution) are incomplete—**the `traits/` directory does not exist** (`Test-Path` = False), and these identifiers have zero matches in the repository. `:38` claims that `check_single_module` creates an independent Compiler for each file—**that function does not exist**; it appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                                  |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: rewritten around the 12-stage table and actual entry points, correcting the two hard errors claiming that it “only does the first two steps” and “watches incrementally.” Original evidence: `:14` claimed that “watch mode rechecks only affected files,” and `:27` claimed that “check only does the first two steps.” In reality, `check_project` also performs vendor consistency checks, project-role classification, dead-code analysis, and W1006; the `Check` subcommand in `main.rs` has **no `--watch` flag** (every `#[arg]` declaration was checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Implemented (444a9771a, P10 S4)**: moved back to `draft/` according to D46, with `index.md` and all repository links synchronized. Original evidence: all AOT occurrences at `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **comments**. `Cargo.toml` has no cranelift / llvm / inkwell. `:861-876` retained an implementation checklist consisting entirely of `- [ ]` entries, while the status was marked `accepted`                                                                                                                                        |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Implemented (444a9771a)**: added `impl_status: 'not-started'`; `TRACKING.md` shows “Not Started.” Original evidence: `028-jit-compiler.md:99-126` requires 6 files under `src/backends/jit/` plus `middle/passes/ir_normalize.rs`, **none of which exist**. The status is `draft`, which is more accurate                                                                                                                                                                                                                                                                                            |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **physical evidence**: the filenames correspond exactly to the `ModuleCache` and incremental scheduler from the C1 design. **Someone created test skeletons according to the design, found that the pipeline had no corresponding implementation, and left them unfinished**                                                                                                                                                                                                                                                                                          |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | The `//! §6.1: CheckSession incremental checking` in `util/diagnostic/tests/mod.rs:4` and the `§4.4` / `§5.2` references in `mod_tests.rs:4` point to this **gitignored planning document** (`.gitignore` includes `superpowers/`). These § references are **archaeological references to deprecated APIs**                                                                                                                                                                                                                                                                                            |

### Actual Location of Cross-File Analysis

The cross-file analysis capabilities described by C1–C3 **do genuinely exist**, but under entirely
different paths:

| Component           | Location                              | Lines                   |
| ------------------- | ------------------------------------- | ----------------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439                     |
| Resolver            | `src/frontend/module/resolver.rs`     | 195                     |
| Role classification | `src/frontend/module/roles.rs`        | 388                     |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206                     |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528                   |
| **Total**           |                                       | **Approximately 2,670** |

Therefore, the disposition for C1–C3 is **not to delete the capability, but to delete misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### Clarifying the Disposition of RFC-019

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` **is already under `deprecated/`**, and the
residual check found it **clean** (`homoicon` has zero matches in the repository; the document ends
with the honest conclusion that, if work is restarted in the future, it should begin with
proofs/prototype experiments rather than with the RFC). **It requires no additional
disposition**—this item is included in the authorization inventory, but the check confirmed that it
is already in its terminal state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains **4 files / 1,152 lines**, with **zero `#[cfg(test)]` and zero `#[test]`**.
Meanwhile, `src/main.rs:440` contains `args.command.unwrap_or(Commands::Repl)`—**running `yaoxiang`
without arguments enters the REPL directly**.

| #   | Fact                                               | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed**       | It appears only twice under `src/repl/`: its definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code, and **the REPL never echoes any evaluation result**                                                                                                                                                                                       |
| D2  | **No state persists across turns**                 | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` does not inject prior definitions either. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` exists solely for completion and plays no part in evaluation                                          |
| D3  | **The wrapper syntax is suspected to be obsolete** | `eval.rs:314` / `316` produce `main() -> () = () => { code }` (the old-style `name() -> Ret` function declaration header), whereas the current specification form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the specification table in RFC-007:94 consistently uses `name: (a: Type) -> Ret`). **This was not tested by running the compiler; if true, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                                 | `mod.rs:454-466` prints two lines and returns; breakpoints are stored (`mod.rs:319`), but **the interpreter never queries them**                                                                                                                                                                                                                                                                                          |
| D5  | `:history` is a stub                               | `mod.rs:387` prints "not yet implemented"                                                                                                                                                                                                                                                                                                                                                                                 |
| D6  | Duplicates `lib.rs`                                | `eval_code` in `lib.rs:85` and `repl/eval.rs:wrap_code` are **two independent implementations of “automatically wrap main”**, and their wrapper forms differ                                                                                                                                                                                                                                                              |

## E. Local Cleanup Items

| #   | Location                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists (the current tree has no such directory)**: an empty directory tree at the repository root. It is almost certain that the string `"undefined"` was concatenated into a path somewhere. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                                  |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to graceful fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have an `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic path is predictable. They should be changed to meaningful fallback output                                                                                                                                                                                                                                                                                                                                    |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 nearly duplicated lines**, differing only in their dependency source and the two path-dep skip locations. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                              |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Legacy function-syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax` (`:120-122`) contains only one comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                       |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “Tool Design” sidebar explicitly lists `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1–C3 documents are deleted, this location must be cleaned up in sync**, or the documentation site will contain broken links. **Cleaned up (caebf3f)**: the actual behavior at `:413-414` now leaves only `check command` and `Diagnostic System` in the sidebar                                                                                                                                                                                                                 |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **the `Float` widths differ (f32 × f64)**; there is no `From` / `TryFrom`, and conversions are handwritten at scattered call sites (`const_eval.rs` / `ir_gen.rs`). The `kind()` implementation at `const_data.rs:44` has an active `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: consolidate into one definition + explicit conversions + replace `todo!()` with fallback output; assigned to P10 (local cleanup category E)**. Registered by the P0 gate on 2026-10-06 (criterion A, J=0.56)                       |
| E8  | Redundant downstream mappings for `Literal` (Prohibition Three A)                                       | There are at least 3 identical `Literal → MonoType` arms (`inference/expressions.rs`, `checker.rs`, and the deleted `inference/patterns.rs`—the third disappeared with the orphan module removed by #596); `Literal → ir::ConstValue` (`ir_gen.rs`, 19 handwritten instances) and `Literal → const_data::ConstValue` (`const_eval.rs`, 4 handwritten instances) have no shared conversion point. **Disposition: move the 3 typecheck-side instances to the shared layer under P6; consolidate the `ir_gen` / `const_eval` side together with the `ConstValue` merge under E7 in P10**. Registered by the P0 gate on 2026-10-06 |

### Data Loss: Two Cases, Not Three

The original `impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) had three hard-coded
discards. The 7e recheck found two genuine losses and one false positive:

| Line (Old) | Discarded Content                | Recheck Conclusion                                                                                                                                                                                |
| ---------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Genuine loss**: persisted with v5 (7e.1)                                                                                                                                                        |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: the field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030/036) ⇒ it is a dead field and is not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: persisted with v5 (7e.3), with `MonoType` as the unified carrier (7e.4)                                                                                                         |

Criterion: an empty table without a producer is not lost data; it is a dead path (the same criterion
as D32). The `.42` `VERSION` was raised from 4 to 5 in a single change covering both genuine losses
(decision D52). This section is listed only to prevent these fields from being mistakenly cleaned up
as “dead code.”

## F. Items Not to Delete, but to Mark or Decide

| #   | Target                                                                                                                                                                                                                                                                               | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**now a real `mod`**: 1,553 lines)                                                                                                                                                                                         | **It is not dead code.** At the time, it was spliced into the end of `checker.rs` through `include!` (the repository's only `include!`), and the file **was not declared as any module** (`grep 'mod semantic_tokens'` returned zero matches repository-wide). Its first line was directly `impl TypeChecker {`, it had no `use` header of its own, and it was the only file under the `checker/` directory. Consequences: no module identity, failure of visibility isolation, broken rust-analyzer navigation and symbol search, and the toolchain treats it as part of `checker.rs`. At that time, the real `checker` module was 5618+1547 ≈ 7165 lines (now `checker.rs` is 4167 lines + three submodules under `checker/` of 1553/1107/470 lines). **Fix: turn it into a real `mod`** (clearing the B1 inventory item in `check-boundary`), rather than deleting it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F2  | wasm attributes (both positive and negative instances on the same line count): in the current tree, **29** files under `src/` contain the literal `wasm32`, **22** have actual attributes, and **7** only mention it; `orchestrator.rs` has **10** entries (4 positive + 6 negative) | **This is not dead code.** The wasm target is carried by an **independent shim crate**: `wasm/Cargo.toml:10-11` has `crate-type = ["cdylib"]`, `:18` has `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; `exclude = ["wasm", ...]` in the root `Cargo.toml:3` confirms that it is an independent crate. Looking only at `crate-type = ["rlib"]` in the root `Cargo.toml:31` would incorrectly classify these branches as defensive dead code—**that inference is invalid**. The CI wasm build is in `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), called by `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152** lines) can call under the wasm target (`src/lib.rs:151` / `:170` / `:187` gate `run_file` / `run_project` / `build_bytecode` as a whole). **The cleanup scope has been determined**: 4 wasm arms are runtime-unreachable in the playground scenario but compile-time load-bearing (their call sites are not gated); 6 `not(wasm32)` arms are load-bearing on native. ⇒ **There are no directly deletable low-risk items**—the item-by-item determinations and evidence appear in the section “F2 Assessment” below (decision D35: delete unreachable items and preserve reachable ones)                                             |
| F3  | Column structure in `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                       | **Implemented (444a9771a)**: `TRACKING.md` gained an “Implementation Status” column generated by `check_tracking.py` from the frontmatter's `impl_status` (a 5-value vocabulary, default `--`, and unknown values are displayed verbatim with a WARNING). Original evidence: there was only a “Status” column (the document status) and **no “Implementation Status” column**, so it **could not express** the error where an RFC was marked complete but had no corresponding code. Only 5 of 52 RFCs in the repository have an `impl_status` field (`027` in-progress, `017`/`014`/`014b` complete, `review/027a` partial). **26 accepted RFCs record no implementation status at all**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                       | **Handled (4.4.1)**: the README now describes the actual call order of `checker.rs::check_module_impl` (refinement walks `predicate` → `termination` → `ownership` → type-constraint solving), with parenthetical line numbers taken from the current tree and function names/driver points used as anchors; it no longer claims that “an upper layer does not run when a lower layer fails” (there is actually no short-circuit); `equivalence` is described according to its real identity as a “shared type-comparison utility + proof entry point used only by tests.” This entry is retained solely as a record of the completed disposition and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                              | `:79` places RFC-026a in the “Accepted RFCs” table, while the status column says “RFCs under Review”; the “RFCs under Review” section at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the 3 review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                          | **Neither is tracked by Git** (`git ls-files` returns nothing), and both are excluded by `.gitignore`. **This is not a problem**; it is recorded only to prevent later audits from mistakenly concluding that “binaries were committed”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                 | **Implemented (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-leading prefix matcher** (`trim_start().strip_prefix("(\"")` reads through the next quote), depends on the `("E1001", ...)` tuple syntax, and **is not a parser**. Its architecture (`parse` + `validate` + a build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode form (approximately 30 lines)**. This belongs to follow-up work in 06-cleanup-inventory.md or a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                          | **Implemented (a2e570c, P10 S6.2)**. There are 80 constants, 0 duplicates, and the range `0x00..0xE2` (span 227, **144 holes**). The same opcode facts were once expressed in **5 places** (consolidated into the single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()` (`bytecode.rs:558-646`) / `size()` (`649-803`) / `opcode::opcode_name()` (`opcode.rs:120-206`) / the decoding match (`bytecode.rs:978-2302`) / 48 `translate_*` functions (`translator.rs:676-1577`). **The compiler enforces only 2 of these locations** (the dispatch table at `backends/.../executor/debug.rs:194` + the exhaustive matches in the `ops/*.rs` function families); a missing location in `opcode()` / `size()` / the decoding arms / the encoder **only crashes when a `.42` artifact is run**. The comments in the `size()` table (`649-803`) state that they disagree with the actual encoding (`bytecode.rs:2181-2182`), and there was **no systematic differential test** (80 fully covering differential tests have now been added). Operator semantics also follow a third parallel enumeration (`BinaryOp` / `UnaryOp` / `CompareOp` at `bytecode.rs:70/97/106`, with another naming set for `Rem` / `Xor` / `Sar`); consolidate this together with the opcode generation-time gate. The target location in the vocabulary is `middle/bytecode/opcode.rs` (moved with the bytecode-domain consolidation to eliminate the L3→L4 reverse dependency; see 01) |

### F2 Assessment: Reachability of wasm Attributes in `orchestrator.rs` (Assessment Dated 2026-10-18; No Cleanup)

**Assessment surface** = the wasm production build (the shim crate built by `wasm-pack`; see the F2
row); **assessed revision**: `b5e68b3c9`. This section records only the assessment conclusions and
creates no cleanup commitment (cleanup is assigned to P10 / D35).

#### 1. Counting Basis (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` contains **10 wasm attributes** in total = 4 positive
  (`target_arch = "wasm32"`) + 6 negative (`not(...)`).
- The counting convention is the **text of `#[cfg(...)]` attributes on the same line**, counting
  both positive and negative instances (the same convention used by the “12” in 02); runtime macro
  `cfg!(...)` is not counted—the repository-wide
  `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` returns zero matches.
- “12” is not an error; it is **a fact from an older revision**: `544695ea9` (when the RFC-039
  design document was first committed) had 5 positive + 7 negative = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference came from **one pair of attributes being migrated out**: `6ec330d22` (WBS 4.2.2,
  which reduced `check_project` to a `Program` constructor and deleted a net 252 lines from
  `orchestrator.rs`) moved `role_context`, together with its `not(wasm32)` implementation and
  `wasm32` stub, **to** `src/driver/helpers.rs:360/394`. Consequently, `orchestrator.rs` dropped
  from 12 to 10; the mechanism itself did not disappear.
- Revision-by-revision recheck (actually executed for this assessment; the excerpt below uses
  `6ec330d22` as the old/new boundary):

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

#### 2. The Three-Question Criterion (Splitting It Prevents Load-Bearing Arms from Being Misclassified as Dead Code)

1. **Compile-time presence**—does the arm participate in compilation under the target in question?
2. **Runtime reachability**—under that target, is there a call chain from the playground entry
   point?
3. **Deletion cost**—would deleting it break compilation of that target (are the call sites
   similarly gated)?

#### 3. Assessment Starting Points (Playground Entry Point and Stage Table)

- Entry point: `wasm/src/lib.rs` (now 152 lines), `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only a `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` follows `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`; `:135` has
  `SingleFile | WasmPlayground` in the same table): Parsing / Typecheck / DeadCodeAnalysis /
  ProofExecution / IrGeneration / Monomorphization—**not including** VendorConsistency / Discovery /
  Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### 4. Item-by-Item Assessment (10 Entries in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated Target                                                      | Compiled in the wasm Build      | Runtime-Reachable from the Playground                                                                                                                                                                   | Deletion Cost (Are Call Sites Gated?)                                                                 |
| --- | ---------------------------- | ----------------------------------------------------------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| 1   | `:271` positive              | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)     | Yes                             | **No**: the sole call site, the VendorConsistency arm at `src/driver/arms.rs:1195`, is not in the playground stage table                                                                                | High: `arms.rs:1195` is not gated; deleting only this arm would cause the wasm build to fail          |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (empty `lock_versions`) | Yes                             | **No**: call sites are the Discovery arm at `arms.rs:1221` and the Check-form reference pool `collect_package_refs` at `src/driver/helpers.rs:686` (called only from the Check branch at `arms.rs:521`) | High: same as above                                                                                   |
| 3   | `:655` positive              | wasm stub for `member_context` (`:656-659`)                       | Yes                             | **No**: the sole call site is `:404`, inside the body of the function in #2                                                                                                                             | High: `:404` is not gated                                                                             |
| 4   | `:753` positive              | wasm stub for `dep_import_surface` (`:754-756`)                   | Yes                             | **No**: call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), rooted at `:468` (`resolve_module_path`, inside the BFS of `discover_with_used`)                  | High: same as above                                                                                   |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                  | No (not part of the wasm build) | Not applicable                                                                                                                                                                                          | Load-bearing on native: used by `:678` / `:747`                                                       |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                         | No                              | Not applicable                                                                                                                                                                                          | Load-bearing on native: VendorConsistency appears in the three stage tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock reading)                 | No                              | Not applicable                                                                                                                                                                                          | Load-bearing on native: Discovery appears at `program.rs:62/99/114`                                   |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                    | No                              | Not applicable                                                                                                                                                                                          | Load-bearing on native: call site `:404`                                                              |
| 9   | `:677` negative              | manifest-name reading in `resolve_in_package_root`                | No                              | Not applicable                                                                                                                                                                                          | Load-bearing on native: `:544/:547` ← `:468`                                                          |
| 10  | `:745` negative              | native `dep_import_surface`                                       | No                              | Not applicable                                                                                                                                                                                          | Load-bearing on native: `:671` / `:813`                                                               |

#### 5. Conclusions

1. **The 4 wasm arms are runtime-unreachable in the playground scenario** (#1–#4; the evidence is
   that their sole call sites belong to stages absent from the stage table), but they are
   **compile-time load-bearing**. Executing D35's literal instruction to “delete unreachable items”
   would fail to compile—the feasible form is to “gate the entire project-mode subtree on wasm32”
   (the discovery/resolution functions in `orchestrator.rs` + the driver's
   VendorConsistency/Discovery arms + the reference-pool collection in `helpers.rs`).” The measured
   benefit is 0.09%, with an upper bound of 0.42%; see “6” below.
2. **The 6 `not(wasm32)` arms do not exist in the playground build** (they are excluded at compile
   time), and all are load-bearing on native (the MultiFile / Check / Lsp stage tables).
   “Unreachable from the playground ⇒ delete” **does not apply**: deleting them by this criterion
   would directly break the CLI/LSP.
3. ⇒ This directory has **no “directly deletable, low-risk” items**; the only potential cleanup
   benefit for F2 lies in whether the wasm artifact becomes smaller, and this was measured at an
   upper bound of 0.42% (see “6”).

#### 6. Measurements (2026-11-30; Assessment Surface = the wasm Artifact Delivered to the Documentation Site)

1. **Upper bound on gating benefit: 0.42%**: the release delivery artifact `yaoxiang_wasm.wasm` is
   24,139,651 bytes
   (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The entire gateable surface is approximately 100 KB: `frontend::module` 62,107 (55
   functions) + `driver::arms::Driver::linking` 33,388 + the remaining project arms, measured in KB;
   gating only the discovery/resolution family in `orchestrator.rs` yields 21,950 bytes (17
   functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 are
   load-bearing through the typechecker and cannot be gated.
2. **Unreachable items have already been removed by whole-program optimization**: the delivery
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path`; the entire `lsp` / `package` / `repl` trees and `std::fs` are all 0
   bytes—`lto = true` + `codegen-units = 1` have already pruned them according to reachability.
3. **Method**: the same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes, with the name section accounting for the increase); the name section was parsed to
   attribute each function body's bytes to its function name; the two versions' code-section
   function bodies total 22,455,849 / 22,456,012 bytes (a difference of 163 bytes and 1 function),
   so the attribution applies to the delivery artifact.
4. **Size profile** (for future size-related tasks): `yaoxiang` 3,365,487 bytes (13.9%), `core`
   2,867,696, `alloc` 510,759, `std` 487,576, `wasm-bindgen` describe stub 103,103; `wasm-opt` is
   not enabled (`wasm-opt = false` under `[package.metadata.wasm-pack.profile.release]` in
   `wasm/Cargo.toml`). Project mode accounts for less than half a percentage point of the 24 MB
   artifact; size is not the problem in this subtree.
5. **Still unverified (the only remaining item)**: external consumers—the root crate does not set
   `publish = false`, so a third party that compiles the main crate to `wasm32-unknown-unknown` and
   calls the project-mode API receives a set of silently degraded stubs (`ensure_vendor_consistency`
   returns `Ok(None)`, and `discover_with_used` reports empty lock versions). This is the **only
   practical difference between “silent degradation” and “compilation error,”** and the only
   remaining reason to gate beyond size considerations. There are no known consumers of this
   surface, so the current behavior is preserved and no gating is applied (closed on 2026-11-30).
6. **On native, “load-bearing” = static call chain + stage table**: this assessment produces no code
   changes, so there is no need for end-to-end validation after gating.

#### 7. Appendix: Repository-Wide Count Recheck (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # includes the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # has actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! convention
```

The “wasm status” in 02 uses the same convention as the F2 row: the current tree has **29** files
containing the literal `wasm32` / **22** with actual `#[cfg(...)]` attributes / **7** with
documentation mentions only; `orchestrator.rs` has **16** occurrences = **10** attributes (4
positive + 6 negative) + 6 comments (the 7 mention-only files are: `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, `src/util/wasm_z3_shims.rs`).

## G. Gate and Criterion Findings Registry (Continuously Updated from 2026-10-06 as Construction Proceeds)

`scripts/ci/check-concepts.py` (Prohibition One A/B/C/D) was first run on 2026-10-06. In accordance
with the division of labor “the gate reports only suspected cases, and a human adjudicates them”
(see the “Known Limitations” section of [08](08-maintenance-mechanism.md)), this section records the
adjudication results and disposition ownership. Unexpanded matches (25 violation-layer pairs for
criterion A and all suspected items for criterion B) are rechecked pairwise as the corresponding
construction proceeds.

| #   | Target                                                                                                         | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Disposition Ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --- | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                                  | **Legitimate structure, not parallel representations**: a value/type-tag pair maintained in a 1:1 relationship by the exhaustive `value_type()` (`value.rs:326-369`), where a missed arm causes a compilation failure. However, external consumption of `ValueType` is effectively limited to `{:?}` formatting on the std/os/fs/net error paths and the constant `Void` assignment at `executor.rs:410`; its 21 variants greatly exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | P10 S5 slimming candidate: lower it to `pub(crate)` and assess trimming; when S5 is constructed, the necessity of the `AsyncValue.value_type` field (`value.rs:217`) is to be adjudicated at the same time                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| G2  | Duplicate `ConstValue` (criterion A, J=0.56)                                                                   | **True positive**, including the f32/f64 width mismatch and the active `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Recorded as E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| G3  | 11 instances of string-based type-name dispatch (criterion D, true positive)                                   | **True positive, all with the same root cause**: there is no single authoritative recognition point for built-in container names. Inventory: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` at `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts decision 4 of #300), and `"Clone" \| "Dup"` at `trait_data.rs:187`                                                                                                                                                                                                                                                                                         | **P6 expanded verification item**: these points are on the typecheck / eval / middle sides and are not covered by the parser data flow in 03 §5.4. When P6 is constructed, handle them according to the same principle as 03 §5.3 (`NameKind` is determined once, and match arms no longer perform string comparisons). The copy table was simultaneously corrected to seven locations (03 §2.3)                                                                                                                                                                                                                                                               |
| G4  | 4 false positives for criterion D                                                                              | **Legitimate lookup / dispatch tables, not cases to consolidate**: tool-installation guidance in `package/build/requirements.rs:17-25`, build-result display names in `package/vendor/mod.rs:134-139`, REPL command aliases in `repl/mod.rs:241-396` (8 arms; user-interface aliases are legitimate UX), and `parse_runtime_mode` in `util/diagnostic/mod.rs:462-468` (a historical alias with a comment, located at a single boundary point)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | When P9 is made strict, add a `// reason:` exemption at each location; the number of exemptions is reviewed as the gate reports are inspected                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| G5  | Mismatched span keys in `ReleasePlan.drops` (measured by criterion P2 2.4.4, not a P0 match)                   | **True positive, a contractual defect empirically confirmed by D20's prediction**: ownership records keys by the span of the **last use expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up by the span of the **statement**, so expression-level keys never match—across the full corpus, **168 files / 373 keys** were not consumed, and Drops were silently lost (case-by-case evidence is in the header of `src/middle/core/tests/release_plan_spans.rs`)                                                                                                                                                                                                                                                                                                                                                                                                                                              | **P4/D20** (Span key → PlanId; the behavioral surface covers approximately 168 files and must wait for the C2 criterion and corpus differencing); the `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`) and turns green when D20 is implemented                                                                                                                                                                                                                                                                                                                                                                               |
| G6  | Three IR-metadata defects (measured during the P2 2.1.2 `verify_loose` corpus run; D38's prediction fulfilled) | **True positive ×3, all fixed with 2.1** (corpus-difference baseline self-comparison produced a zero difference, proving behavioral equivalence): ① the locals table of method IR is truncated to the number of parameters (`ir_gen.rs`, formerly `take_cur_locals(param_types.len())`)—`local_count` underestimates, and the runtime silently tolerates out-of-bounds access through `Frame::set_slot` resizing (`frames.rs:103-105`); ② unannotated parameters in lambda / curry intermediate layers / function paths are discarded by `filter_map` (three locations), so the parameter count and frame layout become misaligned—use an `Int(64)` placeholder to align with the existing method-path convention; ③ the match-result slot depends on frame-implicit Void preinitialization (the fallback point for a failed final-arm guard lies on a CFG path where it is undefined)—`generate_match_expr_ir` now explicitly preinitializes Void | Fixed in the same batch as 2.1. **The assessment surface is narrowed and recorded** (the header of `verify.rs` is authoritative): temp-slot dominance is not checked (Void preinitialization is frame semantics and is intentionally relied upon by `ir_gen`); the trusted sources for type consistency are narrowed to the parameter-slot signature + constants (`ir_gen` never writes `LocalSlot.ty`, and the entire table uses the `Int(64)` placeholder—the complete assessment surface belongs to P7 value table 04 §262); `init_locals` is the #368 debugging-view table, not an allocation upper bound, and out-of-range `Local` values are not checked |

## H. Inventory of Giant Functions (Pre-Release Audit Convention, Effective 2026-10-16)

> Convention (defined by `/pre-release-audit` on 2026-10-16): a function span > 150 lines is a
> **preliminary screening threshold**, not a command to report every function—listing everything
> would turn the inventory into a pile of line counts and drown the new signal in the existing
> backlog. Each reported item must contain three numbers: **host line count / lines inserted this
> time / line count before insertion**. There are two categories: **A. existing giant functions with
> inserted branches** (>150 lines and >50 lines inserted this time); **B. newly added large
> functions** (almost entirely new and >100 lines). The line numbers below were taken from audit
> revision `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Giant Functions with Inserted Branches

| Function                | Location                                                    | Host Lines | Inserted This Time | Before Insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ------------------ | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1594       | 358                | 1236             |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                | 642              |

### B. Newly Added Large Functions

| Function                     | Location                                            | Lines | Newly Added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing giant functions not included in the inventory** (no more than 4 lines inserted this time;
recorded but not acted upon): `infer_expr` (`expressions.rs:2999`, 955 lines),
`collect_function_signature` (`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`,
441 lines), `generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Approach

- **Category A**: Resolve through the subsequent splitting tasks for `infer_call_expr` /
  `generate_call_expr_ir`—these are the repository's two heaviest hosts, and the named-argument
  refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for formatting the `Task` work-list type (its
  host is the actual 180-line addition), has **different responsibilities** from
  `mono.rs:123 increment_level_string` (174 lines, which rewrites hierarchy names), and **does not
  constitute duplication; do not merge them**; `consumer_stage_skipped` and `local_count_of` can be
  split independently.

## Key Decisions and Rationale

The authorization is “permission for outright deletion,” but this document recommends **different
dispositions** for several items:

| Category                                                               | Disposition                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------------------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                      | B1 (415 lines), B3 (the dispatch chain), B6 (96 lines), B7 (empty functions), C6 (14 lines), E1 (empty directory)                                                                                                                                                                                                                                                                                                                                                                   |
| **Paper-only design documents**                                        | **Delete or rewrite**                           | C1 and C2 were deleted and replaced with references to the actual implementation; C3's boundary table was rewritten; **`config.js` must be cleaned up in sync** (E6)—**implemented (caebf3f)**                                                                                                                                                                                                                                                                                      |
| **RFCs whose status does not match their implementation**              | **Change status**                               | C4 (RFC-018) moved back to `draft` or added `impl_status: 'not-started'`; C5 (RFC-028) added `impl_status: 'not-started'`. **Do not delete them**—the design itself may be valuable; the problem is the inaccurate status marker. **C4/C5 both implemented (444a9771a)**                                                                                                                                                                                                            |
| **Orphaned tests with real assertions**                                | **Revive, do not delete**                       | Total **1,005 lines / 78 tests**: lexer 629 lines / 55 + 311 lines / 16 hidden in live directories (`precedence_inline` / `overload_inline` / `json`) + 65 lines / 7 under `package/template/tests/`. **The cost of revival is a one-line `mod` declaration, and the benefit is restoring this coverage to CI**. Deleting them is a net loss                                                                                                                                        |
| **Zero-call but semantically important `pub` items**                   | **Reduce visibility rather than delete**        | B2 (`TypeSystem`) and B4 (`check_type_equivalence`) should move to `pub(crate)` so the compiler can identify them, or receive an implementation. **B4's `is_subtype` must be preserved**. Results: after B2 was narrowed, the compiler reported it as never used, proving that it had no remaining semantic value ⇒ deleted (1d0b767); B4 was similarly identified after narrowing, but is preserved and explicitly annotated under the “semantically important” rule (1d0b767)     |
| **Opcodes / instructions that cannot produce values**                  | **Add construction sites or delete the opcode** | B8 (`TailCall`), B9 (`Switch`, whose opcode round-trip test is explicitly registered through `WHITELIST=["SWITCH"]`). B10 was fixed according to D33 (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29) and was removed from this backlog. The remaining item has three choices and cannot remain as-is; D32/D33/D34 have been adjudicated and are to be implemented together with the `.42` version upgrade |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e (D52)**         | Two genuine losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                                        |
| **Valid but lacking module identity**                                  | **Refactor, do not delete**                     | F1 (`semantic_tokens.rs`): change `include!` into a real `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Items requiring a decision**                                         | **List as open questions**                      | F2's wasm32 cleanup was closed on 2026-11-30 after measurement as **not to be implemented** (the upper bound is 0.42%, which does not justify adding cfg guards to 31 call sites; all three previously unverified items have been resolved; see “F2 Assessment” §6); layer-order correction exposes new diagnostics                                                                                                                                                                 |

### Directions Not Adopted

- **Treat everything as “outright deletion,” including orphaned tests**—the 1,005 lines of tests
  with real assertions are assets. Deletion costs one `mod` declaration, while the benefit is
  restoring coverage to CI. The authorization means “you may delete,” not “you should delete.”
- **Only add gates and leave the code unchanged**—gates can prevent regressions, but B1's 415 lines,
  the dispatch chain, and 96 lines of dead code **already exist**; gates would merely freeze them in
  the baseline.
- **Keep the `accepted` status of RFC-018 / RFC-028 and only supplement the
  documentation**—`rfc/index.md:131` defines “accepted” as “enters the implementation stage,” so
  readers would reasonably assume an implementation exists. `TRACKING.md` already has an
  `impl_status` field as precedent (used by 5 RFCs); the cost of adding the field is much lower than
  the cost of misleading status information.

## Implementation Essentials

**This document does not require an equivalence oracle** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item must still be confirmed to
have no references**. In RFC-039's global phase sequence, S1 corresponds to P1, and S2–S6 correspond
to P10.

| Phase | Content                                                                                                                          | Acceptance                                                                                                                                                                                                                                                                               |
| ----- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphaned tests with assertions (**1,005 lines / 78 tests**)                                                               | The test counts for the lexer / pratt / passes / emitter / template modules increase under `cargo test`; **real defects are expected to be exposed** (the overflow path in `literals.rs` and invalid `\x`/`\u` escapes were previously never tested), so time must be reserved for fixes |
| S2    | Delete pure-placeholder dead code (B1/B3/B6/B7 consolidated with 05/C6/E1)                                                       | `cargo test` passes; `cargo clippy -D warnings` introduces no new warnings                                                                                                                                                                                                               |
| S3    | Handle paper-only design documents (C1–C3 + clean up `config.js` in sync for E6)                                                 | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                                      |
| S4    | Correct RFC statuses (C4/C5/F3—add the “Implementation Status” column to `TRACKING.md`)                                          | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically, **do not edit it manually**)                                                                                                                                                                  |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                     | The compiler can identify genuine dead code                                                                                                                                                                                                                                              |
| S6    | Implement the decisions for opcodes that cannot produce values (B8/B9/F8 pending, according to D32/D33/D34; **B10 is complete**) | Delete the dead paths for `Switch` / `TailCall`; implement the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29)                                                           |
| S7    | Refactor `include!` (F1) + correct layer ordering (F4)                                                                           | See `02-stage-contract.md`                                                                                                                                                                                                                                                               |

**S1 must be performed first, and time must be reserved for defect fixes.** Its value is not
“cleanup”; it is **restoring CI's access to 1,005 lines / 78 tests that have never run**—until then,
every judgment about test coverage is based on false numbers.

## Known Limitations and Risks

- **S1 will expose real defects**. The four radix scanners in `literals.rs` have four isomorphic
  “continue consuming after overflow without reporting an error” branches, `scan_leading_dot` is an
  entire untested function, and the `\x`/`\u` invalid-escape paths have never been tested. Reviving
  the tests will probably require code fixes, which will delay subsequent refactoring.
- **B9/B10 involve language-behavior decisions**. Whether `Switch` and `UnaryOp::Not` should “gain
  construction sites” or “have their opcodes deleted” requires considering whether published corpus
  behavior depends on them.
- **After C1–C3 are deleted, documentation of the cross-file analysis capability will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can only discover “unreachable” code, not code that is “reachable but
  meaningless.”** Judgments beyond Pattern 2 must be made item by item, and **this inventory does
  not constitute an exhaustive proof**.
- **In Rust, `pub` items do not trigger `dead_code` warnings**, so zero-call `pub` types (B2 and B4)
  cannot be discovered automatically by the compiler and can only be found through searches.
- **Deleting the half-completed remnants of RFC-023** (B1) fulfills the decision that “closures have
  been removed from the language”; **correcting misleading status information** (C4/C5/F3) restores
  the reference value of `TRACKING.md`.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) for the item-by-item
> decisions (D1–D64). **This document contains no unresolved items.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  the source decision for the B1 remnants
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — the unwired `§4.1` runtime check insertion in B3
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Cache and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — the official vehicle for C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — the overarching framework
- [Refactoring Equivalence Oracle](07-equivalence-oracle.md) — criterion requirements for category
  C6
- `src/frontend/core/typecheck/layers/README.md` — the proof layer's actual call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — an example of this repository's build-time gates

# Dead Code and Paper-Design Cleanup

> **Companion design document.** This document is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, acceptance-criteria tiering, and execution-phase ordering are covered in the
> main RFC-039 text; see [this directory's index](index.md) for each companion document's
> positioning.

## Scope and Positioning

This document provides an inventory of dead code and paper designs in the YaoXiang repository, the
methodology used to identify them, per-item disposition decisions, and the execution order. There
are four categories of cleanup targets:

| Category                                                                      | Scale                                                               |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Files that have never participated in compilation                             | 24 files / 2,628 lines (of which 23 are true orphans / 1,081 lines) |
| Dead code that is compiled but never called                                   | 1,500+ lines                                                        |
| Design documents describing an architecture that never existed                | Three documents under `docs/src/dev/design/check/`                  |
| Features attached to the default entry point, with zero tests and zero output | 1,152 lines under `src/repl/`                                       |

**The authorized scope is “permission for complete deletion”** (decision dated 2026-10-03). However,
this document recommends a treatment **contrary to “direct deletion”** for several items; the
reasons are given in [Key Decisions and Rationale](#key-decisions-and-rationale).

This document **does not cover** module boundaries and dependency direction (see `01-routing.md`),
phase contracts (see `02-stage-contract.md`), or criteria design (see `07-equivalence-oracle.md`).
The entire unwired `layers/dispatch.rs` chain recorded under B3 is handled as part of S2.

## Current State

### Three Forms of Dead-Code Debt

**Form 1: Placeholder.** The code exists, appears to be doing something, but does nothing.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero call sites** in
  the compiler. It is the “runtime check insertion” mechanism designed by `RFC-027 §4.1`, and it is
  **completely unwired**.
- `check_type_equivalence` at `src/frontend/core/sema/layers/equivalence.rs:391` (the `ProofContext`
  entry point) is called only by three test modules within the crate; it has **been narrowed to
  `pub(crate)` (1d0b767, P10 S5)**. **Note that** `is_subtype` in the same file is used in
  production by `inference/assignment.rs:17`, so **the file must not be deleted in its entirety**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It is **not a second execution backend**: the
  `Executor` trait at `backends/mod.rs:356` currently has only one implementor, the interpreter.
  This point needs clarification because the directory name is misleading.

**Form 2: Residue.** An upstream decision has already been made, but the deletion was only half
completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) retains six types: `FunctionInstance`
  (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. **The source is clear:** when `RFC-023`
  deprecated the “closure capture model,” it declared that “**roughly 850 lines of code would be
  deleted along with the closure model**.” These 415 lines are the survivors from those 850
  lines—**only half of the deletion was performed**. **Verification:** a whole-repository whole-word
  search for these six types produced **zero hits outside `instance.rs`** (including tests). The
  glob re-export at `middle/mod.rs:40`, `pub use passes::mono::instance::*;`, merely passes the
  names through and does not constitute consumption.

**Form 3: False Coverage.** This is the most dangerous form because **it makes the repository appear
more reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` has only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nothing declares
`mod tests;`**, so the entire `lexer/tests/` subtree—13 files and 686 lines—**has never participated
in compilation**.

Seven of these files are empty shells (`basic.rs` 3 / `comments.rs` 3 / `debug_lexer.rs` 1 /
`delimiters.rs` 3 / `errors.rs` 3 / `keywords.rs` 3 / `operators.rs` 3, totaling 19 lines and zero
assertions). **629 lines / 55 real tests have never run**:

| File              | Lines   | `#[test]` |
| ----------------- | ------- | --------- |
| `literals.rs`     | 222     | 30        |
| `rfc010_lexer.rs` | 167     | 12        |
| `lexer_mod.rs`    | 89      | 5         |
| `rfc004_lexer.rs` | 81      | 5         |
| `symbols.rs`      | 70      | 3         |
| **Total**         | **629** | **55**    |

(`fstring.rs`, 90 lines / 11 tests, is genuinely compiled, but through the `#[path]` side path
rather than `mod tests;`; `mod.rs`, 38 lines, is a declaration file with no assertions.)

**Only one file in the lexer layer is actually running, with 12 tests, and all of them test only the
raw-brace protocol of f-strings.**

The danger of this form lies in the fact that `cargo test` will not fail—tests that never ran cannot
fail—and CI has no test-count baseline or wiring check.

### Paper Designs

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “designed but not implemented”; **the documents describe a
different system that never existed**, and they present “a possible future design” as “a defect in
an implemented system.”

## Methodology and Confidence Statement

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, the analysis resolves the `mod` /
`pub mod` / `#[path]` declarations in all 509 `.rs` files, builds a module graph, and performs BFS
reachability analysis. `include!` targets are evaluated separately and are not counted as reachable.

**This method has known false-positive patterns, two of which were actually triggered while writing
this document:**

1. On Windows, `Split-Path` returns `\`, which does not match keys containing forward slashes → this
   briefly produced a false report of 499 orphans.
2. **For a non-`mod.rs` file, the child-module directory is `自身名/` rather than `父目录/`** →
   `orchestrator.rs`'s `mod tests` was parsed as `src/frontend/module/tests/`, nearly classifying
   753 lines of live tests as dead code.

Therefore, **every conclusion was double-confirmed by “actually reading the file + actually
searching for references,”** and entries that did not pass the second confirmation were excluded
from this document.

### Line-Count Convention

All line counts in this document were obtained with `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by approximately 5%** (for
example, `manifesto.md` is reported as 658 lines with `-Line`, versus 893 actual lines). An earlier
analysis round in this repository produced a lower total because of this convention; the figures
here have been corrected.### Known Limitations

- **Reachability analysis can only find “unreachable” code, not code that is “reachable but
  meaningless.”** Forms other than Form 2 require item-by-item manual judgment.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types must be
  found through searches; this method does not cover them.
- This document does not involve running the compiler, so all “never ran” conclusions are static
  determinations.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** `semantic_tokens.rs` belongs to Form 4 (see Section F); the
remaining **23 files / 1,081 lines are true orphans**.

| Path                                                          | Scale                   | Contents                                                                      | Basis for Classification                                                                                                                                                                       |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entire `src/frontend/core/lexer/tests/` subtree, **13 files** | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod`s; the only test declaration at `:104-106` is a `#[path]` to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| 3 files under `src/frontend/pipeline/tests/`                  | 14 lines                | All placeholder documentation comments, zero assertions                       | The entire 740-line `src/frontend/pipeline.rs` has no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declarations (`Select-String` has zero matches)                                           |
| 3 files under `src/package/template/tests/`                   | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | The 7-line `src/package/template/mod.rs` declares only `mod gitignore; mod main_yx;`, with no `mod tests;`                                                                                     |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same                                                                          | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                   |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same                                                                          | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                           |

**The last three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories, and the directories' `mod.rs` files appear complete, making them more
deceptive than an entirely orphaned directory.

Two other files under `lexer/tests/` also fall into the “declared but omitted” form, but they are
already included in the 629-line count in the first row and **are not counted twice**:
`lexer_mod.rs` (89 lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod`s but not
`mod lexer_mod;`) and `symbols.rs` (70 lines / 3 tests, likewise).

**Total real tests that have never run: 1,005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`:** it tests the **production-unused**
`Precedence` enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if the
test were wired in, it would still exercise a dead path.

Another item hidden among the 23 orphans is `src/frontend/core/typecheck/tests/semantic_db.rs` (5
lines, zero tests): `typecheck/tests/mod.rs` declares 23 test modules but omits this one—the file
contains only one `use` line and is a pure remnant. During S1, it should be deleted together with
the wiring or given meaningful assertions.

## B. Compiled Dead Code with Zero Call Sites

| #   | Location                                                                                              | Scale                   | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | ----------------------------------------------------------------------------------------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                          | 415 lines / 6 types     | **Deleted (8571889e0, P10 S2)**: a whole-repository whole-word search produced zero hits outside `instance.rs` (including tests). Source: RFC-023 declared the deletion of roughly 850 lines, but only half were removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| B2  | `src/frontend/core/sema/inference/types.rs` (previously `typecheck/inference/types.rs`)               | 36 lines                | `TypeSystem` plus **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original record of “four pure functions” was inaccurate). The only reference chain is `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs` (both are pass-throughs), with zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**, together with the two declaration lines                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| B3  | Entire chain in `src/frontend/core/typecheck/layers/dispatch.rs`                                      | —                       | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` had zero call sites. The runtime check insertion mechanism in RFC-027 §4.1 was never wired. Note that it was declared by `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (previously `typecheck/layers/equivalence.rs:216`) | —                       | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no production callers” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be retained** (`inference/assignment.rs:17` uses it in production)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                               | Strategy 2              | Self-described as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                      | 96 lines                | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired by `0865d690d`, and `pratt/tests/mod.rs` now declares the module)**: `Precedence` enum + `PrecedenceContext`. **Its only external reference was `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—and that test file itself was never compiled** (`pratt/tests/mod.rs` declares only `led`/`nud`/`precedence`). Therefore, the two **had to be deleted together**: deleting only the test would leave 96 lines of dead code, while deleting only the enum would cause the test to fail to compile                                                                                                                                                                                                                                                                                                                                                                                                                   |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                      | Approximately 120 lines | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active rejection gates for legacy syntax, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) contains only the comment `// Old syntax has been removed`, but **the function consumes no tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The treatment is to review the behavior alongside 05-frontend-paradigm.md (Decision D27: remove naturally with the grammar migration), rather than treating it as dead code and deleting it directly**                                                                                                                                                                                                                                                                                                        |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                     | —                       | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide occurrence was a match arm, with no construction site. The “no construction site (dead path)” comment at `bytecode.rs:2156` is **accurate** (the encoding branches at `translator.rs:530`/`1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| B9  | `Switch` opcode                                                                                       | —                       | **Completed (7e.1 `92b3229` reclaimed the opcode value and deleted the variant)**. `backends/common/opcode.rs` defines it, with a variant, `opcode()`/`size()` arms, and a decoding arm, **but there are zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It has been explicitly registered as a known dead path by a test**: `tests/bytecode.rs:1035-1040`, `WHITELIST: &[&str] = &["SWITCH"]` (the test fails if the set difference is nonempty)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| B10 | `UnaryOp::Not` (bytecode unary logical negation)                                                      | —                       | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that `opcode()` encoding ignored the `op` field (Not and Neg both emitted `I64_NEG`), and the decoder likewise constructed only `Neg`—the encoding/decoding round trip rewrote logical negation as arithmetic negation (`!x` became `-x` when running `.42` directly; the interpreter's in-memory path happened to return the correct answer through a Neg-on-Bool compensation arm, so the defect surface was encoding fidelity rather than an incorrect current result). The fix added a dedicated instruction code, `I64_NOT` (`0x2C`): `opcode()` now branches on the `op` field + the decoder has a new arm to reconstruct `Not` + the translator's `Not` arm emits the new code + `opcode_name` registers it; the executor's existing `Not` execution arm connects naturally; and the old `.42` `I64_NEG` decoding behavior remains unchanged. See the commit message for task 3.20.29 for the criteria chain |
| B11 | Four `#[allow(dead_code)]` occurrences                                                                | —                       | `ownership.rs:36` `ParamOwnership` / `emitter/text.rs:237` `hint_prefix` (these two are real dead code); `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` (a conservative exemption for an extern binding, **reasonable to retain**); `std/tests/stdlib_docs.rs:250` `docs_path_for` (a test helper)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                                 | —                       | **Zero production construction sites** (the only construction site is a test manually creating the node at `parser/tests/ast.rs:828`), but it has **12 production consumption sites + 2 exhaustive-match arms** (the full list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, `layers/termination.rs:752`, plus `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions go through `Expr::Lambda` (`nud.rs:425-429`) + `StmtKind::Assign` (`declarations.rs:462-479`). Deletion belongs to P6 (the 16-item change list in 03 §5.5)                                                                                                        |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                               | —                       | The repository has only consumption arms and **no construction sites** (the same pattern as B8), and the payload is discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits the empty operand placeholder `vec![0, 0, 0]`. **WBS 6.6.11 deleted them** (both variants + all `normalize`/`verify`/`mono`/`translator` consumption arms + the `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast` functions that consequently lost their only callers); grep found zero occurrences of this shape across 216 IR snapshots. **The deletion does not affect syntax-level `as` support**, but it makes the existing gap in `as` semantics more visible ⇒ the gap and its evidence chain are recorded in the task 6.6.11 commit message, with a corresponding SPEC side note in `docs/src/reference/language-spec/syntax.md` §2.6                                                                                                  |

## C. Paper Designs

| #   | Target                                                                          | Scale                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: the `CheckSession` described therein (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` had **zero repository-wide matches**. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` (the full-scan path); `:46` also references busy-wait debounce in `command.rs`—**`command.rs` contains neither `Instant` nor `recv_timeout`** (repository-wide, `recv_timeout` occurs only in `backends/runtime/tests/facade.rs`)                                      |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that the placeholder implementations under `traits/` (coherence / impl_check / object_safety / resolution) were incomplete—**the `traits/` directory does not exist** (`Test-Path` = False), and these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates a separate Compiler for each file—**the function does not exist** and appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                                                     |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: rewritten around the 12-phase table and actual entry points, correcting the two hard errors claiming “only the first two steps are performed” and “watch mode incrementally rechecks.” Original evidence: `:14` claims that “watch mode rechecks only affected files,” while `:27` claims that “check performs only the first two steps.” In reality, `check_project` also performs vendor consistency checking, project-role classification, dead-code analysis, and W1006; the `Check` subcommand in `main.rs` **has no `--watch` flag** (all `#[arg]` declarations were checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Landed (444a9771a, P10 S4)**: moved back to `draft/` under D46, with `index.md` and all repository links updated. Original evidence: the AOT matches at `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **all comments**. `Cargo.toml` contains no cranelift / llvm / inkwell. `:861-876` retained an implementation checklist consisting entirely of `- [ ]` items, while its status was marked `accepted`                                                                                                                                                                         |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Landed (444a9771a)**: added `impl_status: 'not-started'`; `TRACKING.md` shows “not started.” Original evidence: `028-jit-compiler.md:99-126` requires six files under `src/backends/jit/` + `middle/passes/ir_normalize.rs`, **none of which exist**. Its status is `draft`, which is more honest                                                                                                                                                                                                                                                                                                                       |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **physical evidence**: the filenames precisely correspond to the `ModuleCache` and incremental scheduler in the C1 design. **Someone created test skeletons based on the design, discovered that the pipeline had no corresponding implementation, and set them aside**                                                                                                                                                                                                                                                                                                                  |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | The `//! §6.1: CheckSession incremental checking` comment at `util/diagnostic/tests/mod.rs:4` and the `§4.4` / `§5.2` references at `mod_tests.rs:4` point to this **gitignored planning document** (`.gitignore` includes `superpowers/`). These § references are **archaeological references to a deprecated API**                                                                                                                                                                                                                                                                                                      |

### The Actual Location of Cross-File Analysis

The cross-file analysis capabilities described by C1-C3 **do genuinely exist**, but at completely
different paths:

| Component           | Location                              | Lines                   |
| ------------------- | ------------------------------------- | ----------------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439                     |
| Resolver            | `src/frontend/module/resolver.rs`     | 195                     |
| Role classification | `src/frontend/module/roles.rs`        | 388                     |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206                     |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528                   |
| **Total**           |                                       | **Approximately 2,670** |

Therefore, the treatment for C1-C3 is **not to delete the capability, but to delete the misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### The Treatment of RFC-019 Needs Clarification

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` **is already under the `deprecated/`
directory**, and the residual audit found it **clean** (`homoicon` has zero repository-wide matches;
the document ends with the honest conclusion that, if the work is restarted in the future, it should
begin with proof/prototype experiments rather than with the RFC). **It requires no additional
treatment**—it appears in the authorization inventory, but the audit confirmed that it is already in
its terminal state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains 4 files totaling **1,152 lines**, with **zero `#[cfg(test)]` and zero
`#[test]`**. Meanwhile, `src/main.rs:440` contains
`args.command.unwrap_or(Commands::Repl)`—**running `yaoxiang` without arguments enters the REPL
directly**.

| #   | Facts                                        | Evidence                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed** | It occurs only twice under `src/repl/`: the definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Consequently, `Repl::format_value` (`mod.rs:493-502`) is dead code, and **the REPL never echoes any evaluation result**                                                                                                                                                        |
| D2  | **No cross-turn state**                      | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` does not inject historical definitions either. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` exists solely for completion and does not participate in evaluation |
| D3  | **The wrapper syntax is probably obsolete**  | `eval.rs:314`/`316` produce `main() -> () = () => { code }` (the old `name() -> Ret` function-declaration header), whereas the current canonical form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the canonical table in RFC-007:94 uses `name: (a: Type) -> Ret`). **The compiler was not run to verify this; if correct, every REPL evaluation fails to compile**  |
| D4  | `:debug` is a stub                           | `mod.rs:454-466` merely prints two lines and returns; breakpoints are stored (`mod.rs:319`) but **the interpreter never queries them**                                                                                                                                                                                                                                                       |
| D5  | `:history` is a stub                         | `mod.rs:387` prints “not yet implemented”                                                                                                                                                                                                                                                                                                                                                    |
| D6  | Duplicates `lib.rs`                          | `eval_code` at `lib.rs:85` and `wrap_code` in `repl/eval.rs` are **two independent implementations of “automatically wrap in main”**, and their wrapper forms differ                                                                                                                                                                                                                         |

## E. Local Cleanup Items

| #   | Location                                                                                                | Treatment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists (the directory is absent from the current tree)**: an empty directory tree at the root level. It was almost certainly created by concatenating the string `"undefined"` into a path. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                               |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to graceful fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each had a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic path is predictable. They should be changed to meaningful fallback output                                                                                                                                                                                                                                                                                                                                 |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 near-duplicate lines**, differing only in their dependency source and two path-dep skips. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                         |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Legacy function-syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax` (`:120-122`) contains only a single-line comment. **Delete alongside 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                            |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete alongside 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “tool design” sidebar explicitly lists `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1-C3 documents are deleted, this location must be cleaned up in sync**, or the documentation site will contain 404 links. **Cleaned up (caebf3f)**: actual behavior at `:413-414`; the sidebar now contains only `check command` and `diagnostic system`                                                                                                                                                                                                                   |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have identical names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent widths (f32 × f64)**; there is no `From` / `TryFrom`, and hand-written conversions are scattered across call sites (`const_eval.rs` / `ir_gen.rs`). `kind()` at `const_data.rs:44` has a live `todo!()` for `LibraryRef` / `ExternRef`. **Treatment: merge into one definition + add explicit conversions + replace `todo!()` with fallback output; assign to P10 (local cleanup category E)**. Registered by the 2026-10-06 P0 gate (Criterion A, J=0.56)                                     |
| E8  | Duplicate downstream mappings from `Literal` (Prohibition Three A)                                      | There are at least three identical `Literal → MonoType` arms (`inference/expressions.rs`, `checker.rs`, and `inference/patterns.rs`, such as `Literal::Int(_) => MonoType::Int(64)`); `Literal → ir::ConstValue` has 19 hand-written conversions in `ir_gen.rs`, and `Literal → const_data::ConstValue` has four hand-written conversions in `const_eval.rs`, with no shared conversion point. **Treatment: move the three typecheck-side instances to a shared layer under P6; consolidate the `ir_gen` / `const_eval` side together with the `ConstValue` merge under E7 in P10**. Registered by the 2026-10-06 P0 gate |

### Data Loss: Two Cases, Not Three

`impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) originally had three hard-coded
discards; after the 7e recheck, there are two real losses and one false positive:

| Line (old) | Discarded Content                | Recheck Result                                                                                                                                                                      |
| ---------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Real loss**: persisted as of v5 (7e.1)                                                                                                                                            |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: the field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030/036) ⇒ dead field, not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Real loss**: persisted as of v5 (7e.3), with the carrier unified as `MonoType` (7e.4)                                                                                             |

Criterion: an empty table with no producer is not lost data; it is a dead path (the same criterion
as D32). The `.42` `VERSION` was raised from 4 to 5, covering both real losses at once (Decision
D52). This is listed only to prevent it from being mistaken for “dead code” and cleaned up.

## F. Do Not Delete, but Mark or Decide

| #   | Target                                                                                                                                                                                                                                                                                                                 | Treatment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**handled by P5 5.1**: 1,547 lines at the time, now 1,553 lines and a genuine `mod`)                                                                                                                                                                         | **It was not dead code.** At the time, it was concatenated into the end of `checker.rs` through `include!` (the repository's only `include!` occurrence), and **the file was not declared as any module** (`grep 'mod semantic_tokens'` has zero repository-wide matches). Its first line was directly `impl TypeChecker {`, with no `use` header of its own, and the `checker/` directory contained only this one file. The consequences were the absence of module identity, failure of visibility isolation, broken rust-analyzer navigation and symbol search, and the toolchain treating it as part of `checker.rs`. At the time, the real `checker` module was 5,618 + 1,547 ≈ 7,165 lines (now `checker.rs` is 4,167 lines + the three `checker/` submodules are 1,553/1,107/470 lines). **Fix: convert it to a genuine `mod`** (completed on 2026-10-26 under [09](09-execution-wbs.md) §P5 5.1; the B1 inventory under `check-boundary` is now zero), not delete it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F2  | wasm attributes (both positive and negative `#[cfg(... wasm32 ...)]` attributes on the same line are counted): the current tree's `src/` contains the literal `wasm32` in **29** files, **22** with actual attributes, and **7** with mentions only; `orchestrator.rs` has **10** attributes (4 positive + 6 negative) | **This is not dead code.** The wasm target is carried by an **independent shim crate**: `wasm/Cargo.toml:10-11` specifies `crate-type = ["cdylib"]`, `:18` specifies `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; the root `Cargo.toml:3`, `exclude = ["wasm", ...]`, confirms that it is a separate crate. Looking only at `crate-type = ["rlib"]` in the root `Cargo.toml:31` would incorrectly classify these branches as defensive dead code—**that inference is invalid**. CI's wasm build is at `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), invoked by `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152** lines) can call under the wasm target (`src/lib.rs:151` / `:170` / `:187` gate out `run_file` / `run_project` / `build_bytecode` as a whole). **Cleanup scope has been determined**: four wasm arms are runtime-unreachable in the playground scenario but compile-time load-bearing (their call sites are not gated); six `not(wasm32)` arms are load-bearing in the three native phase tables ⇒ **there are no directly deletable, low-risk items**—the item-by-item decisions and evidence appear in “F2 Determination” below (Decision D35: delete unreachable items and retain reachable ones; assign to P10) |
| F3  | Column structure of `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                                                         | **Landed (444a9771a)**: `TRACKING.md` gained an “implementation status” column generated from frontmatter's `impl_status` by `check_tracking.py` (five-value vocabulary, default `--`, unknown values displayed verbatim with a WARNING). Original evidence: there was only a “status” column (document status) and **no “implementation status” column**, meaning it **could not express** the error where an RFC was marked complete despite having no implementation. Only 5 of 52 RFCs had an `impl_status` field (`027` in-progress; `017`/`014`/`014b` complete; `review/027a` partial). **All 26 accepted RFCs recorded no implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                                                         | **Handled (4.4.1)**: the README now describes the actual call order of `checker.rs::check_module_impl` (refinement walk: `predicate` → `termination` → `ownership` → type-constraint solving), with parenthesized line numbers based on the current tree and function names/driver points used as anchors; it no longer claims that “lower-layer failures prevent upper layers from running” (there is actually no short-circuit); `equivalence` is described according to its real identity as a “shared type-comparison utility + a proof entry point used only by tests.” This entry serves only as a record of the completed treatment and no longer refers to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                                                | `:79` places RFC-026a in the “accepted RFCs” table, but the status column says “RFCs under review”; the “RFCs under review” subsection at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                                            | **Neither is tracked by git** (`git ls-files` returns empty), and both are excluded by `.gitignore`. **This is not a problem**; it is recorded only to prevent later audits from mistakenly concluding that “binaries were committed”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                                                   | **Landed (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-leading prefix matcher** (`trim_start().strip_prefix("(\"")` takes everything through the next quote), depends on the `("E1001", ...)` tuple syntax, and **is not a parser**. Its architecture (`parse` + `validate` + build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode shape (approximately 30 lines)**. Assign this to follow-up work in 06-cleanup-inventory.md or to a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                                            | **Landed (a2e570c, P10 S6.2)**. There are 80 constants, zero duplicates, and a `0x00..0xE2` range (span 227, **144 gaps**). The same opcode facts were once expressed in **5 places** (converged to a single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()` (`bytecode.rs:558-646`) / `size()` (`649-803`) / `opcode::opcode_name()` (`opcode.rs:120-206`) / the decoding match (`bytecode.rs:978-2302`) / 48 `translate_*` functions (`translator.rs:676-1577`). **The compiler enforces only two of them** (the dispatch table at `backends/.../executor/debug.rs:194` + the exhaustive matches in each `ops/*.rs` family); a missing arm in `opcode()` / `size()` / the decoder / an encoder is **only detected when running a `.42` artifact**. The comments in the `size()` table (`649-803`) state that their encoding differs from the actual implementation (`bytecode.rs:2181-2182`), and **there is no systematic differential test** (80 fully covered differential tests have now been added). Operator semantics also use a third parallel enumeration here (`BinaryOp`/`UnaryOp`/`CompareOp`, `bytecode.rs:70/97/106`, with another naming set for `Rem`/`Xor`/`Sar`); consolidate this as part of the opcode generation-time gate. The target vocabulary location is `middle/bytecode/opcode.rs` (moved with the bytecode-domain consolidation, eliminating the L3→L4 reverse dependency; see 01)                                 |

### F2 Determination: Reachability of wasm Attributes in `orchestrator.rs` (Decision of 2026-10-18; No Cleanup)

**Assessment surface** = the production wasm build (the shim crate built by `wasm-pack`; see the F2
row); **assessment revision**: `b5e68b3c9`. This section records only the determination and does not
create any cleanup commitment (cleanup belongs to P10 / D35).

#### One. Counting Convention (Remeasured Against the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` has **10 wasm attributes** = 4 positive (`target_arch = "wasm32"`) +
  6 negative (`not(...)`).
- The counting convention = **the `#[cfg(...)]` attribute text on the same line**, with both
  positive and negative attributes counted (this is also the convention used for the “12” in 02);
  the runtime macro `cfg!(...)` is not counted—repository-wide,
  `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` has zero matches.
- The “12” is **not an error; it is the fact of an older revision**: when `544695ea9` (the RFC-039
  design document was first committed), there were 5 positive + 7 negative = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference came from **moving a complete pair of attributes**: `6ec330d22` (WBS 4.2.2, which
  slimmed `check_project` down to a `Program` constructor and reduced `orchestrator.rs` by a net 252
  lines) moved `role_context`, together with its `not(wasm32)` implementation and `wasm32` stub,
  **to** `src/driver/helpers.rs:360/394`—`orchestrator.rs` consequently dropped from 12 to 10, while
  the mechanism itself did not disappear.
- Revision-by-revision review (actually executed for this assessment; excerpt below, with
  `6ec330d22` marking the boundary):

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

#### Two. Three-Question Criterion (Splitting It Up Prevents Misclassifying Load-Bearing Arms as Dead Code)

1. **Compile-time existence**—does this arm participate in compilation under the target in question?
2. **Runtime reachability**—under that target, is there a call chain from the playground entry
   point?
3. **Deletion cost**—will deleting it break that target's compilation (are the call sites similarly
   gated)?

#### Three. Starting Point for the Determination (Playground Entry Point and Phase Table)

- Entry point: `wasm/src/lib.rs` (now 152 lines), `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only a `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` follows `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`; `:135` has
  `SingleFile | WasmPlayground` in the same table): Parsing / Typecheck / DeadCodeAnalysis /
  ProofExecution / IrGeneration / Monomorphization—**excluding** VendorConsistency / Discovery /
  Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### Four. Item-by-Item Determination (10 Attributes in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated Object                                                        | Compiled in wasm build                      | Runtime-reachable in playground                                                                                                                                                                  | Deletion Cost (Are call sites gated?)                                                             |
| --- | ---------------------------- | ------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| 1   | `:271` positive              | wasm arm (`Ok(None)`) of `ensure_vendor_consistency` (`:267`)       | Yes                                         | **No**: the only call site, `src/driver/arms.rs:1195` (VendorConsistency arm), is not in the playground phase table                                                                              | High: `arms.rs:1195` is not gated, so deleting the arm alone ⇒ wasm compilation failure           |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (`lock_versions` emptied) | Yes                                         | **No**: call sites are `arms.rs:1221` (Discovery arm) and `src/driver/helpers.rs:686` (the Check-form reference pool `collect_package_refs`, called only from the Check branch at `arms.rs:521`) | High: same as above                                                                               |
| 3   | `:655` positive              | wasm stub of `member_context` (`:656-659`)                          | Yes                                         | **No**: the only call site is `:404` (inside the function from #2)                                                                                                                               | High: `:404` is not gated                                                                         |
| 4   | `:753` positive              | wasm stub of `dep_import_surface` (`:754-756`)                      | Yes                                         | **No**: call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), rooted at `:468` (`resolve_module_path`, inside the BFS of `discover_with_used`)           | High: same as above                                                                               |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                    | No (does not participate in the wasm build) | Not applicable                                                                                                                                                                                   | Load-bearing on native: used by `:678` / `:747`                                                   |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                           | No                                          | Not applicable                                                                                                                                                                                   | Load-bearing on native: VendorConsistency appears in three phase tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock reading)                   | No                                          | Not applicable                                                                                                                                                                                   | Load-bearing on native: Discovery appears at `program.rs:62/99/114`                               |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                      | No                                          | Not applicable                                                                                                                                                                                   | Load-bearing on native: call site `:404`                                                          |
| 9   | `:677` negative              | manifest-name reading in `resolve_in_package_root`                  | No                                          | Not applicable                                                                                                                                                                                   | Load-bearing on native: `:544/:547` ← `:468`                                                      |
| 10  | `:745` negative              | native `dep_import_surface`                                         | No                                          | Not applicable                                                                                                                                                                                   | Load-bearing on native: `:671` / `:813`                                                           |

#### Five. Conclusions

1. **The four wasm arms are runtime-unreachable in the playground scenario** (#1-#4; evidence = the
   phase table excludes the stages containing their only call sites), but they are **load-bearing at
   compile time**. Executing D35's literal instruction to “delete unreachable items” would fail to
   compile. A feasible form would be to “gate the entire project-mode subtree (`orchestrator.rs`'s
   discovery/resolution functions + the driver's VendorConsistency/Discovery arms + the
   reference-pool collection in `helpers.rs`) under wasm32”; the measured gain is 0.09%, with an
   upper bound of 0.42%, as detailed in Section Six.
2. **The six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time),
   and all are load-bearing on native (the MultiFile / Check / Lsp phase tables). “Unreachable in
   the playground ⇒ delete” **does not apply**: deleting under that criterion would directly break
   the CLI/LSP.
3. ⇒ There are **no items in this directory that can be “deleted directly at low risk.”** F2's
   cleanup benefit is limited to whether the wasm artifact becomes smaller; the measured upper bound
   is 0.42% (see Section Six).

#### Six. Measurements (2026-11-30; Assessment Surface = the wasm Artifact Delivered to the Documentation Site)

1. **Upper bound on gating benefit: 0.42%**: the release artifact `yaoxiang_wasm.wasm` is 24,139,651
   bytes (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The entire gate-able surface is approximately 100 KB: `frontend::module` 62,107
   (55 functions) + `driver::arms::Driver::linking` 33,388 + several other project-arm kilobytes;
   gating only the discovery/resolution family in `orchestrator.rs` yields 21,950 bytes (17
   functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 are
   load-bearing through the typechecker and cannot be gated.
2. **Unreachable code has already been removed by whole-program optimization**: the delivered
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path`; the entire `lsp` / `package` / `repl` trees and `std::fs` are all zero
   bytes—`lto = true` + `codegen-units = 1` already prunes by reachability.
3. **Method**: the same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes, with the additional name section); the name section was parsed to attribute each
   function-body range to its function name. The two versions' code-section function bodies total
   22,455,849 / 22,456,012 bytes (a difference of 163 bytes and one function), so the attribution
   applies to the delivered artifact.
4. **Size profile** (for subsequent size-reduction tasks): `yaoxiang` 3,365,487 bytes (13.9%),
   `core` 2,867,696, `alloc` 510,759, `std` 487,576, `wasm-bindgen` describe stub 107,103;
   `wasm-opt` is not enabled (`[package.metadata.wasm-pack.profile.release] wasm-opt = false` in
   `wasm/Cargo.toml`). Project mode accounts for less than half a percentage point of the 24 MB
   artifact; size is not the problem in this subtree.
5. **Still unverified (the sole remaining item)**: consumers outside the repository—the root crate
   does not set `publish = false`, so if a third party compiles the main crate to
   `wasm32-unknown-unknown` and calls project-mode APIs, it receives a set of silently degraded
   stubs (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` reports empty
   lock versions). This is the only practical difference between “silent degradation” and
   “compilation error,” and the sole remaining reason to gate beyond size considerations. There are
   no known consumers of this surface, so the current behavior is retained and no gating is applied
   (closed on 2026-11-30).
6. **On native, “load-bearing” = static call chain + phase table**: this determination creates no
   code changes, so there is no need for end-to-end verification after gating.

#### Seven. Appendix: Repository-Wide Count Recheck (Same Revision)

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

The “current wasm state” in 02 uses the same convention as the F2 row: the current tree contains the
literal `wasm32` in **29** files, **22** with actual `#[cfg(...)]` attributes, and **7** with
documentation-only mentions; `orchestrator.rs` has **16 occurrences** = **10 attributes** (4
positive + 6 negative) + 6 comments (the seven documentation-only mentions are `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, and `src/util/wasm_z3_shims.rs`).

## G. Gate and Criteria Findings Registry (Continuously Updated from 2026-10-06 as Each Phase Is Implemented)

`scripts/ci/check-concepts.py` ([09](09-execution-wbs.md) §P0 0.2.1, Prohibitions One A/B/C/D) was
first run on 2026-10-06. Under the division of responsibility in which “gates report only suspects,
and people adjudicate them” ([08](08-maintenance-mechanism.md) §Known Limitations), this section
records adjudication results and treatment ownership. Unexpanded matches (25 Criterion A violations
across all layers and all Criterion B suspects) will be reviewed pair by pair as the corresponding
phase is implemented.

| #   | Target                                                                                                                           | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Treatment Ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --- | -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                                                    | **Legitimate structure, not parallel representations**: a value/type tag pair maintained at a 1:1 ratio by the exhaustive `value_type()` (`value.rs:326-369`); a missed arm causes a compilation failure. However, external consumption of `ValueType` effectively amounts only to `{:?}` formatting on std/os/fs/net error paths and the constant `Void` assignment at `executor.rs:410`; its 21 variants greatly exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | P10 S5 slimming candidate: reduce it to `pub(crate)` and assess trimming; during S5, jointly adjudicate the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| G2  | Duplicate `ConstValue` (Criterion A, J=0.56)                                                                                     | **True positive**, including the f32/f64 width mismatch and live `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Recorded under E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| G3  | 11 instances of string-based type dispatch (Criterion D, true positive)                                                          | **True positive, with one root cause**: built-in container names have no single authoritative recognition point. Inventory: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` at `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts Decision 4 of #300), and `"Clone" \| "Dup"` at `trait_data.rs:187`                                                                                                                                                                                                                                                                                                                                                                                         | **P6 extended verification item**: these sites are on the typecheck / eval / middle side and are not covered by the parser data-flow scope in 03 §5.4. During P6, handle them according to the same principle in 03 §5.3 (`NameKind` is determined once; match arms no longer perform string comparisons). The copy table has already been corrected to seven sites (03 §2.3)                                                                                                                                                                                                                                                            |
| G4  | Four Criterion D false positives                                                                                                 | **Legitimate lookup / dispatch tables, not things to consolidate**: tool-installation guidance at `package/build/requirements.rs:17-25`, build-result display name at `package/vendor/mod.rs:134-139`, REPL command aliases at `repl/mod.rs:241-396` (8 arms; user-interface aliases are legitimate UX), and `parse_runtime_mode` at `util/diagnostic/mod.rs:462-468` (a historical alias with a comment at a single boundary point)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | When P9 converts these to hard failures, add a `// reason:` exemption to each site; the exemptions will be reviewed through the gate report                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| G5  | `ReleasePlan.drops` span-key mismatch (Criterion tested in P2 2.4.4, not a P0 match)                                             | **True positive; a contract defect empirically confirmed by D20**: ownership records keys by the span of the last use of the **expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up by the span of the **statement**; expression-level keys therefore never match—a corpus-wide measurement found **168 files / 373 keys** unconsumed, silently losing Drops (case-by-case evidence appears in the file header of `src/middle/core/tests/release_plan_spans.rs`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | **P4/D20** (Span key → PlanId; the behavioral surface spans approximately 168 files and must wait for the C2 criteria and corpus differential to be in place); the `test_release_plan_spans_consumed` criterion remains red (`#[ignore]`) and turns green when D20 is implemented                                                                                                                                                                                                                                                                                                                                                        |
| G6  | Three IR-metadata defects (empirically found while the P2 2.1.2 criterion `verify_loose` ran green, fulfilling D38's prediction) | **Three true positives, all fixed together with 2.1** (the corpus differential baseline compared against itself with zero differences, proving behavioral equivalence): ① The method IR's locals table was truncated to the parameter count (`ir_gen.rs` originally used `take_cur_locals(param_types.len())`)—`local_count` underestimated the true value, and the runtime silently tolerated the resulting out-of-bounds resize in `Frame::set_slot` (`frames.rs:103-105`); ② Unannotated parameters in the lambda / curry intermediate layer / function path were discarded by `filter_map` (three locations), causing the parameter count and frame layout to become misaligned—aligned with the existing method-path convention by filling the placeholder with `Int(64)`; ③ The match-result slot depended on implicit Void pre-initialization in the frame (the fallback landing point for a failed final-arm guard on the CFG is an undefined path)—`generate_match_expr_ir` now explicitly pre-initializes Void at entry | Fixed (same batch as 2.1). **The assessment scope is narrowed and recorded** (the file header of verify.rs is authoritative): temp-slot dominance is not checked (Void pre-initialization is frame semantics, and ir_gen intentionally depends on it); the credible sources for type consistency are narrowed to parameter-slot signatures + constants (ir_gen never writes `LocalSlot.ty`; every table entry uses the placeholder `Int(64)`—the complete assessment scope belongs to P7 value table 04 §262); `init_locals` is the #368 debugging-view table, not an allocation ceiling, and an out-of-bounds init Local is not checked |

## H. Inventory of Giant Functions (Pre-Release Audit Criterion, in Effect Since 2026-10-16)

> Criterion (defined by `/pre-release-audit` on 2026-10-16): a function span > 150 lines is an
> **initial screening threshold**, not a command to “report every function individually”—a complete
> list would turn the inventory into a pile of line counts and drown out new signals in the existing
> backlog. Every report entry must contain three numbers: **host line count / lines inserted in this
> change / line count before insertion**. Entries fall into two categories: **A. Existing giant
> functions into which branches were inserted** (>150 lines and >50 lines inserted); **B. New large
> functions added in this change** (almost entirely new and >100 lines). The line numbers below are
> taken from audit revision `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Giant Functions into Which Branches Were Inserted

| Function                | Location                                                    | Host Lines | Inserted This Time | Before Insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ------------------ | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1,594      | 358                | 1,236            |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                | 642              |

### B. New Large Functions

| Function                     | Location                                            | Lines | New This Time |
| ---------------------------- | --------------------------------------------------- | ----- | ------------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177           |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122           |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130           |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107           |

**Existing giant functions not included in the inventory** (≤4 lines inserted in this change;
recorded but not treated): `infer_expr` (`expressions.rs:2999`, 955 lines),
`collect_function_signature` (`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`,
441 lines), `generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Treatment Direction

- **Category A**: resolve these together with the subsequent split of `infer_call_expr` /
  `generate_call_expr_ir`—these are the two heaviest hosts in the repository, and the current
  named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for formatting a `Task` work-list-like type
  (its host is the new 180-line function); it has **different responsibilities from, and does not
  duplicate,** `increment_level_string` at `mono.rs:123` (174 lines, which rewrites hierarchy
  names), so **do not merge them**; `consumer_stage_skipped` and `local_count_of` can be split
  independently.

## Key Decisions and Rationale

The authorization is “permission for complete deletion,” but this document recommends a **different
treatment** for several items:

| Category                                                               | Treatment                                         | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------------------- | ------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                        | B1 (415 lines), B3 (dispatch chain), B6 (96 lines), B7 (empty function), C6 (14 lines), E1 (empty directory)                                                                                                                                                                                                                                                                                                                                                          |
| **Paper design documents**                                             | **Delete or rewrite**                             | After C1 and C2 are deleted, rewrite them to point to the actual implementation; rewrite C3's boundary table; **`config.js` must be cleaned up in sync** (E6)—**landed (caebf3f)**                                                                                                                                                                                                                                                                                    |
| **RFCs whose status does not match their implementation**              | **Change the status**                             | Move C4 (RFC-018) back to `draft` or add `impl_status: 'not-started'`; add `impl_status: 'not-started'` to C5 (RFC-028). **Do not delete them**—the design itself may be valuable; the problem is the inaccurate status marker. **C4/C5 both landed (444a9771a)**                                                                                                                                                                                                     |
| **Orphan tests with real assertions**                                  | **Revive, do not delete**                         | Total **1,005 lines / 78 tests**: lexer 629 lines / 55 tests + 311 lines / 16 tests hidden inside live directories (`precedence_inline` / `overload_inline` / `json`) + `package/template/tests/` 65 lines / 7 tests. **Reviving them costs one `mod` declaration and gives CI these coverage points back**. Deleting them would be a net loss                                                                                                                        |
| **Zero-call `pub` items with important semantics**                     | **Reduce visibility rather than delete**          | B2 (`TypeSystem`) and B4 (`check_type_equivalence`) should be moved to `pub(crate)` so the compiler can identify them, or given an implementation. **`is_subtype` in B4 must be retained**. Result: after B2 was narrowed, the compiler identified it as never used and it had no remaining semantic value ⇒ deleted (1d0b767); B4 was likewise identified after narrowing, but was retained and explicitly annotated under the “important semantics” rule (1d0b767)  |
| **Opcodes / instructions that cannot produce a value**                 | **Add a construction point or delete the opcode** | B8 (`TailCall`) and B9 (`Switch`; the opcode round-trip test explicitly records it in `WHITELIST=["SWITCH"]`). B10 was completed under D33 (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the task 3.20.29 commit message) and was removed from this backlog. The remaining item has three possible treatments and cannot remain as-is; D32/D33/D34 have been adjudicated and are to be implemented with the `.42` version bump |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e (D52)**           | Two real losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                             |
| **Valid code without module identity**                                 | **Refactor, do not delete**                       | F1 (`semantic_tokens.rs`): change `include!` to a genuine `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                            |
| **Items requiring a decision**                                         | **List as open questions**                        | F2's wasm32 cleanup is registered under [09](09-execution-wbs.md) §P10 **S7** (gate the wasm32 project-mode subtree; User Decision B on 2026-10-18), but was closed as **not implemented** on 2026-11-30 after measurement (the upper bound was 0.42%, which did not justify adding cfg to 31 call sites; the three previously unverified points have been filled in; see “F2 Determination” §Six). Layer-order correction will expose new diagnostics                |

### Directions Not Adopted

- **Treat everything as “complete deletion,” including orphan tests**—the 1,005 lines of tests with
  real assertions are assets. The deletion cost is one `mod` declaration, while the benefit is that
  CI regains the coverage. The authorization means “may be deleted,” not “should be deleted.”
- **Only add gates without changing code**—gates can prevent regression, but B1's 415 lines, the
  dispatch chain, and the 96-line dead ladder **already exist**; gates would merely freeze them in
  the baseline.
- **Keep RFC-018 / RFC-028 at `accepted` and only supplement the documentation**—`rfc/index.md:131`
  defines “accepted” as “enters the implementation phase,” so readers will reasonably assume that an
  implementation exists. `TRACKING.md` already has the precedent of an `impl_status` field (5 RFCs
  use it), and the cost of adding the field is far lower than the cost of an inaccurate status.

## Implementation Points

**This document does not require an equivalence oracle** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item must still be confirmed to
have no references**. In RFC-039's global phase sequence, S1 corresponds to P1, and S2-S6 correspond
to P10.

| Phase | Content                                                                                                                                          | Acceptance                                                                                                                                                                                                                                                                      |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphan tests with assertions (**1,005 lines / 78 tests**)                                                                                 | The test counts for the lexer / pratt / passes / emitter / template modules increase in `cargo test`; **real defects are expected to be exposed** (the overflow path in `literals.rs` and invalid `\x`/`\u` escapes have never been tested), so time must be reserved for fixes |
| S2    | Delete pure-placeholder dead code (B1/B3/B6/B7 through 05/C6/E1)                                                                                 | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                        |
| S3    | Handle paper design documents (C1-C3 + clean up `config.js` in sync for E6)                                                                      | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                             |
| S4    | Correct RFC status (C4/C5/F3—add an “implementation status” column to `TRACKING.md`)                                                             | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically, **do not edit it manually**)                                                                                                                                                         |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                                     | The compiler can identify the genuinely dead code                                                                                                                                                                                                                               |
| S6    | Implement decisions for opcodes that cannot produce values (B8/B9/F8 pending, following D32/D33/D34; **B10 is complete**)                        | Delete the `Switch` / `TailCall` dead paths; implement the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the task 3.20.29 commit message)                                                          |
| S7    | Convert `include!` to a module (F1; implementation steps belong to [09](09-execution-wbs.md) §P5 5.1) + correct layer order (F4, under P4 4.4.1) | See `02-stage-contract.md`                                                                                                                                                                                                                                                      |

**S1 must be done first, and time for defect fixes must be reserved.** Its value is not “cleanup”;
it is **restoring CI's ability to run 1,005 lines / 78 tests that have never executed**. Until then,
every judgment about test coverage rests on false numbers.

## Known Limitations and Risks

- **S1 will expose real defects.** The four radix scanners in `literals.rs` have four isomorphic
  branches that “continue consuming after overflow without reporting an error,” the entire
  `scan_leading_dot` function has never been tested, and the invalid `\x`/`\u` escape paths have
  never been tested. After the tests are revived, the code will probably need to be fixed, delaying
  subsequent refactoring.
- **B9/B10 involve language-behavior decisions.** Whether `Switch` and `UnaryOp::Not` should receive
  construction points or have their opcodes deleted requires consideration of whether they are part
  of the public surface on which released corpus data depends.
- **After C1-C3 are deleted, cross-file-analysis capability documentation will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can only find “unreachable” code, not code that is “reachable but
  meaningless.”** Judgments other than Form 2 must be made manually item by item, and **this
  inventory does not constitute an exhaustive proof**.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types (B2, B4)
  cannot be discovered automatically by the compiler and must be found through searches.
- **Deleting the half-finished removal from RFC-023** (B1) fulfills the decision that “closures have
  been removed from the language”; **correcting status distortion** (C4/C5/F3) restores the
  reference value of `TRACKING.md`.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for the
> item-by-item decisions. **No pending items remain in this document.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  source decision for the B1 residue
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — the unwired `§4.1` runtime check insertion from B3
- [RFC-018 LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Cache and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — official home for C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — governing overall design
- [Refactoring Equivalence Oracle](07-equivalence-oracle.md) — criteria requirements for the C6
  category
- `src/frontend/core/typecheck/layers/README.md` — the proof layer's actual call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — example of a generation-time gate in this repository

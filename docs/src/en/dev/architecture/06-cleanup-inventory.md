# Dead Code and Paper-Only Design Cleanup

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria tiers, and execution-phase order are covered in the main RFC-039 text;
> see [the index for this directory](index.md) for the positioning of each companion document.

## Positioning and Scope

This document provides an inventory of dead code and paper-only designs in the YaoXiang repository,
assessment methods, item-by-item disposition decisions, and execution order. There are four
categories of cleanup target:

| Category                                                                  | Scale                                                                  |
| ------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Files that have never participated in compilation                         | 24 files / 2,628 lines (of which 23 are genuine orphans / 1,081 lines) |
| Dead code that is compiled but never called                               | 1,500+ lines                                                           |
| Design documents describing an architecture that never existed            | Three documents under `docs/src/dev/design/check/`                     |
| Features attached to the default entry point, with no tests and no output | 1,152 lines under `src/repl/`                                          |

**The authorized scope permits outright deletion** (decision of 2026-10-03). However, this document
recommends treatment for several items that runs **counter to “direct deletion”**—the rationale is
given in [Key Decisions and Rationale](#key-decisions-and-rationale).

This document **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
stage contracts (see `02-stage-contract.md`), or criterion design (see `07-equivalence-oracle.md`).
The entire unwired `layers/dispatch.rs` chain recorded as B3 is handled as part of S2.

## Current State

### Three Liability Patterns of Dead Code

**Pattern 1: Placeholder.** The code exists and appears to be doing something, but does nothing in
practice.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero call sites** in
  the compiler. It is the “runtime check insertion” mechanism designed in `RFC-027 §4.1` and is
  **completely unwired**.
- `check_type_equivalence` at `src/frontend/core/sema/layers/equivalence.rs:391` (the `ProofContext`
  entry point) is called only by three test modules within the crate; **its visibility has already
  been narrowed to `pub(crate)` (1d0b767, P10 S5)**. **Note** that `is_subtype` in the same file is
  used in production by `inference/assignment.rs:17`, so **the entire file cannot be deleted**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It is **not a second execution backend**—the
  `Executor` trait at `backends/mod.rs:356` currently has only one implementor (the interpreter).
  This point needs clarification because the directory name is potentially misleading.

**Pattern 2: Residue.** An upstream decision has been made, but its deletion was only half
completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) contains residual definitions for six
  types: `FunctionInstance` (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance`
  (724), `ClosureSpecializationKey` (760), and `CaptureVariable`. **The source is clear**: when
  `RFC-023` deprecated the “closure capture model,” it stated that it would “delete approximately
  850 lines of code along with the closure model.” These 415 lines are the surviving remnant of
  those 850 lines—**the deletion was only half completed**. **Verification**: a whole-repository
  word-boundary search for these six types produced **zero hits outside `instance.rs`** (including
  in tests). The `pub use passes::mono::instance::*;` at `middle/mod.rs:40` is merely a glob
  re-export and does not constitute consumption.

**Pattern 3: False Coverage.** This is the most dangerous pattern—**it makes the repository look
more reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` contains only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nowhere is
`mod tests;` declared**, so the entire `lexer/tests/` subtree—13 files and 686 lines—**has never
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

(`fstring.rs`, 90 lines / 11 tests, is indeed compiled, but through the `#[path]` bypass rather than
`mod tests;`; `mod.rs`, 38 lines, is the declaration file and contains no assertions.)

**Only one file, with 12 tests, actually runs at the lexer layer, and all of them test only the raw
brace protocol of f-strings.**

The danger of this pattern lies in the fact that `cargo test` does not fail—tests that never ran
cannot fail—and CI has neither a test-count baseline nor a wiring check.

### Paper-Only Design

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “the design was completed but not implemented”; rather, **the
documents describe a different system that never existed**, while presenting “a possible future
design” as a flaw in an implemented system.

## Method and Confidence Statement

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, all 509 `.rs` files are parsed
for `mod` / `pub mod` / `#[path]` declarations. A module graph is constructed and analyzed for
reachability using BFS. `include!` targets are assessed separately and are not counted toward
reachability.

**This method has known false-positive patterns, two of which were actually encountered while
writing this document:**

1. `Split-Path` returns `\` on Windows, which does not match keys using forward slashes → this
   temporarily produced a false report of 499 orphans
2. **The submodule directory of a non-`mod.rs` file is `its own name/`, not `parent directory/`** →
   `mod tests` in `orchestrator.rs` was parsed as `src/frontend/module/tests/`, nearly classifying
   753 lines of live tests as dead code

Therefore, **every conclusion was double-confirmed through “actually reading the file + actually
searching for references.”** Items that failed secondary confirmation were not included in this
document.

### Line-Count Convention

All line counts in this document were obtained with `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by approximately 5%** (for
example, `manifesto.md` is reported as 658 lines with `-Line`, versus an actual 893). An earlier
analysis of this repository produced an artificially low total due to this counting convention; the
figures here have been corrected.

### Known Limitations

- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code**. Patterns beyond the second one require item-by-item human judgment.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types must be
  found through searches and are not covered by this method.
- This document does not involve running the compiler, so all “never ran” conclusions are based on
  static analysis.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** `semantic_tokens.rs` falls under Pattern 4 (see Section F),
leaving **23 genuine orphan files / 1,081 lines**.

| Path                                                          | Scale                   | Content                                                                       | Basis for classification                                                                                                                                                                                       |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/lexer/tests/` **entire 13-file subtree**   | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod` entries; the only test declaration at `:104-106` is a `#[path]` pointing to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| `src/frontend/pipeline/tests/` 3 files                        | 14 lines                | All are placeholder documentation comments, with 0 assertions                 | `src/frontend/pipeline.rs` (740 lines) contains no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declaration anywhere (`Select-String` returns zero matches)                                                  |
| `src/package/template/tests/` 3 files                         | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | `src/package/template/mod.rs` (7 lines) declares only `mod gitignore; mod main_yx;`, with no `mod tests;`                                                                                                      |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                                |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same as above                                                                 | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                                   |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same as above                                                                 | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                                           |

**The final three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories, and each directory’s `mod.rs` appears complete, making them more
deceptive than an entirely orphaned directory.

Two other files under `lexer/tests/` fall under the “declared but omitted” pattern, but they are
already included in the 629 lines in the first row and **are not counted twice**: `lexer_mod.rs` (89
lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod` entries but not `mod lexer_mod;`) and
`symbols.rs` (70 lines / 3 tests, same issue).

**Total real tests that have never run: 1,005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`**: it tests the production-unused `Precedence`
enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if it were wired in,
it would still be testing a dead path.

Another item hidden among the 23 orphans is `src/frontend/core/typecheck/tests/semantic_db.rs` (5
lines, 0 tests): `typecheck/tests/mod.rs` declares 23 test modules but omits this one—the file
consists of a single `use` line and is pure residue. When S1 revives the test suite, it should be
deleted or given assertions as part of the wiring work.

## B. Dead Code That Is Compiled but Never Called

| #   | Location                                                                                              | Scale                   | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | ----------------------------------------------------------------------------------------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                          | 415 lines / 6 types     | **Deleted (8571889e0, P10 S2)**: a whole-repository word-boundary search found zero hits outside `instance.rs` (including tests). Source: RFC-023 declared the deletion of approximately 850 lines, but only half were removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| B2  | `src/frontend/core/sema/inference/types.rs` (previously `typecheck/inference/types.rs`)               | 36 lines                | `TypeSystem` + **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original note of “four pure functions” was inaccurate). The only reference chain is `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs` (both mere re-exports), with zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**; the two declaration lines were removed as well                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| B3  | Entire `src/frontend/core/typecheck/layers/dispatch.rs` chain                                         | —                       | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` had zero call sites. RFC-027 §4.1’s runtime check insertion was unwired. Note that it was declared in `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (previously `typecheck/layers/equivalence.rs:216`) | —                       | `check_type_equivalence` is called only by tests. **Its visibility was narrowed to `pub(crate)` and it was annotated with `#[allow(dead_code)]` as a “compatibility entry point with no production callers” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be retained** (used in production by `inference/assignment.rs:17`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                               | Strategy 2              | Self-described as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                      | 96 lines                | **Eliminated (`3e216b443` removed the enum; `precedence_inline` was wired in by `0865d690d`, and `pratt/tests/mod.rs` now declares the module)**: the `Precedence` enum + `PrecedenceContext`. **Their sole external referrer was `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—and that test file itself was never compiled** (`pratt/tests/mod.rs` declares only `led`/`nud`/`precedence`). Therefore, **both had to be removed together**: removing only the test would leave 96 lines of dead code, while removing only the enum would cause the test to fail compilation                                                                                                                                                                                                                                                                                                                                                  |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                      | Approximately 120 lines | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active old-syntax rejection gates, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) consists only of the comment `// old syntax removed`, but **the function consumes no token after being called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The disposition is to review the behavior together with 05-frontend-paradigm.md (Decision D27: delete naturally as the grammar migrates), rather than directly deleting it as dead code**                                                                                                                                                                                                                                                                 |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                     | —                       | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide occurrences were match arms, with no construction site. The “no generation site (dead path)” comment at `bytecode.rs:2156` is **accurate** (the encoding branches at `translator.rs:530`/`1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| B9  | `Switch` opcode                                                                                       | —                       | **Completed (7e.1 `92b3229` reclaimed the opcode value and removed the variant)**. `backends/common/opcode.rs` defines it, and it has a variant, `opcode()`/`size()` arms, and a decoding arm, **but there are zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It has been explicitly registered as a known dead path by tests**: `WHITELIST: &[&str] = &["SWITCH"]` in `tests/bytecode.rs:1035-1040` (the check fails if the set difference is non-empty)                                                                                                                                                                                                                                                                                                                                                                                                             |
| B10 | `UnaryOp::Not` (bytecode unary logical negation)                                                      | —                       | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that the `opcode()` encoding ignored the `op` field (Not and Neg both emitted `I64_NEG`), and the decoder constructed only `Neg`—the encoding/decoding round trip rewrote logical negation as negation (`.42` direct execution turned `!x` into `-x`; the interpreter’s in-memory Neg-on-Bool compensation arm happened to produce the correct answer, so the defect surface was encoding fidelity rather than an incorrect current result). The fix added a dedicated instruction code, `I64_NOT` (0x2C): `opcode()` now branches on the `op` field + a new decoding arm restores `Not` + the translator’s `Not` arm emits it + `opcode_name` registers it; the executor’s existing `Not` execution arm is connected naturally; the old `.42` `I64_NEG` decoding behavior is unchanged. See the commit message for task 3.20.29 for the criterion chain |
| B11 | Four `#[allow(dead_code)]` occurrences                                                                | —                       | `ParamOwnership` in `ownership.rs:36` / `hint_prefix` in `emitter/text.rs:237` (both are genuine dead code); `Z3_solver_get_reason_unknown` in `proof/smt/z3_ffi.rs:104` (a conservative exemption for an extern binding, **properly retained**); `docs_path_for` in `std/tests/stdlib_docs.rs:250` (test helper)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| B12 | `Expr::FnDef` at `src/frontend/core/parser/ast.rs:37-43`                                              | —                       | **Zero production construction sites** (the only construction site is a test manually creating the node at `parser/tests/ast.rs:828`), but there are **12 production consumers + 2 exhaustive-match arms** (the complete list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, `layers/termination.rs:752`, plus `Expr::span()` at `ast.rs:1026` and `expr_end_line` at `pratt/mod.rs:47`. Actual function definitions use `Expr::Lambda` (`nud.rs:425-429`) + `StmtKind::Assign` (`declarations.rs:462-479`). Deletion is assigned to P6 (the 16-item change list in 03 §5.5)                                           |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                               | —                       | The repository contains only consumer arms and **no construction sites** (as with B8), and their payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits the no-op placeholder `vec![0, 0, 0]`. **WBS 6.6.11 deleted them** (the two variants + all `normalize`/`verify`/`mono`/`translator` consumer arms + the now-orphaned `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast`); a grep of 216 IR snapshots found zero matches for this pattern. **The deletion does not affect syntax-level `as` support**, but it makes the existing gap that “`as` semantics have not been implemented” more visible ⇒ the gap and evidence chain are recorded in the task 6.6.11 commit message, with a corresponding SPEC note in `docs/src/reference/language-spec/syntax.md` §2.6                                                                          |

## C. Paper-Only Design

| #   | Object                                                                          | Scale                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: the described `CheckSession` (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` had **zero repository-wide matches**. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` internally (the full path); `:46` also cites busy-wait debouncing in `command.rs`—but **`command.rs` contains neither `Instant` nor `recv_timeout`** (the only repository-wide occurrence of `recv_timeout` is in `backends/runtime/tests/facade.rs`)                 |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that the placeholder implementation under `traits/` (coherence / impl_check / object_safety / resolution) is incomplete—but **the `traits/` directory does not exist** (`Test-Path` = False), and all these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates a separate Compiler for each file—**the function does not exist** and appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                                       |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: rewritten around the 12-stage table and actual entry points, correcting the two hard errors claiming it “only does the first two steps” and “performs incremental watch checks.” Original evidence: `:14` claims that “watch mode rechecks only affected files,” and `:27` claims that “check only does the first two steps.” Actual behavior: `check_project` also performs vendor consistency checks, project role classification, dead-code analysis, and W1006; the `Check` subcommand in `main.rs` **has no `--watch` flag** (every `#[arg]` declaration was checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Implemented (444a9771a, P10 S4)**: moved back to `draft/` under D46, with `index.md` and all repository links updated. Original evidence: the AOT matches in `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **all comments**. `Cargo.toml` contains no cranelift / llvm / inkwell. `:861-876` retained an implementation checklist with every item marked `- [ ]`, while the status was `accepted`                                                                                                                                                                        |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Implemented (444a9771a)**: added `impl_status: 'not-started'`, and `TRACKING.md` shows “not started.” Original evidence: `028-jit-compiler.md:99-126` requires six files under `src/backends/jit/` plus `middle/passes/ir_normalize.rs`, **none of which exist**. Its status is `draft` (which is more honest)                                                                                                                                                                                                                                                                                                 |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **physical evidence**: the filenames precisely correspond to the `ModuleCache` and incremental scheduling described in C1. **Someone created test skeletons according to the design, discovered that the pipeline had no corresponding implementation, and left them unfinished**                                                                                                                                                                                                                                                                                               |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | The `//! §6.1: CheckSession incremental checking` at `util/diagnostic/tests/mod.rs:4` and the `§4.4` / `§5.2` references at `mod_tests.rs:4` point to this **gitignored planning document** (`.gitignore` contains `superpowers/`). These § references are **archaeological references to a deprecated API**                                                                                                                                                                                                                                                                                                     |

### Actual Location of the Cross-File Analysis Implementation

The cross-file analysis capabilities described by C1-C3 **do genuinely exist**, but under entirely
different paths:

| Component           | Location                              | Lines                   |
| ------------------- | ------------------------------------- | ----------------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439                     |
| Resolver            | `src/frontend/module/resolver.rs`     | 195                     |
| Role classification | `src/frontend/module/roles.rs`        | 388                     |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206                     |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528                   |
| **Total**           |                                       | **Approximately 2,670** |

Therefore, the disposition for C1-C3 is **not to delete the capabilities, but to delete the
misleading documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### Clarification on the Treatment of RFC-019

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` is **already under the `deprecated/`
directory**, and the residual review found it **clean** (`homoicon` has zero repository-wide
matches; the document ends with an honest conclusion stating, “If restarted in the future, begin
with proof/prototype experiments rather than the RFC”). **It requires no additional treatment**—this
item was included in the authorization inventory, but review confirmed that it is already in its
final state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains four files totaling **1,152 lines**, with **zero `#[cfg(test)]` and zero
`#[test]`**. Meanwhile, `src/main.rs:440` contains
`args.command.unwrap_or(Commands::Repl)`—**running `yaoxiang` without arguments directly enters the
REPL**.

| #   | Fact                                         | Evidence                                                                                                                                                                                                                                                                                                                                                                                                             |
| --- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed** | It occurs only twice under `src/repl/`: at the definition in `eval.rs:23` and in a **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code, and **the REPL never echoes any evaluation result**                                                                                                                                                                               |
| D2  | **No cross-round state**                     | `extract_definitions` (`eval.rs:345-377`) only calls `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` does not inject historical definitions either. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` exists solely to support completion and does not participate in evaluation                  |
| D3  | **Wrapping syntax is probably obsolete**     | `eval.rs:314`/`316` produces `main() -> () = () => { code }` (the old-style `name() -> Ret` function declaration header), whereas the current specification form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the specification table in RFC-007:94 is entirely `name: (a: Type) -> Ret`). **This was not verified by running the compiler; if true, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                           | `mod.rs:454-466` only prints two lines of explanatory text and returns; breakpoints are stored (`mod.rs:319`), but **the interpreter never queries them**                                                                                                                                                                                                                                                            |
| D5  | `:history` is a stub                         | `mod.rs:387` prints "not yet implemented"                                                                                                                                                                                                                                                                                                                                                                            |
| D6  | Duplicates `lib.rs`                          | `eval_code` in `lib.rs:85` and `wrap_code` in `repl/eval.rs` are **two independent implementations of “automatically wrap main”**, and their wrapping forms differ                                                                                                                                                                                                                                                   |

## E. Local Cleanup Items

| #   | Location                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists (the directory is absent from the current tree)**: a root-level empty directory tree. It was almost certainly caused by concatenating the string `"undefined"` into a path somewhere. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                               |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic path is predictable. Replace it with meaningful fallback output                                                                                                                                                                                                                                                                                                                                                    |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 near-duplicate lines**, differing only in dependency source and two path-dependency skip cases. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                    |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Old function syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax` (`:120-122`) contains only one comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                      |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “tool design” sidebar explicitly lists `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1-C3 document deletions are performed, this section must be cleaned up in sync**, or the documentation site will contain 404 links. **Already cleaned up (caebf3f)**: actual behavior is at `:413-414`; the sidebar now contains only `check command` and `diagnostic system`                                                                                                                                                                                               |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent widths (f32 × f64)**; there are no `From` / `TryFrom` implementations, and handwritten conversions are scattered across call sites (`const_eval.rs` / `ir_gen.rs`). `kind()` at `const_data.rs:44` has a live `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: merge into one definition + introduce explicit conversions + replace `todo!()` with fallback output; assign to P10 (local cleanup items)**. Registered at the 2026-10-06 P0 gate (Criterion A, J=0.56)                    |
| E8  | Semantically duplicate downstream mappings from `Literal` (Prohibition Three A)                         | There are at least three equivalent `Literal → MonoType` arms (`inference/expressions.rs`, `checker.rs`, and the deleted `inference/patterns.rs`—the third disappeared with orphan module #596); there are 19 handwritten `Literal → ir::ConstValue` mappings (`ir_gen.rs`) and four handwritten `Literal → const_data::ConstValue` mappings (`const_eval.rs`), with no shared conversion point. **Disposition: move the three typecheck-side locations to a shared layer under P6; consolidate the `ir_gen` / `const_eval` side together with the E7 `ConstValue` merge under P10**. Registered at the 2026-10-06 P0 gate |

### Data Loss: Two Locations, Not Three

`impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) originally had three hardcoded
discards. After the 7e review, there were two genuine losses and one false positive:

| Line (old) | Discarded content                | Review conclusion                                                                                                                                                                       |
| ---------- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Genuine loss**: now persisted by v5 (7e.1)                                                                                                                                            |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: the field has no producer and no consumer, and the language layer has no throw/try/catch (RFC-030/036) ⇒ dead field, not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: now persisted by v5 (7e.3), with the carrier unified as `MonoType` (7e.4)                                                                                             |

Criterion: an empty table with no producer is not lost data; it is a dead path (the same criterion
as D32). The `.42` `VERSION` was raised from 4 to 5 once to cover both genuine losses (Decision
D52). This is listed only to prevent it from being mistakenly cleaned up as “dead code.”

## F. Do Not Delete, but Mark or Decide

| #   | Object                                                                                                                                                                                                                                                                                       | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**now a real `mod`**: 1,553 lines)                                                                                                                                                                                                 | **Not dead code**. It used to be appended to the end of `checker.rs` through `include!` (the repository’s only `include!` occurrence). The file **was not declared as any module** (`grep 'mod semantic_tokens'` returns zero repository-wide matches); its first line was directly `impl TypeChecker {`, with no `use` header of its own, and `checker/` contained only that one file. Consequences: it had no module identity, visibility isolation was ineffective, rust-analyzer navigation and symbol search were broken, and the toolchain treated it as part of `checker.rs`. At the time, the real size of the `checker` module was 5618+1547 ≈ 7165 lines (now `checker.rs` is 4,167 lines + three submodules under `checker/` at 1,553/1,107/470 lines). **Corrective action: make it a real `mod`** (clearing the B1 inventory in `check-boundary`), not delete it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| F2  | wasm attributes (both positive and negative forms on the same line are counted): the current `src/` tree contains the literal `wasm32` in **29** files, **22** with actual attributes, and **7** mention-only occurrences; `orchestrator.rs` has **10** attributes (4 positive + 6 negative) | **Not dead code.** The wasm target is carried by an **independent shim crate**: `wasm/Cargo.toml:10-11` specifies `crate-type = ["cdylib"]`, `:18` specifies `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; the root `Cargo.toml:3` excludes `wasm` precisely because it is an independent crate. Looking only at the root `Cargo.toml:31` `crate-type = ["rlib"]` would misclassify these branches as defensive dead code—**that inference is invalid**. The CI wasm build is at `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), invoked by `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which APIs of the main crate `wasm/src/lib.rs` (now **152** lines) can call under the wasm target (`src/lib.rs:151` / `:170` / `:187` gate out `run_file` / `run_project` / `build_bytecode` as a whole). **The cleanup scope has been determined**: four wasm arms are unreachable at runtime in the playground scenario but load-bearing at compile time (their call sites are not gated); six `not(wasm32)` arms are load-bearing across the native three-stage tables ⇒ **there are no low-risk items that can be deleted directly**—the item-by-item assessment and evidence appear in “F2 Assessment” below (Decision D35: delete unreachable items and retain reachable ones)         |
| F3  | Column structure in `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                               | **Implemented (444a9771a)**: `TRACKING.md` gained an “implementation status” column, generated by `check_tracking.py` from the frontmatter’s `impl_status` (a five-value vocabulary, defaulting to `--`, with unknown values displayed unchanged and a WARNING emitted). Original evidence: there was only a “status” column (document status), and **no “implementation status” column**—meaning it **could not express** the error “an RFC is marked complete but the code does not exist.” Only 5 of 52 RFCs repository-wide had an `impl_status` field (`027` in-progress; `017`/`014`/`014b` complete; `review/027a` partial). **None of the 26 accepted RFCs recorded implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                               | **Handled (4.4.1)**: the README now describes the actual call sequence of `checker.rs::check_module_impl` (refinement traversal `predicate` → `termination` → `ownership` → type-constraint solving), with line numbers taken from the current tree and function names/driver points used as anchors; it no longer claims that “an upper layer does not run after a lower layer fails” (there is no short-circuiting in practice); `equivalence` is described by its true identity as a “shared type-comparison utility + proof entry point used only by tests.” This entry serves only as a record of completed treatment and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                      | `:79` places RFC-026a in the “accepted RFCs” table while its status column says “RFC under review”; the “RFCs under review” section at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                  | **Neither is tracked by Git** (`git ls-files` returns empty), and both are excluded by `.gitignore`. **Not a problem**; recorded only to prevent later audits from mistakenly classifying them as “committed binaries”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                         | **Implemented (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-leading prefix matcher** (`trim_start().strip_prefix("(")` takes it through to the next quote), depends on the `("E1001", ...)` tuple syntax, and **is not a parser**. Its architecture (`parse` + `validate` + a build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode shape (approximately 30 lines)**. Assign this to follow-up work in 06-cleanup-inventory.md or to a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                  | **Implemented (a2e570c, P10 S6.2)**. There are 80 constants, 0 duplicates, and a range of `0x00..0xE2` (span 227, **144 gaps**). The same opcode facts were once expressed in **5 places** (consolidated into the single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()` (`bytecode.rs:558-646`) / `size()` (`649-803`) / `opcode::opcode_name()` (`opcode.rs:120-206`) / decoding match (`bytecode.rs:978-2302`) / 48 `translate_*` functions (`translator.rs:676-1577`). **The compiler enforces only two of these** (the dispatch table in `backends/.../executor/debug.rs:194` + exhaustive matches in the `ops/*.rs` function families); a missing `opcode()` / `size()` / decoding arm / encoder entry fails only when running a `.42` artifact. The comments in the `size()` table (`649-803`) describe an encoding that differs from the actual implementation (`bytecode.rs:2181-2182`), and there was **no systematic differential test** (80 full-coverage differential tests have now been added). Operator semantics also follow a third parallel enumeration (`BinaryOp`/`UnaryOp`/`CompareOp`, `bytecode.rs:70/97/106`), with `Rem`/`Xor`/`Sar` introducing yet another naming scheme; consolidate this together with the opcode-generation-time gate. The target location for the vocabulary is `middle/bytecode/opcode.rs` (migrated together with the bytecode-domain merge, eliminating the L3→L4 reverse dependency; see 01) |

### F2 Assessment: wasm Attribute Reachability in `orchestrator.rs` (Assessment of 2026-10-18; No Cleanup)

**Assessment surface** = the wasm production build (the shim crate built by `wasm-pack`, see the F2
row); **assessment revision** `b5e68b3c9`. This section records only the assessment conclusion and
makes no cleanup commitment (cleanup belongs to P10 / D35).

#### I. Counting Convention (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` contains **10 wasm attributes** = 4 positive
  (`target_arch = "wasm32"`) + 6 negative (`not(...)`).
- The counting convention is **the text of the `#[cfg(...)]` attribute on the same line**, counting
  both positive and negative forms (this is also the convention used for the “12” in 02); runtime
  `cfg!(...)` macros are not counted—there are zero repository-wide matches for
  `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'`.
- The difference from “12” is **not an error**; it is **a fact of an older revision**: when
  `544695ea9` (the RFC-039 design document was first committed), there were 5 positive + 7 negative
  = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference comes from **a pair of attributes being moved out as a pair**: `6ec330d22` (WBS
  4.2.2, which reduced `check_project` to a `Program` constructor and deleted 252 net lines from
  `orchestrator.rs`) moved `role_context`, together with its `not(wasm32)` implementation and
  `wasm32` stub, to `src/driver/helpers.rs:360/394`—therefore `orchestrator.rs` dropped from 12 to
  10, while the mechanism itself did not disappear.
- Revision-by-revision review (actually executed this time; the excerpt below uses `6ec330d22` as
  the old/new boundary):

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

#### II. Three-Question Criterion (Splitting It Prevents Load-Bearing Arms from Being Misclassified as Dead Code)

1. **Compile-time existence**—does this arm participate in compilation under the target in question?
2. **Runtime reachability**—does a call chain from the playground entry point exist under that
   target?
3. **Deletion cost**—will deleting it break compilation for that target (are the call sites equally
   gated)?

#### III. Assessment Starting Point (Playground Entry Point and Stage Table)

- Entry point: `wasm/src/lib.rs` (now 152 lines) `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` uses `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`;
  `SingleFile | WasmPlayground` appears together in the table at `:135`): Parsing / Typecheck /
  DeadCodeAnalysis / ProofExecution / IrGeneration / Monomorphization—**excluding**
  VendorConsistency / Discovery / Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### IV. Item-by-Item Assessment (10 Items in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated object                                                      | Compiled in wasm build          | Reachable at playground runtime                                                                                                                                                                    | Deletion cost (are call sites gated?)                                                          |
| --- | ---------------------------- | ----------------------------------------------------------------- | ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| 1   | `:271` positive              | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)     | Yes                             | **No**: the sole call site, `src/driver/arms.rs:1195` (the VendorConsistency arm), is not in the playground stage table                                                                            | High: `arms.rs:1195` is not gated; deleting the arm alone ⇒ wasm compilation fails             |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (empty `lock_versions`) | Yes                             | **No**: call sites are `arms.rs:1221` (the Discovery arm) and `src/driver/helpers.rs:686` (the Check-form reference pool `collect_package_refs`, called only by the Check branch at `arms.rs:521`) | High: as above                                                                                 |
| 3   | `:655` positive              | wasm stub for `member_context` (`:656-659`)                       | Yes                             | **No**: the sole call site is `:404` (inside the function from #2)                                                                                                                                 | High: `:404` is not gated                                                                      |
| 4   | `:753` positive              | wasm stub for `dep_import_surface` (`:754-756`)                   | Yes                             | **No**: call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), rooted at `:468` (`resolve_module_path`, inside the BFS in `discover_with_used`)             | High: as above                                                                                 |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                  | No (not part of the wasm build) | Not applicable                                                                                                                                                                                     | Native load-bearing: used at `:678` / `:747`                                                   |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                         | No                              | Not applicable                                                                                                                                                                                     | Native load-bearing: VendorConsistency appears in three stage tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock loading)                 | No                              | Not applicable                                                                                                                                                                                     | Native load-bearing: Discovery appears at `program.rs:62/99/114`                               |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                    | No                              | Not applicable                                                                                                                                                                                     | Native load-bearing: call site `:404`                                                          |
| 9   | `:677` negative              | manifest-name loading in `resolve_in_package_root`                | No                              | Not applicable                                                                                                                                                                                     | Native load-bearing: `:544/:547` ← `:468`                                                      |
| 10  | `:745` negative              | native `dep_import_surface`                                       | No                              | Not applicable                                                                                                                                                                                     | Native load-bearing: `:671` / `:813`                                                           |

#### V. Conclusions

1. **The four wasm arms are unreachable at runtime in the playground scenario** (#1-#4; the evidence
   is that their sole call sites belong to stages absent from the stage table), but they are
   **load-bearing at compile time**. Executing D35’s literal “delete unreachable items” directly
   would fail compilation—a feasible form would be to “gate the entire project-mode subtree (the
   discovery/resolution functions in `orchestrator.rs` + the VendorConsistency/Discovery arms in the
   driver + reference-pool collection in `helpers.rs`) on wasm32”; the measured benefit is 0.09%,
   with an upper bound of 0.42%, as detailed in Section VI.
2. **The six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time),
   and all are load-bearing on the native side (the MultiFile / Check / Lsp stage tables).
   “Unreachable in the playground ⇒ delete” **does not apply**: deleting them under that criterion
   would directly break the CLI/LSP.
3. ⇒ This directory has **no “directly deletable, low-risk” items**; F2’s cleanup benefit is limited
   to “whether the wasm artifact becomes smaller,” whose upper bound is 0.42% (see Section VI).

#### VI. Measurement (2026-11-30; Assessment Surface = the wasm Artifact Delivered to the Documentation Site)

1. **Upper bound on gating benefit: 0.42%**: the release delivery artifact `yaoxiang_wasm.wasm` is
   24,139,651 bytes
   (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The entire gateable surface is approximately 100 KB: `frontend::module` 62,107 (55
   functions) + `driver::arms::Driver::linking` 33,388 + several KB for the remaining project arms;
   gating only the discovery/resolution family in `orchestrator.rs` yields 21,950 bytes (17
   functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 are
   load-bearing through the typechecker and cannot be gated.
2. **Unreachable code has already been removed by whole-program optimization**: the delivery
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, or
   `resolve_module_path`; the entire `lsp` / `package` / `repl` trees and `std::fs` are 0
   bytes—`lto = true` + `codegen-units = 1` has already pruned them according to reachability.
3. **Method**: the same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes, with the difference residing in the name section); the name section was parsed to
   attribute function-body bytes to function names. The combined function-body bytes in the code
   sections of the two versions are 22,455,849 / 22,456,012 bytes (a difference of 163 bytes and one
   function), so the attribution applies to the delivery artifact.
4. **Size profile** (for future size-related tasks): `yaoxiang` 3,365,487 bytes (13.9%), `core`
   2,867,696, `alloc` 510,759, `std` 487,576, and `wasm-bindgen` describe stubs 107,103; `wasm-opt`
   is not enabled (`wasm-opt = false` under `[package.metadata.wasm-pack.profile.release]` in
   `wasm/Cargo.toml`). Project mode accounts for less than half a percentage point of the 24 MB
   artifact; size is not the problem in this subtree.
5. **Still unverified (the only remaining item)**: external consumers—the root crate does not set
   `publish = false`; if a third party compiles the main crate for `wasm32-unknown-unknown` and
   calls project-mode APIs, it receives a set of silently degraded stubs
   (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` has empty lock
   versions). This is the **only practical difference between silent degradation and a compilation
   error**, and the sole remaining reason to gate beyond size considerations; no known consumers
   exist, so the current behavior is retained without gating (closed on 2026-11-30).
6. **“Load-bearing” on the native side = static call chain + stage table**: this assessment produces
   no code change, so there is no need for end-to-end verification after gating.

#### VII. Appendix: Repository-Level Count Review (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # including the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # with actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! convention
```

The “wasm status” in `02` and the F2 row use the same convention: the current tree has **29** files
containing the literal `wasm32` / **22** with actual `#[cfg(...)]` attributes / **7** mention-only
occurrences; `orchestrator.rs` has **16** occurrences = **10** attributes (4 positive + 6
negative) + 6 comments (the seven mention-only occurrences are `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, and `src/util/wasm_z3_shims.rs`).

## G. Gate and Criterion Findings Registry (Added 2026-10-06; Continuously Updated as Work Proceeds)

`scripts/ci/check-concepts.py` (Prohibition One A/B/C/D) was first run on 2026-10-06. Under the
division of responsibility in which “the gate reports only suspected cases and a human adjudicates”
(see “Known Limitations” in [08](08-maintenance-mechanism.md)), this section records adjudication
results and disposition ownership. Unexpanded findings (25 pairs at the Criterion A violation layer
and all Criterion B suspected items) are to be reviewed pair by pair as work on the corresponding
stage proceeds.

| #   | Object                                                                                                                                        | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Disposition ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                                                                 | **Legitimate structures, not parallel representations**: a value/type-tag pair maintained in a 1:1 relationship by the exhaustive `value_type()` (`value.rs:326-369`), where a missed arm causes a compilation failure. However, the only external consumption of `ValueType` is effectively `{:?}` formatting on error paths in std/os/fs/net and the constant `Void` assignment at `executor.rs:410`; the 21 variants far exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | P10 S5 slimming candidate: reduce to `pub(crate)` and assess pruning; during S5, adjudicate this together with the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| G2  | Duplicate `ConstValue` (Criterion A, J=0.56)                                                                                                  | **True positive**, including the f32/f64 width mismatch and the live `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Handled under E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| G3  | String-based type-name dispatch at 11 locations (Criterion D true positive)                                                                   | **True positive, all with the same root cause**: there is no single authoritative recognition point for built-in container names. List: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` in `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts Decision 4 of #300), and `"Clone" \| "Dup"` in `trait_data.rs:187`                                                                                                                                                                                                                                                                                                                                    | **P6 expanded verification item**: these locations are on the typecheck / eval / middle side and fall outside the parser-dataflow coverage in 03 §5.4; during P6, handle them under the same principle as 03 §5.3 (`NameKind` determined once; match arms no longer perform string comparisons). The copy has been synchronously corrected to seven locations (03 §2.3)                                                                                                                                                                                                                                                                                      |
| G4  | Four Criterion D false positives                                                                                                              | **Legitimate lookup / dispatch tables, not cases for consolidation**: tool-installation guidance at `package/build/requirements.rs:17-25`, build-result display names at `package/vendor/mod.rs:134-139`, REPL command aliases at `repl/mod.rs:241-396` (8 arms; user-interface aliases are legitimate UX), and `parse_runtime_mode` at `util/diagnostic/mod.rs:462-468` (a historical alias with comments, at a single boundary point)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Add `// reason:` exemptions at each location when P9 is converted to a hard gate; the exemption count will be visible as the gate report is reviewed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| G5  | `ReleasePlan.drops` span-key mismatch (measured under P2 2.4.4, not a P0 finding)                                                             | **True positive, contract defect—empirical confirmation of D20’s prediction**: ownership records keys using the span of the **last-used expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up by **statement** span, so expression-level keys never match—**168 files / 373 keys** across the full corpus go unconsumed, and Drop is silently lost (the case-by-case evidence is in the header of `src/middle/core/tests/release_plan_spans.rs`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | **P4/D20** (Span key → PlanId; the behavioral surface spans approximately 168 files and must wait for the C2 criterion and corpus differential); the `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`) and will turn green when D20 is implemented                                                                                                                                                                                                                                                                                                                                                                          |
| G6  | Three IR metadata defects (measured during the corpus differential baseline process for P2 2.1.2 `verify_loose`, confirming D38’s prediction) | **Three true positives, all fixed with 2.1** (the corpus differential baseline compared with itself and found zero differences, proving behavioral equivalence): ① the locals table for method IR is truncated to the number of parameters (`ir_gen.rs` originally used `take_cur_locals(param_types.len())`)—`local_count` underestimates, and the runtime silently tolerates it through out-of-bounds resizing by `Frame::set_slot` (`frames.rs:103-105`); ② unannotated parameters in lambda / curry intermediates / function paths are discarded by `filter_map` (three locations), causing parameter count and frame layout to become misaligned—populate them with `Int(64)` placeholders, matching the established method-path convention; ③ match-result slots depend on implicit Void pre-initialization of frames (the fallback landing point when the final arm’s guard fails has no defined path on the CFG)—pre-initialize Void at the `generate_match_expr_ir` entry point | Fixed in the same batch as 2.1. **The assessment surface has been narrowed** (`verify.rs`’s header is authoritative): temp-slot dominance is not checked (Void pre-initialization is frame semantics and is intentionally relied upon by `ir_gen`); the trusted sources for type consistency are narrowed to parameter-slot signatures + constants (`ir_gen` never writes `LocalSlot.ty`, and the entire table uses the `Int(64)` placeholder—the complete assessment surface belongs to the P7 value table in 04 §262); `init_locals` is the debug perspective table for #368, not an allocation upper bound, and `Local` overflow in `init` is not checked |

## H. Inventory of Giant Functions (Pre-Release Audit Convention, Active Since 2026-10-16)

> Convention (established by `/pre-release-audit` on 2026-10-16): a function span > 150 lines is a
> **screening threshold**, not a command to “report every one” of them—a full list would turn the
> inventory into a pile of line counts and bury new signals in existing inventory. Every report
> entry must contain three numbers: **host line count / lines inserted this time / line count before
> insertion**. There are two categories: **A. Existing giant functions with inserted branches**
> (>150 lines and >50 lines inserted this time); **B. New large functions** (almost entirely new
> and >100 lines). The line numbers below are taken from audit revision `1935aab53` (the
> `v0.8.4..1935aab53` range).

### A. Existing Giant Functions with Inserted Branches

| Function                | Location                                                    | Host lines | Inserted this time | Before insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ------------------ | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1,594      | 358                | 1,236            |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                | 642              |

### B. New Large Functions

| Function                     | Location                                            | Lines | Newly added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing giant functions not included in the inventory** (≤4 lines inserted this time; recorded
but not treated): `infer_expr` (`expressions.rs:2999`, 955 lines), `collect_function_signature`
(`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`, 441 lines),
`generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Approach

- **Category A**: resolve together with the follow-up split tasks for `infer_call_expr` /
  `generate_call_expr_ir`—they are the heaviest hosts in the repository, and the current
  named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for `Task`-style work-list formatting (its
  host is the actual 180-line addition); it has a **different responsibility** from
  `mono.rs:123 increment_level_string` (174 lines, which rewrites hierarchical names), **does not
  constitute duplication, and should not be merged**; `consumer_stage_skipped` and `local_count_of`
  can be split independently.

## Key Decisions and Rationale

The authorization permits “outright deletion,” but this document recommends **different treatment**
for several items:

| Category                                                               | Disposition                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ---------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                      | B1 (415 lines), B3 (the dispatch chain), B6 (96 lines), B7 (the empty function), C6 (14 lines), E1 (the empty directory)                                                                                                                                                                                                                                                                                                                                                                |
| **Paper-only design documents**                                        | **Delete or rewrite**                           | C1 and C2 are deleted and replaced with pointers to the actual implementation; C3’s boundary table is rewritten; **`config.js` must be cleaned up in sync** (E6)—**implemented (caebf3f)**                                                                                                                                                                                                                                                                                              |
| **RFCs whose status does not match their implementation**              | **Change the status**                           | C4 (RFC-018) is moved back to `draft` or given `impl_status: 'not-started'`; C5 (RFC-028) receives `impl_status: 'not-started'`. **Do not delete them**—the design itself may have value; the problem is the inaccurate status marker. **C4/C5 are both implemented (444a9771a)**                                                                                                                                                                                                       |
| **Orphan tests with real assertions**                                  | **Revive, do not delete**                       | Total: **1,005 lines / 78 tests**: lexer 629 lines / 55 + 311 lines / 16 hidden in live directories (`precedence_inline` / `overload_inline` / `json`) + `package/template/tests/` 65 lines / 7. **The revival cost is a one-line `mod` declaration, and the value is restoring this coverage to CI**. Deleting them would be a net loss                                                                                                                                                |
| **Zero-call but semantically important `pub` items**                   | **Reduce visibility rather than delete**        | B2 (`TypeSystem`), B4 (`check_type_equivalence`)—move them to `pub(crate)` so the compiler can identify them, or implement them. **`is_subtype` in B4 must be retained**. Disposition result: after B2 was narrowed, the compiler reported it as never used and it had no remaining semantic value ⇒ deleted (1d0b767); B4 was similarly identified after narrowing and, because it is “semantically important,” was retained and explicitly annotated (1d0b767)                        |
| **Opcodes / instructions that cannot produce a value**                 | **Add construction sites or remove the opcode** | B8 (`TailCall`), B9 (`Switch`; the opcode round-trip test already registers it explicitly through `WHITELIST=["SWITCH"]`). B10 was fixed under D33 (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29) and was removed from this todo list. The remaining item has three options and cannot remain as is; D32/D33/D34 have already been adjudicated and are to be handled together with the `.42` version upgrade |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e (D52)**         | The two genuine losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                                        |
| **Valid code without module identity**                                 | **Refactor, do not delete**                     | F1 (`semantic_tokens.rs`): change `include!` to a real `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **Items requiring a decision**                                         | **List as open questions**                      | F2’s wasm32 cleanup was closed as **not to be implemented** after the 2026-11-30 measurement (the upper bound is 0.42%, which does not justify adding `cfg` to 31 call sites; all three unverified items have been resolved; see §VI of “F2 Assessment”); correcting layer order will expose new diagnostics                                                                                                                                                                            |

### Directions Not Adopted

- **Treat everything as “outright deletion,” including orphan tests**—the 1,005 lines of tests with
  real assertions are an asset. The deletion cost is a one-line `mod` declaration, while the benefit
  is restoring coverage to CI. The authorization means “you may delete,” not “you should delete.”
- **Only add gates without changing code**—gates can prevent regression, but B1’s 415 lines, the
  dispatch chain, and the 96 lines of dead ladder already exist; gates would merely freeze them into
  the baseline.
- **Retain the `accepted` status for RFC-018 / RFC-028 and only supplement the
  documentation**—`rfc/index.md:131` defines “accepted” as “entering the implementation phase,” so
  readers would reasonably assume that an implementation exists. `TRACKING.md` already has precedent
  through its `impl_status` field (5 RFCs use it), and the cost of adding the field is far lower
  than the cost of an inaccurate status.

## Implementation Essentials

**This document does not require an equivalence criterion** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item still requires confirmation
that it has no references**. In RFC-039’s global phase sequence, S1 corresponds to P1, and S2-S6
correspond to P10.

| Phase | Content                                                                                                                      | Acceptance criteria                                                                                                                                                                                                                                                           |
| ----- | ---------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphan tests with assertions (**1,005 lines / 78 tests**)                                                             | The test counts for the lexer / pratt / passes / emitter / template modules increase under `cargo test`; **real defects are expected to be exposed** (previously untested overflow paths in `literals.rs`, and invalid `\x`/`\u` escapes), so time must be reserved for fixes |
| S2    | Delete pure-placeholder dead code (B1/B3/B6/B7 together with 05/C6/E1)                                                       | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                      |
| S3    | Handle paper-only design documents (C1-C3 + clean up `config.js` in sync with E6)                                            | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                           |
| S4    | Correct RFC status (C4/C5/F3—add an “implementation status” column to `TRACKING.md`)                                         | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically; **do not edit it manually**)                                                                                                                                                       |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                 | The compiler can identify genuinely dead code                                                                                                                                                                                                                                 |
| S6    | Land decisions for opcode items that cannot produce values (B8/B9/F8 pending, according to D32/D33/D34; **B10 is complete**) | Delete the `Switch` / `TailCall` dead paths; land the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29)                                                         |
| S7    | Refactor `include!` (F1) + correct layer order (F4)                                                                          | See `02-stage-contract.md`                                                                                                                                                                                                                                                    |

**S1 must be done first, and time must be reserved for defect fixes.** Its value is not “cleanup”
but **restoring 1,005 lines / 78 previously unrun tests to CI**—until then, every judgment about
test coverage is based on fictitious figures.

## Known Limitations and Risks

- **S1 will expose real defects**. The four radix scanners in `literals.rs` contain four isomorphic
  branches that “continue consuming after overflow without reporting an error,” the entire
  `scan_leading_dot` function, and the invalid `\x`/`\u` escape paths—all have never been tested.
  After the tests are revived, code fixes will probably be necessary, delaying subsequent
  refactoring.
- **B9/B10 involve language-behavior decisions**. For `Switch` and `UnaryOp::Not`, the choice
  between “adding construction sites” and “removing the opcode” must account for whether these are
  surfaces on which released corpora depend.
- **After C1-C3 are deleted, capability documentation for cross-file analysis will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code**. Judgments beyond Pattern 2 must be made item by item, and **this inventory does not
  constitute an exhaustive proof**.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types (B2, B4)
  cannot be discovered automatically by the compiler and must be found through searches.
- **Deleting the half-completed residue of RFC-023** (B1) fulfills the decision that “closures have
  been removed from the language”; **correcting status inaccuracies** (C4/C5/F3) restores the
  reference value of `TRACKING.md`.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) for each decision
> (D1–D64). **This document retains no pending items.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  Source decision for B1’s residue
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — B3’s unwired `§4.1` runtime check insertion
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Caching and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — Official home for C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — Governing general framework
- [Refactoring Equivalence Criterion](07-equivalence-oracle.md) — Criterion requirements for
  category C6
- `src/frontend/core/typecheck/layers/README.md` — Actual proof-layer call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — Example of this repository’s generation-time gates

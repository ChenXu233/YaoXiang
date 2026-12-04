# Dead Code and Paper-Only Design Cleanup

> **Companion design document**. This article is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, tiered acceptance criteria, and execution phase order are covered in the main
> RFC-039 text; see the [directory index](index.md) for the positioning of each companion document.

## Purpose and Scope

This article provides an inventory of dead code and paper-only designs in the YaoXiang repository,
the method used to identify them, item-by-item disposition decisions, and their execution order.
Cleanup targets fall into four categories:

| Category                                                                      | Scale                                                                  |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Files that have never participated in compilation                             | 24 files / 2,628 lines (of which 23 are genuine orphans / 1,081 lines) |
| Dead code that compiles but has zero callers                                  | 1,500+ lines                                                           |
| Design documents describing an architecture that never existed                | Three documents under `docs/src/dev/design/check/`                     |
| Features attached to the default entry point, with zero tests and zero output | `src/repl/`, 1,152 lines                                               |

**The authorized scope permits complete deletion** (decision of 2026-10-03). However, this article
recommends dispositions for several items that run **counter to direct deletion**—see
[Key Decisions and Rationale](#关键决策与理由).

This article **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
stage contracts (see `02-stage-contract.md`), or criterion design (see `07-equivalence-oracle.md`).
The entire unwired `layers/dispatch.rs` chain recorded in B3 is handled under S2.

## Current State

### Three Forms of Dead-Code Debt

**Form 1: Placeholder.** The code exists, appears to do something, but does nothing.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero callers** in the
  compiler. It implements the “runtime check insertion” mechanism designed in `RFC-027 §4.1`, but is
  **completely unwired**.
- `check_type_equivalence` (`src/frontend/core/sema/layers/equivalence.rs:391`, the `ProofContext`
  entry point) is called only by three test modules within the crate; it has **been narrowed to
  `pub(crate)`** (1d0b767, P10 S5). **Note** that `is_subtype` in the same file is used in
  production by `inference/assignment.rs:17`, so the **file must not be deleted in its entirety**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It is **not a second execution backend**—the
  `Executor` trait at `backends/mod.rs:356` currently has only one implementor (the interpreter).
  This distinction must be clarified because the directory name is misleading.

**Form 2: Residue.** An upstream decision has been made, but deletion was only half completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) retains six types: `FunctionInstance`
  (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. **Source**: When `RFC-023` deprecated the
  “closure capture model,” it declared that it would “delete approximately 850 lines of code along
  with the closure model.” These 415 lines are the surviving remainder of those 850 lines—**only
  half of the deletion was performed**. **Verification**: A whole-repository word-boundary search
  for these six types found **zero matches outside `instance.rs`** (including tests). The
  `pub use passes::mono::instance::*;` at `middle/mod.rs:40` is merely a glob re-export and does not
  constitute consumption.

**Form 3: False Coverage.** This is the most dangerous form—it **makes the repository appear more
reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` contains only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nowhere is
`mod tests;` declared**, so the entire `lexer/tests/` subtree—13 files and 686 lines—**has never
participated in compilation**.

Seven of these are empty shells (`basic.rs` 3 / `comments.rs` 3 / `debug_lexer.rs` 1 /
`delimiters.rs` 3 / `errors.rs` 3 / `keywords.rs` 3 / `operators.rs` 3, totaling 19 lines and 0
assertions). **629 lines / 55 genuine tests have never run**:

| File              | Lines   | `#[test]` |
| ----------------- | ------- | --------- |
| `literals.rs`     | 222     | 30        |
| `rfc010_lexer.rs` | 167     | 12        |
| `lexer_mod.rs`    | 89      | 5         |
| `rfc004_lexer.rs` | 81      | 5         |
| `symbols.rs`      | 70      | 3         |
| **Total**         | **629** | **55**    |

(`fstring.rs`, 90 lines / 11 tests, does compile, but through the `#[path]` bypass rather than
`mod tests;`; `mod.rs`, 38 lines, is a declaration file with no assertions.)

**Only one lexer file is actually running, with 12 tests, and all of them test only the raw brace
protocol for f-strings.**

The danger of this kind of problem lies in the fact that `cargo test` will not fail (tests that
never run cannot fail), and CI has no test-count baseline or wiring check.

### Paper-Only Designs

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “designed but not implemented”; rather, **the documents describe a
different system that never existed**, and they describe a “possible future design” as a defect in
an already implemented system.

## Method and Confidence Statement

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, this analysis resolves the `mod`
/ `pub mod` / `#[path]` declarations in all 509 `.rs` files, constructs a module graph, and performs
BFS reachability analysis. `include!` targets are evaluated separately and are not counted as
reachable.

**This method has known false-positive patterns, two of which were actually triggered while
preparing this document:**

1. `Split-Path` returns `\` on Windows, which does not match keys containing forward slashes → this
   temporarily produced a false report of 499 orphans.
2. **The child-module directory of a non-`mod.rs` file is `its own name/`, not
   `the parent directory/`** → `orchestrator.rs`’s `mod tests` was parsed as
   `src/frontend/module/tests/`, nearly classifying 753 lines of live tests as dead code.

Consequently, **every conclusion was confirmed twice: by actually reading the file and by actually
searching for references**. Items that did not pass secondary confirmation were excluded from this
article.

### Line-Count Convention

All line counts in this article were obtained using `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by approximately 5%** (for
example, `manifesto.md` is reported as 658 lines with `-Line`, versus an actual count of 893). An
earlier round of analysis in this repository produced a low total because of this counting
convention; the figures here have been corrected.

### Known Limitations

- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code.** Forms other than Form 2 require item-by-item human judgment.
- **In Rust, `pub` items do not trigger `dead_code` warnings**, so zero-call `pub` types must be
  found through searches; this method does not cover them.
- This article does not run the compiler, so every “has never run” conclusion is a static
  determination.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** `semantic_tokens.rs` is Form 4 (see Section F); the remaining
**23 files / 1,081 lines are genuine orphans**.

| Path                                                          | Scale                   | Contents                                                                         | Basis for Determination                                                                                                                                                                      |
| ------------------------------------------------------------- | ----------------------- | -------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/lexer/tests/` **entire 13-file subtree**   | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 genuine tests** | `lexer/mod.rs:4-8` declares only five `pub mod`s; the only test declaration at `:104-106` is `#[path]` to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| `src/frontend/pipeline/tests/`, 3 files                       | 14 lines                | All are placeholder documentation comments, 0 assertions                         | A search of the entire 740-line `src/frontend/pipeline.rs` found no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declarations (`Select-String` had zero matches)                           |
| `src/package/template/tests/`, 3 files                        | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**              | The 7-line `src/package/template/mod.rs` declares only `mod gitignore; mod main_yx;`, with no `mod tests;`                                                                                   |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                               | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                              |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same as above                                                                    | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                 |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same as above                                                                    | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                         |

**The final three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories whose `mod.rs` files appear complete, making them more deceptive than an
entirely orphaned directory.

Two other files under `lexer/tests/` also fall into the “declared elsewhere but omitted from the
declaration” category, but they are already included in the 629 lines in the first row and **must
not be counted twice**: `lexer_mod.rs` (89 lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod`s
but omits `mod lexer_mod;`) and `symbols.rs` (70 lines / 3 tests, likewise).

**Total genuine tests that have never run: 1,005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`**: it tests the production-unused `Precedence`
enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if it were wired in,
it would still be testing a dead path.

Another item hidden among the 23rd orphan is `src/frontend/core/typecheck/tests/semantic_db.rs` (5
lines, 0 tests): `typecheck/tests/mod.rs` declares 23 test modules but omits this one—the file has
been reduced to a single `use` line and is a pure remnant. During the S1 revival, delete it or add
assertions as part of the wiring work.

## B. Dead Code That Compiles but Has Zero Callers

| #   | Location                                                                                            | Scale                   | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --- | --------------------------------------------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                        | 415 lines / 6 types     | **Deleted (8571889e0, P10 S2)**: A whole-repository word-boundary search found zero matches outside `instance.rs` (including tests). Source: RFC-023 called for the deletion of approximately 850 lines, but only half was removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B2  | `src/frontend/core/sema/inference/types.rs` (formerly `typecheck/inference/types.rs`)               | 36 lines                | `TypeSystem` and **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original description of “four pure functions” was inaccurate). The only reference chain consists of `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs` (both merely forwarding declarations), with zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**; the two declaration lines were removed as well                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| B3  | The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs`                                | —                       | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` have zero callers. The runtime check insertion specified by RFC-027 §4.1 was never wired. Note that the file is declared in `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (formerly `typecheck/layers/equivalence.rs:216`) | —                       | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no current production caller” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be retained** because it is used in production by `inference/assignment.rs:17`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                             | Strategy 2              | Described by its own comments as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                    | 96 lines                | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired in by `0865d690d`, and `pratt/tests/mod.rs` now declares the module)**: `Precedence` enum + `PrecedenceContext`. **Its only external referent is `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—and that test file itself has never been compiled** (`pratt/tests/mod.rs` declares only `led`/`nud`/`precedence`). Therefore, **both must be deleted together**: deleting only the tests leaves 96 lines of dead code, while deleting only the enum causes the tests to fail to compile                                                                                                                                                                                                                                                                                                                                                                      |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                    | Approximately 120 lines | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active gates that reject the old syntax, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) contains only the comment `// 旧语法已移除`, but **the function consumes no tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **Handle it together with 05-frontend-paradigm.md** (Decision D27: remove it naturally alongside the grammar migration), rather than deleting it directly as dead code                                                                                                                                                                                                                                                                                                      |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                   | —                       | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide occurrence is a match; there is no construction site. The “no generation site (dead path)” comment at `bytecode.rs:2156` is **accurate** (the encoding branches at `translator.rs:530`/`1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B9  | `Switch` opcode                                                                                     | —                       | **Completed (7e.1 `92b3229` reclaimed the opcode value and removed the variant)**. `backends/common/opcode.rs` defined it, and it had a variant, `opcode()`/`size()` arms, and a decoding arm, **but there were zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It was explicitly registered by a test as a known dead path**: `tests/bytecode.rs:1035-1040` contains `WHITELIST: &[&str] = &["SWITCH"]` (the check fails if the difference is non-empty)                                                                                                                                                                                                                                                                                                                                                                                                                     |
| B10 | `UnaryOp::Not` (bytecode unary logical NOT)                                                         | —                       | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that `opcode()` encoding ignored the `op` field (Not and Neg both emitted `I64_NEG`), and the decoder constructed only `Neg`—the encoding/decoding round trip rewrote logical NOT as negation (when run directly, `.42` turned `!x` into `-x`; the interpreter’s in-memory path happened to return the correct answer through its Neg-on-Bool compensating arm, so the defect affected encoding fidelity rather than current results). The fix added a dedicated instruction code, `I64_NOT` (0x2C): `opcode()` now branches on the `op` field + a new decoding arm restores `Not` + the translator’s `Not` arm emits the new code + `opcode_name` records it; the executor’s existing `Not` execution arm is naturally connected; the old `.42` `I64_NEG` decoding behavior remains unchanged. See the commit message for task 3.20.29 for the criterion chain |
| B11 | Four `#[allow(dead_code)]` uses                                                                     | —                       | `ownership.rs:36` `ParamOwnership` / `emitter/text.rs:237` `hint_prefix` (both are genuine dead code); `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` (a conservative exemption for an extern binding, **correctly retained**); `std/tests/stdlib_docs.rs:250` `docs_path_for` (test helper)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                               | —                       | **Zero production construction sites** (the only construction site is a test manually creating a node at `parser/tests/ast.rs:828`), but there are **12 production consumers + 2 exhaustive-match arms** (the complete list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, and `layers/termination.rs:752`; in addition, there are `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions use `Expr::Lambda` (`nud.rs:425-429`) + `StmtKind::Assign` (`declarations.rs:462-479`). Deletion belongs to P6 (the 16-item change list in 03 §5.5)                                        |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                             | —                       | The repository contains only consumer arms and **no construction sites** (as with B8), and their payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits a no-op placeholder of `vec![0, 0, 0]`. **WBS 6.6.11 deleted them** (both variants + all consuming arms in `normalize`/`verify`/`mono`/`translator` + the `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast` functions that consequently lost their only callers); a grep over 216 IR snapshots found zero matches for this form. **The deletion does not affect the language’s `as` support**, but makes the existing gap that “`as` semantics are not implemented” more visible ⇒ the gap and evidence chain are recorded in the task 6.6.11 commit message; the SPEC-side note appears in `docs/src/reference/language-spec/syntax.md` §2.6                                                    |

## C. Paper-Only Designs

| #   | Target                                                                          | Scale                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: The described `CheckSession` (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` had **zero repository-wide matches**. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` internally (the full path); `:46` also references the busy-wait debounce in `command.rs`—yet **`command.rs` contains neither `Instant` nor `recv_timeout`** (the only repository-wide occurrence of `recv_timeout` is in `backends/runtime/tests/facade.rs`)            |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that the placeholder implementations under `traits/` (coherence / impl_check / object_safety / resolution) are incomplete—yet **the `traits/` directory does not exist** (`Test-Path` = False), and all these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates a separate Compiler for each file—**that function does not exist**; it appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                                      |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: Rewritten around the 12-stage table and actual entry points, correcting two hard errors: “only the first two stages are performed” and “watch mode performs incremental checks.” Original evidence: `:14` claimed that “watch mode rechecks only affected files,” and `:27` claimed that “check only performs the first two stages.” In reality, `check_project` also performs vendor consistency checks, project role classification, dead-code analysis, and W1006; the `Check` subcommand in `main.rs` **has no `--watch` flag** (every `#[arg]` declaration was checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Implemented in documentation (444a9771a, P10 S4)**: Moved back to `draft/` under D46, with `index.md` and all repository links updated. Original evidence: AOT matches at `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **all comments**. `Cargo.toml` contains no cranelift / llvm / inkwell. `:861-876` retained an implementation checklist in which every item is `- [ ]`, but the status was marked `accepted`                                                                                                                                                        |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Implemented in documentation (444a9771a)**: Added `impl_status: 'not-started'`; `TRACKING.md` now shows “Not Started.” Original evidence: `028-jit-compiler.md:99-126` required six files under `src/backends/jit/` + `middle/passes/ir_normalize.rs`, **none of which exist**. The status was `draft` (which was more honest)                                                                                                                                                                                                                                                                                   |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **Physical evidence**: the filenames correspond exactly to the `ModuleCache` and incremental scheduler described in the C1 design. **Someone created test skeletons according to the design, found that the pipeline had no corresponding implementation, and left them unfinished**                                                                                                                                                                                                                                                                                              |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | The `//! §6.1: CheckSession incremental checking` at `util/diagnostic/tests/mod.rs:4` and the `§4.4` / `§5.2` references at `mod_tests.rs:4` point to this **gitignored planning document** (`.gitignore` includes `superpowers/`). These § references are **archaeological references to a deprecated API**                                                                                                                                                                                                                                                                                                       |

### The Actual Location of Cross-File Analysis

The cross-file analysis capabilities described in C1-C3 **do exist**, but under entirely different
paths:

| Component           | Location                              | Lines                   |
| ------------------- | ------------------------------------- | ----------------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439                     |
| Resolver            | `src/frontend/module/resolver.rs`     | 195                     |
| Role classification | `src/frontend/module/roles.rs`        | 388                     |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206                     |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528                   |
| **Total**           |                                       | **Approximately 2,670** |

Therefore, the disposition for C1-C3 is **not to delete the capability, but to delete misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### RFC-019 Requires Clarification

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` **is already in the `deprecated/` directory**,
and the residual review found it **clean** (`homoicon` has zero repository-wide matches, and the end
of the document honestly concludes, “If this effort is restarted in the future, begin with
proofs/prototype experiments rather than an RFC”). **It requires no additional disposition**—this
item appears in the authorization inventory, but review confirmed that it is already in its terminal
state.

## D. Function-Level Dead Code: REPL

`src/repl/` contains 4 files totaling **1,152 lines**, with **zero `#[cfg(test)]` and zero `#[test]`
functions**. Meanwhile, `src/main.rs:440` uses `args.command.unwrap_or(Commands::Repl)`—**running
`yaoxiang` without arguments enters the REPL directly**.

| #   | Fact                                           | Evidence                                                                                                                                                                                                                                                                                                                                                                                                          |
| --- | ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed**   | It appears only twice in all of `src/repl/`: its definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code, and **the REPL never echoes any evaluation result**                                                                                                                                                                           |
| D2  | **No state persists across rounds**            | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**), never `define_var` (which stores a `RuntimeValue`); `wrap_code` also does not inject historical definitions. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` serves only completion and does not participate in evaluation                                       |
| D3  | **The wrapping syntax appears to be obsolete** | `eval.rs:314`/`316` produce `main() -> () = () => { code }` (the old-style `name() -> Ret` function declaration header), whereas the current specification form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the RFC-007:94 specification table uses `name: (a: Type) -> Ret` throughout). **The compiler was not run to verify this; if correct, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                             | `mod.rs:454-466` merely prints two lines and returns; breakpoints are stored (`mod.rs:319`) but **the interpreter never queries them**                                                                                                                                                                                                                                                                            |
| D5  | `:history` is a stub                           | `mod.rs:387` prints "not yet implemented"                                                                                                                                                                                                                                                                                                                                                                         |
| D6  | Duplicates `lib.rs`                            | `eval_code` at `lib.rs:85` and `wrap_code` at `repl/eval.rs` are **two independent implementations of “automatically wrap main”**, and their wrapping forms differ                                                                                                                                                                                                                                                |

## E. Local Cleanup Items

| #   | Location                                                                                                      | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1  | `undefined/temp/33-calib/`                                                                                    | **No longer exists (the current tree has no such directory)**: a root-level empty directory tree. It was almost certainly caused by concatenating the string `"undefined"` into a path. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                                                     |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                                | **Changed to graceful fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, and the panic paths are predictable. They should be changed to meaningful fallback output                                                                                                                                                                                                                                                                                                                                   |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                                     | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 lines of near-duplicate code**, differing only in dependency source and the two path-dependency skips. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                  |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                        | Old function syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax` (`:120-122`) contains only one comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                           |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                              | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                       | The “Tool Design” sidebar explicitly lists `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1-C3 document deletion is performed, this section must be cleaned up in sync**, or the documentation site will contain broken links. **Cleaned up (caebf3f)**: the actual behavior at `:413-414`; the sidebar now contains only `check command` and `Diagnostic System`                                                                                                                                                                                                          |
| E7  | Two `ConstValue` definitions: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent widths (f32 × f64)**; there are no `From` / `TryFrom` implementations, and handwritten conversions are scattered across call sites (`const_eval.rs` / `ir_gen.rs`). `kind()` at `const_data.rs:44` has a live `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: consolidate into one definition + explicit conversions + replace `todo!()` with graceful fallback output; assigned to P10 (local cleanup items in category E)**. Registered by the P0 gate on 2026-10-06 (Criterion A, J=0.56) |
| E8  | Semantically duplicated downstream mappings for `Literal` (Prohibition Three A)                               | `Literal → MonoType` has at least three identical arms (`inference/expressions.rs`, `checker.rs`, and the deleted `inference/patterns.rs`—the third disappeared with the orphan module removed under #596); `Literal → ir::ConstValue` (19 handwritten instances in `ir_gen.rs`) and `Literal → const_data::ConstValue` (four handwritten instances in `const_eval.rs`) have no shared conversion point. **Disposition: move the three typecheck-side instances to a shared layer under P6; consolidate the `ir_gen` / `const_eval` side together with E7’s `ConstValue` under P10**. Registered by the P0 gate on 2026-10-06   |

### Data Loss: Two Cases, Not Three

The original `impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) had three hard-coded
discards; after the 7e review, there are two genuine losses and one false positive:

| Line (Old) | Discarded Content                | Review Conclusion                                                                                                                                                                                         |
| ---------- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Genuine loss**: Persisted with v5 (7e.1)                                                                                                                                                                |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: The field has neither producers nor consumers, and the language layer has no throw/try/catch (RFC-030/036) ⇒ it is a dead field and is not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: Persisted with v5 (7e.3), with the carrier unified as `MonoType` (7e.4)                                                                                                                 |

Criterion: an empty table with no producer is not lost data; it is a dead path (the same criterion
as D32). The `.42` `VERSION` was raised from 4 to 5 in a single change covering both genuine losses
(Decision D52). This section is included only to prevent these paths from being mistakenly cleaned
up as “dead code.”

## F. Do Not Delete, but Mark or Decide

| #   | Target                                                                                                                                                                                                                                                                                                              | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**handled in P5 5.1**: then 1,547 lines, now 1,553 lines and a genuine `mod`)                                                                                                                                                                             | **This is not dead code.** At the time, it was spliced into the end of `checker.rs` through `include!` (the repository’s only `include!`), and the file **was not declared as any module** (a repository-wide `grep 'mod semantic_tokens'` had zero matches). Its first line was directly `impl TypeChecker {`, with no `use` header of its own, and it was the only file under the `checker/` directory. Consequences: no module identity, failure of visibility isolation, broken rust-analyzer navigation and symbol search, and treatment by the toolchain as part of `checker.rs`. At that time, the real size of the `checker` module was 5,618+1,547 ≈ 7,165 lines (now `checker.rs` 4,167 lines + three `checker/` submodules of 1,553/1,107/470 lines). **Fix: convert it to a genuine `mod`** (completed on 2026-10-26 by [09](09-execution-wbs.md) §P5 5.1; the `check-boundary` B1 inventory is now empty), not deletion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| F2  | wasm attributes (both positive and negative occurrences on the same line are counted): the current tree contains the literal `wasm32` in **29** files under `src/`, with **22** containing actual attributes and **7** merely mentioning it; `orchestrator.rs` contains **10** attributes (4 positive + 6 negative) | **This is not dead code.** The wasm target is supported by an **independent shim crate**: `wasm/Cargo.toml:10-11` sets `crate-type = ["cdylib"]`, `:18` sets `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; the root `Cargo.toml:3` `exclude = ["wasm", ...]` confirms that it is an independent crate. Looking only at the root `Cargo.toml:31` `crate-type = ["rlib"]` would incorrectly classify these branches as defensive dead code—**that inference is invalid**. The CI wasm build is at `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), invoked by `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152** lines) may call on wasm targets (`src/lib.rs:151` / `:170` / `:187` gate `run_file` / `run_project` / `build_bytecode` as a whole). **The cleanup scope has been determined**: four wasm arms are unreachable at runtime in the playground scenario but load-bearing at compile time (their call sites are not gated); six `not(wasm32)` arms are load-bearing in the native three-stage table ⇒ **there are no directly deletable low-risk items**—the item-by-item determinations and evidence appear in “F2 Determination” below (Decision D35: delete unreachable items and retain reachable ones; assigned to P10) |
| F3  | The column structure of `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                                                  | **Implemented in documentation (444a9771a)**: `TRACKING.md` gained an “Implementation Status” column generated by `check_tracking.py` from the frontmatter’s `impl_status` (a five-value vocabulary, with `--` as the default; unknown values are displayed unchanged and produce a WARNING). Original evidence: there was only a “Status” column (document status) and **no “Implementation Status” column**, so it **could not express** the error where an RFC was marked complete but had no implementation. Only 5 of 52 RFCs repository-wide had an `impl_status` field (`027` in-progress, `017`/`014`/`014b` complete, `review/027a` partial). **All 26 accepted RFCs omitted implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                                                      | **Handled (4.4.1)**: The README now describes the actual call order of `checker.rs::check_module_impl` (refinement traversal `predicate` → `termination` → `ownership` → type-constraint solving), with line numbers in parentheses taken from the current tree and locations anchored by function name/driver point; it no longer claims that “lower failures prevent upper layers from running” (there is in fact no short-circuit); `equivalence` is described according to its real identity as a “shared type-comparison utility + proof entry point used only by tests.” This entry is retained only as a record of the completed disposition and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                                             | `:79` places RFC-026a in the “Accepted RFCs” table, but its status column says “RFCs Under Review”; the “RFCs Under Review” subsection at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                                         | **Neither is tracked by Git** (`git ls-files` returns nothing), and both are excluded by `.gitignore`. **This is not a problem**; the entry is recorded only to prevent later audits from mistakenly classifying them as “committed binaries”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                                                | **Implemented in documentation (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-start prefix matcher** (`trim_start().strip_prefix("(\"")` proceeds to the next quote), and depends on the `("E1001", ...)` tuple syntax; **it is not a parser**. Its architecture (`parse` + `validate` + a build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode form (approximately 30 lines)**. This belongs to follow-up work in 06-cleanup-inventory.md or to an independent RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| F8  | The gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                                     | **Implemented in documentation (a2e570c, P10 S6.2)**. There are 80 constants, no duplicates, and a range of `0x00..0xE2` (span 227, **144 gaps**). The same opcode facts were once expressed in **five places** (converged into a single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()` (`bytecode.rs:558-646`) / `size()` (`649-803`) / `opcode::opcode_name()` (`opcode.rs:120-206`) / the decoding match (`bytecode.rs:978-2302`) / 48 `translate_*` functions (`translator.rs:676-1577`). The compiler enforces only two of these locations (`backends/.../executor/debug.rs:194` dispatch table + the exhaustive matches in each `ops/*.rs` family), while **a missing implementation in `opcode()` / `size()` / a decoding arm / an encoder only fails when a `.42` artifact is run**. The comments in the `size()` table (`649-803`) state that its actual encoding differs, and there is **no systematic differential test** (80 full-coverage differential tests have now been added). Operator semantics also follow a third parallel enumeration here (`BinaryOp`/`UnaryOp`/`CompareOp`, `bytecode.rs:70/97/106`, with `Rem`/`Xor`/`Sar` forming yet another naming set), and should be consolidated together with the opcode-generation gate. The target vocabulary location is `middle/bytecode/opcode.rs` (following the bytecode-domain consolidation, eliminating the L3→L4 reverse dependency; see 01)                        |

### F2 Determination: Reachability of wasm Attributes in `orchestrator.rs` (Decision of 2026-10-18; No Cleanup)

**Decision surface** = wasm production build (the shim crate built by `wasm-pack`, see the F2 row);
**decision revision** `b5e68b3c9`. This section records only the determination and does not create
any cleanup commitment (cleanup is assigned to P10 / D35).

#### I. Counting Convention (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` contains **10 wasm attributes** in total = 4 positive
  (`target_arch = "wasm32"`) + 6 negative (`not(...)`).
- The convention is **the `#[cfg(...)]` attribute text on the same line**, counting both positive
  and negative forms (this is also the convention used by 02’s “12”); runtime `cfg!(...)` is not
  counted—a repository-wide `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` had zero matches.
- “12” is not an error; it reflects the **facts of an older revision**: `544695ea9` (when the
  RFC-039 design document was first committed) had 5 positive + 7 negative = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference arose because **an entire pair of attributes was moved out**: `6ec330d22` (WBS
  4.2.2, which reduced `check_project` to a `Program` constructor and removed a net 252 lines from
  `orchestrator.rs`) moved `role_context`, together with its `not(wasm32)` implementation and
  `wasm32` stub, **to** `src/driver/helpers.rs:360/394`—thereby reducing `orchestrator.rs` from 12
  to 10 without changing the mechanism itself.
- Revision-by-revision review (actually performed for this article; `6ec330d22` is the old/new
  boundary; excerpt below):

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

#### II. The Three-Question Criterion (Splitting It Prevents Load-Bearing Arms from Being Misclassified as Dead Code)

1. **Compile-time presence**—does the arm participate in compilation for the target?
2. **Runtime reachability**—for that target, does a call chain from the playground entry point
   exist?
3. **Deletion cost**—would deleting the arm break compilation for that target (are the call sites
   gated as well)?

#### III. Starting Point (Playground Entry Point and Stage Table)

- Entry point: `wasm/src/lib.rs` (now 152 lines) `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only a `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` uses `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`; `:135` places
  `SingleFile | WasmPlayground` in the same table): Parsing / Typecheck / DeadCodeAnalysis /
  ProofExecution / IrGeneration / Monomorphization—it does **not** include VendorConsistency /
  Discovery / Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### IV. Item-by-Item Determination (10 Attributes in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated Object                                                      | Compiled in the wasm Build                  | Reachable at Playground Runtime                                                                                                                                                                    | Deletion Cost (Are Call Sites Gated?)                                                                    |
| --- | ---------------------------- | ----------------------------------------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 1   | `:271` positive              | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)     | Yes                                         | **No**: the only call site is `src/driver/arms.rs:1195` (the VendorConsistency arm), which is not in the playground stage table                                                                    | High: `arms.rs:1195` is not gated, so deleting the arm alone ⇒ wasm compilation fails                    |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (empty `lock_versions`) | Yes                                         | **No**: call sites are `arms.rs:1221` (the Discovery arm) and `src/driver/helpers.rs:686` (the Check-form reference pool `collect_package_refs`, called only by the Check branch at `arms.rs:521`) | High: Same as above                                                                                      |
| 3   | `:655` positive              | wasm stub of `member_context` (`:656-659`)                        | Yes                                         | **No**: the only call site is `:404` (inside the function from #2)                                                                                                                                 | High: `:404` is not gated                                                                                |
| 4   | `:753` positive              | wasm stub of `dep_import_surface` (`:754-756`)                    | Yes                                         | **No**: call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), rooted at `:468` `resolve_module_path` (inside the BFS in `discover_with_used`)              | High: Same as above                                                                                      |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                  | No (does not participate in the wasm build) | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: used by `:678` / `:747`                                                   |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                         | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: VendorConsistency appears in three stage tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock reads)                   | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: Discovery appears at `program.rs:62/99/114`                               |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                    | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: call site `:404`                                                          |
| 9   | `:677` negative              | manifest-name read in `resolve_in_package_root`                   | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: `:544/:547` ← `:468`                                                      |
| 10  | `:745` negative              | native `dep_import_surface`                                       | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing in native builds: `:671` / `:813`                                                           |

#### V. Conclusions

1. **The four wasm arms are unreachable at runtime in the playground scenario** (#1-#4; evidence =
   their only call sites are in stages absent from the stage table), but they are **load-bearing at
   compile time**. Applying D35 literally as “delete unreachable items” would fail to compile—the
   feasible form is to “gate the entire project-mode subtree on wasm32 (the discovery/resolution
   functions in `orchestrator.rs` + the VendorConsistency/Discovery arms in the driver + the
   reference-pool collection in `helpers.rs`)”; the measured benefit is 0.09%, with an upper bound
   of 0.42%, as detailed in Section VI.
2. **The six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time),
   and all are load-bearing on the native side (the MultiFile / Check / Lsp stage tables).
   “Unreachable in the playground ⇒ delete” **does not apply**: deleting by that criterion would
   directly break the CLI/LSP.
3. ⇒ This directory **contains no item that can be deleted directly at low risk**; F2’s cleanup
   benefit is limited to whether the wasm artifact becomes smaller, and this has been measured at an
   upper bound of 0.42% (see Section VI).

#### VI. Measurements (2026-11-30; Decision Surface = the wasm Artifact Delivered to the Documentation Site)

1. **Upper bound on gating benefit: 0.42%**: The release artifact `yaoxiang_wasm.wasm` is 24,139,651
   bytes (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The entire gateable surface is approximately 100 KB: `frontend::module` 62,107 (55
   functions) + `driver::arms::Driver::linking` 33,388 + several KB for the remaining project arms;
   gating only the discovery/resolution family in `orchestrator.rs` yields 21,950 bytes (17
   functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 are
   load-bearing through the typechecker and cannot be gated.
2. **Unreachable items have already been removed by whole-program optimization**: In the delivered
   artifact, `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path` all have zero matches; the complete `lsp` / `package` / `repl` trees and
   `std::fs` are all 0 bytes—`lto = true` + `codegen-units = 1` have already pruned them according
   to reachability.
3. **Method**: The same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes, with the difference being the name section), and the name section was parsed to attribute
   each function body’s bytes to its function name; the two versions’ code-section function bodies
   total 22,455,849 / 22,456,012 bytes (a difference of 163 bytes and one function), so the
   attribution holds for the delivered artifact.
4. **Size profile** (for use by future size-reduction tasks): `yaoxiang` 3,365,487 bytes (13.9%),
   `core` 2,867,696, `alloc` 510,759, `std` 487,576, `wasm-bindgen` describe stubs 107,103;
   `wasm-opt` is not enabled (`[package.metadata.wasm-pack.profile.release] wasm-opt = false` in
   `wasm/Cargo.toml`). Project mode accounts for less than half a percentage point of the 24 MB
   artifact; size is not an issue in this subtree.
5. **Still unverified (the sole remaining item)**: Consumers outside the repository—the root crate
   does not set `publish = false`; if a third party compiles the main crate for
   `wasm32-unknown-unknown` and calls project-mode APIs, it receives a set of silently degraded
   stubs (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` has empty lock
   versions). This is the **only realistic difference between silent degradation and a compilation
   error**, and is the only remaining reason to gate beyond artifact size; there are no known
   consumers of this surface, so the current behavior is retained without gating (closed on
   2026-11-30).
6. **“Load-bearing” on the native side = static call chain + stage table**: This determination
   produces no code changes, so there is no requirement for end-to-end validation after gating.

#### VII. Appendix: Repository-Level Count Review (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # includes the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # contains actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! convention
```

The “wasm status” in `02` and the F2 row use the same convention: the current tree contains the
literal `wasm32` in **29** files / **22** files with actual `#[cfg(...)]` attributes / **7** files
that mention it only in documentation; `orchestrator.rs` contains **16** occurrences = **10**
attributes (4 positive + 6 negative) + 6 comments (the seven files that mention it only:
`src/driver/arms.rs`, `src/frontend/core/typecheck/proof/smt/backend.rs`,
`src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, `src/util/wasm_z3_shims.rs`).

## G. Gate and Criterion Findings Registry (Registered from 2026-10-06 onward as Construction Continues)

`scripts/ci/check-concepts.py` ([09](09-execution-wbs.md) §P0 0.2.1, Prohibitions One A/B/C/D) was
first run on 2026-10-06. Following the division of responsibility in which “gates report only
suspected cases and humans adjudicate them” ([08](08-maintenance-mechanism.md) §Known Limitations),
this section records adjudication results and disposition ownership. Unexpanded matches (25
violations at the Criterion A layer and all Criterion B suspects) will be reviewed pair by pair
during construction of the corresponding stage.

| #   | Target                                                                                                                                       | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Disposition Ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                                                                | **Legitimate structure, not parallel representations**: a value/type-tag pair maintained in a 1:1 relationship by the exhaustive `value_type()` (`value.rs:326-369`), where a missing arm causes a compilation failure. However, the external consumption of `ValueType` is substantively limited to `{:?}` formatting on the std/os/fs/net error paths and the constant `Void` assignment at `executor.rs:410`; its 21 variants greatly exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | P10 S5 slimming candidate: narrow to `pub(crate)` and evaluate pruning; when S5 is constructed, also adjudicate the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| G2  | Two `ConstValue` definitions (Criterion A, J=0.56)                                                                                           | **True positive**, including the f32/f64 width mismatch and the live `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Recorded in E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| G3  | Eleven instances of string-based type-name dispatch (true positives under Criterion D)                                                       | **True positives with the same root cause**: no single authoritative identification point exists for built-in container names. List: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` at `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts decision 4 of #300), and `"Clone" \| "Dup"` at `trait_data.rs:187`                                                                                                                                                                                                                                                                                                                                                         | **P6 expanded verification item**: these points are on the typecheck / eval / middle sides and are outside the parser-data-flow coverage in 03 §5.4; during P6 construction, handle them according to the same principle as 03 §5.3 (`NameKind` is fixed once, and match arms no longer perform string comparisons). The duplicate table has already been corrected to seven instances (03 §2.3)                                                                                                                                                                                                                                    |
| G4  | Four Criterion D false positives                                                                                                             | **Legitimate lookup / dispatch tables, not cases to consolidate**: `package/build/requirements.rs:17-25` tool-installation guidance, `package/vendor/mod.rs:134-139` build-result display names, `repl/mod.rs:241-396` REPL command aliases (eight arms; user-interface aliases are legitimate UX), and `util/diagnostic/mod.rs:462-468` `parse_runtime_mode` (a single boundary point for historical aliases documented in comments)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | When P9 is converted to a hard gate, add a `// reason:` exemption at each location; the number of exemptions will be visible in the gate report                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| G5  | `ReleasePlan.drops` span-key mismatch (measured under P2 2.4.4 criterion; not a P0 match)                                                    | **True positive, a contractual defect—the prediction of D20 confirmed empirically**: ownership records the key by the span of the **last-used expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks it up by the span of the **statement**, so expression-level keys never match—across the full corpus, **168 files / 373 keys** went unconsumed and Drops were silently lost (case-by-case evidence is in the file header of `src/middle/core/tests/release_plan_spans.rs`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | **P4/D20** (Span key → PlanId; the behavioral surface spans approximately 168 files and must wait for the C2 criterion and corpus differential). The `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`) and turns green when D20 is implemented                                                                                                                                                                                                                                                                                                                                                     |
| G6  | Three IR metadata defects (observed while the P2 2.1.2 criterion `verify_loose` ran green over the corpus; the D38 prediction was fulfilled) | **Three true positives, all fixed in 2.1** (corpus differential baseline against itself showed zero differences, confirming behavioral equivalence): ① the locals table for method IR was truncated to the parameter count (`ir_gen.rs` originally used `take_cur_locals(param_types.len())`), causing `local_count` to be underestimated and the runtime to silently tolerate the discrepancy through `Frame::set_slot` resizing (`frames.rs:103-105`); ② unannotated parameters in lambdas / currying intermediates / function paths were discarded by `filter_map` (three locations), causing the parameter count and frame layout to become misaligned—aligned with existing method-path practice by filling in `Int(64)` placeholders; ③ the match result slot depended on implicit Void pre-initialization of the frame (the fallback landing point when the final arm’s guard fails is undefined on some CFG paths)—`generate_match_expr_ir` now explicitly pre-initializes Void at its entry point | Fixed in the same batch as 2.1. **Narrowed decision surface** (the `verify.rs` file header is authoritative): temp-slot dominance is not checked (Void pre-initialization is frame semantics, and `ir_gen` intentionally depends on it); the trusted source for type consistency is narrowed to parameter-slot signatures + constants (`ir_gen` never writes `LocalSlot.ty`, and the entire table uses `Int(64)` placeholders—the complete decision surface belongs to the P7 value table 04 §262); `init_locals` is the debug-oriented table for #368, not an allocation limit, and `init` does not check for out-of-range `Local` |

## H. Inventory of Large Functions (Pre-Release Audit Convention, from 2026-10-16)

> Convention (defined by `/pre-release-audit` on 2026-10-16): a function span > 150 lines is an
> **initial screening threshold**, not a command to “report every instance”—listing everything turns
> the inventory into a pile of line counts and drowns the new signal in the existing backlog. Every
> report entry must contain three numbers: **host function lines / lines inserted in this change /
> lines before insertion**. There are two categories: **A. existing large functions into which
> branches were inserted** (>150 lines and >50 lines inserted in this change); **B. large functions
> newly added in this change** (almost entirely new and >100 lines). The line numbers below were
> taken from audit revision `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Large Functions into Which Branches Were Inserted

| Function                | Location                                                    | Host Lines | Inserted in This Change | Before Insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ----------------------- | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1,594      | 358                     | 1,236            |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                     | 642              |

### B. Large Functions Newly Added in This Change

| Function                     | Location                                            | Lines | Newly Added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing large functions not included in the inventory** (≤4 lines inserted in this change;
recorded only, not dispositioned): `infer_expr` (`expressions.rs:2999`, 955 lines),
`collect_function_signature` (`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`,
441 lines), `generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Approach

- **Category A**: Resolve together with the subsequent decomposition tasks for `infer_call_expr` /
  `generate_call_expr_ir`—these are the heaviest hosts in the repository, and the current
  named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for `Task` work-list-style formatting (its
  host is the 180-line addition), distinct from and not duplicative of
  `mono.rs:123 increment_level_string` (174 lines, which rewrites level names); **do not merge
  them**. `consumer_stage_skipped` and `local_count_of` can be decomposed independently.

## Key Decisions and Rationale

The authorization permits complete deletion, but this article recommends **different dispositions**
for several items:

| Category                                                               | Disposition                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------------------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                      | B1 (415 lines), B3 (the dispatch chain), B6 (96 lines), B7 (empty function), C6 (14 lines), E1 (empty directory)                                                                                                                                                                                                                                                                                                                                                                         |
| **Paper-only design documents**                                        | **Delete or rewrite**                           | After C1 and C2 are deleted, rewrite them to point to the actual implementation; rewrite C3’s boundary table; **`config.js` must be cleaned up in sync** (E6)—**implemented (caebf3f)**                                                                                                                                                                                                                                                                                                  |
| **RFCs whose status does not match their implementation**              | **Change status**                               | C4 (RFC-018) is moved back to `draft` or given `impl_status: 'not-started'`; C5 (RFC-028) is given `impl_status: 'not-started'`. **Do not delete them**—the design itself may have value; the problem is the inaccurate status marker. **C4/C5 are both implemented in documentation (444a9771a)**                                                                                                                                                                                       |
| **Orphaned tests with genuine assertions**                             | **Revive, do not delete**                       | Total **1,005 lines / 78 tests**: lexer 629 lines / 55 + 311 lines / 16 hidden in live directories (`precedence_inline` / `overload_inline` / `json`) + `package/template/tests/` 65 lines / 7. **The cost of revival is a one-line `mod` declaration, and the benefit is restoring this coverage to CI**. Deleting them would be a net loss                                                                                                                                             |
| **Zero-call `pub` items with important semantics**                     | **Reduce visibility rather than delete**        | B2 (`TypeSystem`) and B4 (`check_type_equivalence`) should be moved to `pub(crate)` so the compiler can identify them, or given an implementation. **B4’s `is_subtype` must be retained**. Result: after B2 was narrowed, the compiler reported it as never used and no remaining semantic value was found ⇒ deletion (1d0b767); after B4 was narrowed, it was likewise identified and, because its semantics are important, retained and explicitly annotated (1d0b767)                 |
| **Opcodes / instructions that cannot produce values**                  | **Add construction sites or delete the opcode** | B8 (`TailCall`), B9 (`Switch`, whose opcode round-trip test was explicitly registered as `WHITELIST=["SWITCH"]`). B10 was fixed under D33 (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the task 3.20.29 commit message) and has been removed from the backlog. The remaining item has three possible dispositions and cannot remain as-is; D32/D33/D34 have adjudicated it, to be handled together with the `.42` version upgrade                |
| **Data-loss defects**                                                  | ~~Independent issue~~ **P7 batch e (D52)**      | The two genuine losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                                         |
| **Valid code without module identity**                                 | **Transform, do not delete**                    | F1 (`semantic_tokens.rs`): change `include!` to a genuine `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                               |
| **Items requiring a decision**                                         | **List as open questions**                      | F2’s wasm32 cleanup is registered under [09](09-execution-wbs.md) §P10 **S7** (gating the project-mode subtree on wasm32; user decision B on 2026-10-18), and the measurements closed on 2026-11-30 with a decision **not to implement it** (the upper-bound benefit is 0.42%, which does not justify adding cfg attributes at 31 call sites; all three previously unverified items have now been completed; see “F2 Determination” §VI). Layer-order corrections expose new diagnostics |

### Directions Not Adopted

- **Treat everything as eligible for “complete deletion,” including orphaned tests**—the 1,005 lines
  of tests with genuine assertions are assets. The deletion cost is a one-line `mod` declaration,
  while the benefit is restoring coverage to CI. The authorization means “deletion is permitted,”
  not “deletion is required.”
- **Only add gates without changing code**—gates can prevent regressions, but B1’s 415 lines, the
  dispatch chain, and 96 lines of dead ladder code **already exist**; gates alone would merely
  freeze them in the baseline.
- **Retain the `accepted` status of RFC-018 / RFC-028 and only supplement the
  documentation**—`rfc/index.md:131` defines “accepted” as “entered the implementation phase,” so
  readers would reasonably assume an implementation exists. `TRACKING.md` already provides a
  precedent for an `impl_status` field (used by five RFCs), making the cost of adding the field far
  lower than the cost of inaccurate status.

## Implementation Essentials

**This article requires no equivalence criterion** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item must still be confirmed to
have no references**. In the global phase sequence of RFC-039, S1 corresponds to P1, and S2-S6
correspond to P10.

| Phase | Content                                                                                                                                      | Acceptance                                                                                                                                                                                                                                                                               |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphaned tests with assertions (**1,005 lines / 78 tests**)                                                                           | The test counts for the five modules lexer / pratt / passes / emitter / template increase under `cargo test`; **real defects are expected to be exposed** (the overflow path in `literals.rs` and the previously untested invalid `\x`/`\u` escapes), so time must be reserved for fixes |
| S2    | Delete pure-placeholder dead code (B1/B3/B6/B7 with the 05 cleanup/C6/E1)                                                                    | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                                 |
| S3    | Handle paper-only design documents (C1-C3 + clean up `config.js` in sync as part of E6)                                                      | The documentation site builds without 404 errors; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                                |
| S4    | Correct RFC statuses (C4/C5/F3—add an “Implementation Status” column to `TRACKING.md`)                                                       | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically; **do not edit it manually**)                                                                                                                                                                  |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                                 | The compiler can identify the genuinely dead code                                                                                                                                                                                                                                        |
| S6    | Implement the decisions for opcodes that cannot produce values (B8/B9/F8 pending, under D32/D33/D34; **B10 is complete**)                    | Delete the dead paths for `Switch` / `TailCall`; implement the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the task 3.20.29 commit message)                                                               |
| S7    | Transform `include!` (F1, construction steps assigned to [09](09-execution-wbs.md) §P5 5.1) + correct layer order (F4, assigned to P4 4.4.1) | See `02-stage-contract.md`                                                                                                                                                                                                                                                               |

**S1 must be performed first, and time must be reserved for defect fixes.** Its value is not
“cleanup,” but **restoring 1,005 lines / 78 tests that have never run to CI**—until then, every
assessment of test coverage is based on inaccurate figures.

## Known Limitations and Risks

- **S1 will expose real defects.** The four radix scanners in `literals.rs` contain four isomorphic
  branches that “continue consuming after overflow without reporting an error,” the entire
  `scan_leading_dot` function, and the invalid `\x`/`\u` escape paths—all have never been tested.
  Reviving the tests will probably require code fixes, delaying the subsequent refactoring.
- **B9/B10 involve language-behavior decisions.** For `Switch` and `UnaryOp::Not`, choosing between
  “adding construction sites” and “deleting the opcode” requires considering whether they are part
  of the surface on which published corpora depend.
- **After C1-C3 are deleted, cross-file analysis capability documentation will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code.** Determinations other than Form 2 require item-by-item human review, and **this inventory
  does not constitute exhaustive proof**.
- **In Rust, `pub` items do not trigger `dead_code` warnings**, so zero-call `pub` types (B2, B4)
  cannot be discovered automatically by the compiler and must be found through searches.
- **Deleting the half-finished RFC-023 removal (B1)** fulfills the decision that “closures have been
  removed from the language”; **correcting inaccurate status** (C4/C5/F3) restores the reference
  value of `TRACKING.md`.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) for the item-by-item
> decisions (D1–D50). **No pending items remain in this article.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  Source decision for the B1 residue
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — The unwired `§4.1` runtime check insertion in B3
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Caching and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — Formal home for C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — Higher-level master plan
- [Refactoring Equivalence Criterion](07-equivalence-oracle.md) — Criterion requirements for the C6
  category
- `src/frontend/core/typecheck/layers/README.md` — Actual proof-layer call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — Example of this repository’s build-time gates

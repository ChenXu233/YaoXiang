# Dead Code and Paper Design Cleanup

> **Companion design document.** This article is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria tiers, and execution-stage ordering are covered in the main RFC-039
> text; see the [index for this directory](index.md) for the positioning of each companion document.

## Positioning and Scope

This article provides an inventory of dead code and paper designs in the YaoXiang repository, the
methods used to identify them, the disposition decision for each item, and the execution order.
There are four categories of cleanup targets:

| Category                                                                      | Scale                                                                  |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Files that have never participated in compilation                             | 24 files / 2,628 lines (of which 23 are genuine orphans / 1,081 lines) |
| Dead code that is compiled but never called                                   | 1,500+ lines                                                           |
| Design documents describing an architecture that never existed                | Three documents under `docs/src/dev/design/check/`                     |
| Features attached to the default entry point, with zero tests and zero output | 1,152 lines under `src/repl/`                                          |

**The authorized scope is “permission for outright deletion”** (decision dated 2026-10-03). However,
this article recommends dispositions for several items that are **contrary to “delete
outright”**—see [Key Decisions and Rationale](#关键决策与理由).

This article **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
stage contracts (see `02-stage-contract.md`), or criterion design (see `07-equivalence-oracle.md`).
B3 records that the entire `layers/dispatch.rs` chain was never wired in; its deletion is assigned
to S2.

## Current State

### Three Forms of Dead-Code Debt

**Form 1: Placeholder.** The code exists, appears to be doing something, but does nothing in
practice.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero call sites** in
  the compiler. It implements the “runtime check insertion” mechanism designed in `RFC-027 §4.1`,
  but is **completely unwired**.
- `check_type_equivalence` at `src/frontend/core/sema/layers/equivalence.rs:391` (the `ProofContext`
  entry point) is called only by three test modules within the crate. It has **been narrowed to
  `pub(crate)` (1d0b767, P10 S5)**. **Note:** `is_subtype` in the same file is used in production by
  `inference/assignment.rs:17`, so **the entire file must not be deleted**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It **is not a second execution backend**—the
  `Executor` trait at `backends/mod.rs:356` currently has only one implementor, the interpreter.
  This point needs clarification because the directory name is misleading.

**Form 2: Residue.** An upstream decision has already been made, but the deletion was only half
completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) contains six residual types:
  `FunctionInstance` (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. The **source is explicit**: when
  `RFC-023` deprecated the “closure capture model,” it declared that “**roughly 850 lines of code
  would be deleted together with the closure model**.” These 415 lines are the residue that survived
  from those 850 lines—**the deletion was only half completed**. **Verification:** a
  whole-repository word-boundary search for these six types produces **zero hits outside
  `instance.rs`** (including tests). The `pub use passes::mono::instance::*;` at `middle/mod.rs:40`
  is only a glob pass-through and does not constitute consumption.

**Form 3: False Coverage.** This is the most dangerous form because **it makes the repository appear
more reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` has only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **Nowhere is
`mod tests;` declared**, so the entire `lexer/tests/` subtree—13 files and 686 lines—**has never
participated in compilation**.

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

(`fstring.rs` is 90 lines / 11 tests and is genuinely compiled, but through the `#[path]` side path
rather than `mod tests;`; `mod.rs` is a 38-line declaration file with no assertions.)

**Only one file, with 12 tests, is actually running in the lexer layer, and every test covers only
the raw brace protocol for f-strings.**

The danger of this form is that `cargo test` will not fail—tests that never ran cannot fail—and CI
has no test-count baseline or wiring check.

### Paper Design

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “the design was completed but not implemented”; rather, **the
documents describe a different system that never existed**, while presenting “a possible future
design” as “defects in an implemented system.”

## Methodology and Confidence Statement

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, the analysis resolves every `mod`
/ `pub mod` / `#[path]` declaration across all 509 `.rs` files, constructs a module graph, and
performs BFS reachability analysis. `include!` targets are evaluated separately and are not counted
as reachable.

**This method has known false-positive patterns, two of which were actually triggered while writing
this document:**

1. `Split-Path` returns `\` on Windows, which does not match forward-slash keys, leading to a
   temporary false report of 499 orphans.
2. **For a non-`mod.rs` file, the child-module directory is `自身名/`, not
   `父目录/`**—`orchestrator.rs`’s `mod tests` was parsed as `src/frontend/module/tests/`, nearly
   classifying 753 lines of live tests as dead code.

Therefore, **every conclusion was confirmed twice: by reading the actual file and by searching for
actual references**. Items that failed the second confirmation were not included in this article.

### Line-Count Definition

All line counts in this article use `(Get-Content).Count`. **Note that `Measure-Object -Line` skips
blank lines and systematically undercounts by about 5%** (for example, `manifesto.md` is reported as
658 lines with `-Line`, but actually has 893 lines). An earlier analysis of this repository produced
a low total because of this counting method; the figures here have been corrected.

### Known Limitations

- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code.** Forms other than Form 2 require item-by-item human judgment.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types must be
  found through searches; this method does not cover them.
- This article does not run the compiler, so every “never ran” conclusion is a static determination.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** `semantic_tokens.rs` belongs to Form 4 (see Section F); the
remaining **23 files / 1,081 lines are genuine orphans**.

| Path                                                          | Scale                   | Contents                                                                      | Basis for Determination                                                                                                                                                                                     |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entire `src/frontend/core/lexer/tests/` subtree, **13 files** | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod` declarations; the sole test declaration at `:104-106` is an `#[path]` to `tests/fstring.rs`. A whole-directory `grep 'mod tests'` matches only `mod.rs:105` |
| 3 files under `src/frontend/pipeline/tests/`                  | 14 lines                | All are placeholder documentation comments, with zero assertions              | The full 740-line `src/frontend/pipeline.rs` contains no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declarations (`Select-String` has zero matches)                                                     |
| 3 files under `src/package/template/tests/`                   | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | The 7-line `src/package/template/mod.rs` declares only `mod gitignore; mod main_yx;` and no `mod tests;`                                                                                                    |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                             |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same                                                                          | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                                |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same                                                                          | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                                        |

**The final three items total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories whose `mod.rs` files appear complete, making them more deceptive than an
entirely orphaned directory.

Two other files under `lexer/tests/` also exhibit the “declared but declaration omitted” form, but
they are already included in the 629 lines in the first row and **are not counted twice**:
`lexer_mod.rs` (89 lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod` declarations but lacks
`mod lexer_mod;`) and `symbols.rs` (70 lines / 3 tests, likewise).

**The total number of real tests that have never run is 1,005 lines / 78 tests**: lexer 629/55 +
pratt / passes / emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`**: it tests the production-unused `Precedence`
enum and `PrecedenceContext` in `precedence.rs` (96 lines of dead code). Even if it were wired in,
it would still be testing a dead path.

Another item hidden among the 23 genuine orphans is
`src/frontend/core/typecheck/tests/semantic_db.rs` (5 lines, zero tests): `typecheck/tests/mod.rs`
declares 23 test modules but omits this one. The file contains only a single `use` and is a pure
remnant. During the S1 revival, delete it as part of the wiring work or add assertions.

## B. Dead Code That Is Compiled but Never Called

| #   | Location                                                                                              | Scale                   | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --- | ----------------------------------------------------------------------------------------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                          | 415 lines / 6 types     | **Deleted (8571889e0, P10 S2)**: a whole-repository word-boundary search produced zero hits outside `instance.rs`, including tests. Source: RFC-023 declared the deletion of roughly 850 lines, but only half was deleted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| B2  | `src/frontend/core/sema/inference/types.rs` (previously `typecheck/inference/types.rs`)               | 36 lines                | `TypeSystem` + **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original record of “four pure functions” was inaccurate). The only reference chain is the `pub mod types;` and `pub use types::TypeSystem;` pass-throughs in `inference/mod.rs`; there are zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**, together with the two declaration lines                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| B3  | Entire chain in `src/frontend/core/typecheck/layers/dispatch.rs`                                      | —                       | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` had zero call sites. The runtime check insertion from RFC-027 §4.1 was never wired in. Note that it was declared at `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (previously `typecheck/layers/equivalence.rs:216`) | —                       | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no production callers” (1d0b767, P10 S5)**. **`is_subtype` in the same file must be retained** because it is used in production by `inference/assignment.rs:17`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                               | Policy 2                | Described by its own comment as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                      | 96 lines                | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired in by `0865d690d`, and `pratt/tests/mod.rs` now declares the module)**: the `Precedence` enum + `PrecedenceContext`. **Their only external reference is `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—but that test file itself was never compiled** (`pratt/tests/mod.rs` declared only `led` / `nud` / `precedence`). Therefore, the two **must be deleted together**: deleting only the tests would leave 96 lines of dead code, while deleting only the enum would break test compilation                                                                                                                                                                                                                                                                                                                                                                                                 |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                      | Approximately 120 lines | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active old-syntax rejection gates, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) contains only the comment `// 旧语法已移除`, but **the function does not consume any tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The disposition is to review the behavior together with 05-frontend-paradigm.md (Decision D27: naturally removed with the grammar migration), rather than deleting it directly as dead code**                                                                                                                                                                                                                                                                                                            |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                     | —                       | **Deleted (6753bbe, P10 S6.1)**. Repository-wide, there are only match arms and no construction sites. The “no construction site (dead path)” comment at `bytecode.rs:2156` is **accurate** (the encoding branches at `translator.rs:530` / `1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| B9  | `Switch` opcode                                                                                       | —                       | **Completed (`92b3229` in 7e.1, reclaiming the opcode value and deleting the variant)**. `backends/common/opcode.rs` defines it, and there are variant, `opcode()` / `size()` arms, and decoding arms, **but zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It is explicitly registered as a known dead path by the tests**: the `WHITELIST: &[&str] = &["SWITCH"]` at `tests/bytecode.rs:1035-1040` fails if the set difference is nonempty                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| B10 | `UnaryOp::Not` (bytecode unary logical NOT)                                                           | —                       | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that `opcode()` ignored the `op` field when encoding, causing Not and Neg to emit the same `I64_NEG`; the decoder also constructed only `Neg`, so an encoding/decoding round trip rewrote logical NOT as negation (in direct `.42` execution, `!x` became `-x`; the interpreter’s in-memory path happened to return the correct answer through a Neg-on-Bool compensation arm, so the defect affected encoding fidelity rather than current results). The fix added the dedicated opcode `I64_NOT` (`0x2C`): `opcode()` now selects the code from the `op` field + the decoder gained an arm that restores `Not` + the translator’s `Not` arm emits the new opcode + `opcode_name` registers it; the executor’s existing `Not` execution arm connects naturally. The old `.42` decoding behavior for `I64_NEG` remains unchanged. See the commit message for task 3.20.29 for the criterion chain |
| B11 | Four instances of `#[allow(dead_code)]`                                                               | —                       | `ownership.rs:36` `ParamOwnership` and `emitter/text.rs:237` `hint_prefix` are genuine dead code; `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` is a conservative exemption for an extern binding and **should reasonably be retained**; `std/tests/stdlib_docs.rs:250` `docs_path_for` is a test helper                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                                 | —                       | **Zero production construction sites** (the only construction site manually constructs the node in the test at `parser/tests/ast.rs:828`), but there are **12 production consumers + 2 exhaustive match arms** (the full list appears in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, `layers/termination.rs:752`, plus `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions use `Expr::Lambda` (`nud.rs:425-429`) + `StmtKind::Assign` (`declarations.rs:462-479`). Deletion is assigned to P6 (the 16-item change list in 03 §5.5)                                                                                          |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                               | —                       | The repository has only consumer arms and **no construction sites** (the same form as B8), and their payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits the no-op placeholder `vec![0, 0, 0]`. **WBS 6.6.11 deleted them** (both variants + all `normalize` / `verify` / `mono` / `translator` consumer arms + the consequently orphaned `substitute_block` / `substitute_instruction` / `substitute_type_ast` / `translate_cast`). A grep of 216 IR snapshots produces zero matches for this form. **The deletion does not affect syntax-level `as` support**, but makes the existing gap that “`as` semantics have not been implemented” more visible ⇒ the gap and evidence chain are recorded in the commit message for task 6.6.11; see `docs/src/reference/language-spec/syntax.md` §2.6 for the corresponding SPEC note                                                                                          |

## C. Paper Design

| #   | Target                                                                          | Scale                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: the described `CheckSession` (including the Rust draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` have zero repository-wide matches. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` internally (the full path); `:46` also refers to the busy-wait debounce in `command.rs`—but **`command.rs` contains neither `Instant` nor `recv_timeout`** (the only repository-wide occurrence of `recv_timeout` is in `backends/runtime/tests/facade.rs`)         |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that the placeholder implementations under `traits/` (coherence / impl_check / object_safety / resolution) are incomplete—but **the `traits/` directory does not exist** (`Test-Path` = False), and all these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates an independent Compiler for each file—**that function does not exist** and appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                      |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: rewritten around the 12-stage table and actual entry points, correcting two hard errors: “only performs the first two steps” and “watch mode performs incremental checks.” Original evidence: `:14` claimed that “watch mode rechecks only affected files,” while `:27` claimed that “check performs only the first two steps.” In reality, `check_project` also performs vendor consistency, project-role classification, dead-code analysis, and W1006; the `Check` subcommand of `main.rs` has **no `--watch` flag** (every `#[arg]` declaration was checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Action completed (444a9771a, P10 S4)**: moved back to `draft/` under D46, with `index.md` and repository-wide links synchronized. Original evidence: the AOT hits at `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **all comments**. `Cargo.toml` has no cranelift / llvm / inkwell. `:861-876` contains an implementation checklist with every item still `- [ ]`, but the status is marked `accepted`                                                                                                                                                        |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Action completed (444a9771a)**: added `impl_status: 'not-started'`, and `TRACKING.md` now shows “Not Started.” Original evidence: `028-jit-compiler.md:99-126` required six files under `src/backends/jit/` + `middle/passes/ir_normalize.rs`, **none of which exist**. The status is `draft`, which is comparatively honest                                                                                                                                                                                                                                                                         |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **physical evidence**: the filenames correspond precisely to the `ModuleCache` and incremental scheduler in the C1 design. **Someone created test skeletons according to the design, found that the pipeline had no corresponding implementation, and left them unfinished**                                                                                                                                                                                                                                                                                          |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | The `//! §6.1: CheckSession incremental checking` at `util/diagnostic/tests/mod.rs:4` and the `§4.4` / `§5.2` references in `mod_tests.rs:4` point to this **gitignored planning document** (`.gitignore` includes `superpowers/`). These § references are **archaeological references to obsolete APIs**                                                                                                                                                                                                                                                                                              |

### The Actual Location of Cross-File Analysis

The cross-file analysis capabilities described by C1-C3 **do exist**, but under entirely different
paths:

| Component           | Location                              | Lines                   |
| ------------------- | ------------------------------------- | ----------------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439                     |
| Resolver            | `src/frontend/module/resolver.rs`     | 195                     |
| Role classification | `src/frontend/module/roles.rs`        | 388                     |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206                     |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528                   |
| **Total**           |                                       | **Approximately 2,670** |

Therefore, the disposition for C1-C3 is **not to delete the capability, but to delete the misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### RFC-019 Requires Clarification

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` is **already in the `deprecated/` directory**,
and the residual review found it **clean** (`homoicon` has zero repository-wide matches; the end of
the document contains the honest conclusion, “If this is restarted in the future, begin with
proof/prototype experiments, not with an RFC”). **It requires no additional disposition**—the item
is in the authorization inventory, but review confirms that it is already in its terminal state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains four files totaling **1,152 lines**, with **zero `#[cfg(test)]` and zero
`#[test]` functions**. Meanwhile, `src/main.rs:440` is
`args.command.unwrap_or(Commands::Repl)`—**directly executing `yaoxiang` without arguments enters
the REPL**.

| #   | Fact                                         | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed** | It appears only twice under `src/repl/`: the definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code, and **the REPL never echoes any evaluation result**                                                                                                                                                                                                          |
| D2  | **No cross-turn state**                      | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` does not inject historical definitions either. The `VariableInfo::Value` (`eval.rs:23`) branch is unreachable. `REPLContext.variables` exists solely to support completion and does not participate in evaluation                                          |
| D3  | **The wrapping syntax appears obsolete**     | `eval.rs:314` / `316` produce `main() -> () = () => { code }` (the old-style function declaration header `name() -> Ret`), whereas the current specification form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the specification table in RFC-007:94 consistently uses `name: (a: Type) -> Ret`). **The compiler was not run for empirical verification; if this is correct, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                           | `mod.rs:454-466` prints two lines and returns. Breakpoints are stored (`mod.rs:319`), but **the interpreter never queries them**                                                                                                                                                                                                                                                                                                             |
| D5  | `:history` is a stub                         | `mod.rs:387` prints “not yet implemented”                                                                                                                                                                                                                                                                                                                                                                                                    |
| D6  | Duplicates `lib.rs`                          | `eval_code` at `lib.rs:85` and `repl/eval.rs:wrap_code` are **two independent implementations of “automatically wrap main”**, and their wrapping forms differ                                                                                                                                                                                                                                                                                |

## E. Local Cleanup Items

| #   | Location                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists in the current tree**: an empty directory tree at the root level. It was almost certainly caused by concatenating the string `"undefined"` into a path. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to fallback output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic path is predictable. Replace it with meaningful fallback output                                                                                                                                                                                                                                                                                                                                                                         |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 near-duplicate lines**, differing only in dependency source and path-dependency skipping. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Old-function-syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax` (`:120-122`) contains only one comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “Tool Design” sidebar explicitly listed `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If C1-C3 are deleted, this location must be cleaned up in sync**, or the documentation site will contain broken links. **Cleaned (caebf3f)**: actual behavior at `:413-414`; the sidebar now contains only `check command` and `Diagnostic System`                                                                                                                                                                                                                                                      |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent widths (f32 × f64)**. There are no `From` / `TryFrom` implementations; conversions are handwritten and scattered across call sites (`const_eval.rs` / `ir_gen.rs`). The `kind()` implementation at `const_data.rs:44` has an active `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: consolidate into one definition + add explicit conversions + replace `todo!()` with fallback output; assigned to P10 (local cleanup item)**. Registered by the P0 gate on 2026-10-06 (Criterion A, J=0.56)               |
| E8  | Redundant downstream mappings from `Literal` (Prohibition 3 A)                                          | At least three identical `Literal → MonoType` match arms exist (`inference/expressions.rs`, `checker.rs`, and the now-deleted `inference/patterns.rs`—the third disappeared with the orphan module deleted under #596); `Literal → ir::ConstValue` has 19 handwritten conversions in `ir_gen.rs`, and `Literal → const_data::ConstValue` has 4 handwritten conversions in `const_eval.rs`, with no shared conversion point. **Disposition: move the three typecheck-side locations to a shared layer under P6; consolidate the `ir_gen` / `const_eval` side with the E7 `ConstValue` merge under P10**. Registered by the P0 gate on 2026-10-06 |

### Data Loss: Two Cases, Not Three

The original `impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) hard-coded three discards.
The 7e review found two genuine losses and one false positive:

| Line (Old) | Discarded Content                | Review Conclusion                                                                                                                                                                           |
| ---------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upvalue_count: 0`               | **Genuine loss**: persisted since v5 (7e.1)                                                                                                                                                 |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: the field has no producer or consumer, and the language has no throw/try/catch (RFC-030/036) ⇒ it is a dead field and is not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: persisted since v5 (7e.3), with the representation unified as `MonoType` (7e.4)                                                                                           |

Criterion: an empty table with no producer is not lost data; it is a dead path—the same criterion as
D32. The `.42` `VERSION` was raised from 4 to 5 in one change covering both genuine losses (Decision
D52). This section is included only to prevent the entries from being mistaken for dead code and
removed.

## F. Do Not Delete; Mark or Decide Instead

| #   | Target                                                                                                                                                                                                                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**already a real `mod`**: 1,553 lines)                                                                                                                                                                                                      | **It is not dead code.** At the time, it was spliced into `checker.rs` through `include!` (the repository’s only `include!`), and **the file was not declared as any module** (a repository-wide `grep 'mod semantic_tokens'` produced zero matches). Its first line was directly `impl TypeChecker {`, with no `use` header of its own, and `checker/` contained only this one file. The consequences were the absence of module identity, failure of visibility isolation, broken rust-analyzer navigation and symbol search, and treatment by the toolchain as part of `checker.rs`. At that time, the actual `checker` module was 5,618 + 1,547 ≈ 7,165 lines (now `checker.rs` is 4,167 lines + three `checker/` submodules of 1,553 / 1,107 / 470 lines). **Fix: convert it to a real `mod`** (clearing the B1 inventory under `check-boundary`), not delete it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| F2  | wasm attributes (both direct and negated forms within the same line are counted): the current `src/` tree contains the literal `wasm32` in **29** files, with **22** containing actual attributes and **7** merely mentioning it; `orchestrator.rs` contains **10** attributes (4 direct + 6 negated) | **It is not dead code.** The wasm target is carried by an **independent shim crate**: `wasm/Cargo.toml:10-11` sets `crate-type = ["cdylib"]`, `:18` adds `wasm-bindgen = "0.2"`, and `:17` depends on the main crate. The root `Cargo.toml:3` `exclude = ["wasm", ...]` explicitly confirms that it is an independent crate. Looking only at the root `Cargo.toml:31` `crate-type = ["rlib"]` would lead to the false conclusion that these branches are defensive dead code—**that inference is invalid**. The CI wasm build is at `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), invoked by `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152 lines**) may call under the wasm target (`src/lib.rs:151` / `:170` / `:187` gate `run_file` / `run_project` / `build_bytecode` as a whole). **The cleanup scope has been determined**: four wasm arms are runtime-unreachable in the playground scenario but load-bearing at compile time because their call sites are not gated; six `not(wasm32)` arms are load-bearing on native targets ⇒ **there are no directly deletable low-risk items**—see “F2 Assessment” below for the item-by-item determination (Decision D35: delete unreachable items, retain reachable ones)            |
| F3  | Column structure of `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                                        | **Action completed (444a9771a)**: `TRACKING.md` now has an “Implementation Status” column, generated by `check_tracking.py` from the frontmatter’s `impl_status` (five-value vocabulary, default `--`, with unknown values displayed verbatim and a WARNING). Original evidence: there was only a “Status” column (document status), and **no “Implementation Status” column**, so it could not represent the error where “an RFC is marked complete but the code does not exist.” Only 5 of 52 RFCs had an `impl_status` field (`027` in-progress, `017` / `014` / `014b` complete, `review/027a` partial). **All 26 accepted RFCs omitted implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                                        | **Handled (4.4.1)**: the README now describes the actual call order of `checker.rs::check_module_impl` (refinement traversal `predicate` → `termination` → `ownership` → type-constraint solving), with line numbers in parentheses taken from the current tree and locations anchored by function name or driver point; it no longer claims that “lower layers do not run when an upper layer fails” (there is actually no short-circuit), and `equivalence` is described by its true identity as a “shared type-comparison utility + proof entry point used only by tests.” This row is now only a record of the completed disposition and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                               | `:79` places RFC-026a in the “Accepted RFCs” table, but its status column says “RFCs under review”; the “RFCs under review” section at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                           | **Neither is tracked by Git** (`git ls-files` returns nothing), and both are excluded by `.gitignore`. **This is not a problem**; it is recorded only to prevent later audits from misclassifying them as “committed binaries”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                                  | **Action completed (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-start prefix matcher** (`trim_start().strip_prefix("(\"")` takes it through the next quote), relies on the `("E1001", ...)` tuple syntax, and **is not a parser**. Its architecture (`parse` + `validate` + a build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode form (approximately 30 lines)**. This belongs to follow-up work in 06-cleanup-inventory.md or to a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                           | **Action completed (a2e570c, P10 S6.2)**. There are 80 constants, zero duplicates, and the range is `0x00..0xE2` (a span of 227, with **144 holes**). The same opcode facts were once expressed in **five places** (consolidated into a single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()` (`bytecode.rs:558-646`) / `size()` (`649-803`) / `opcode::opcode_name()` (`opcode.rs:120-206`) / the decoding match (`bytecode.rs:978-2302`) / 48 `translate_*` functions (`translator.rs:676-1577`). **The compiler enforces only two of them** (the dispatch table at `backends/.../executor/debug.rs:194` + the exhaustive matches in each `ops/*.rs` function family); a missing arm in `opcode()` / `size()` / the decoder / an encoder fails only when running `.42` artifacts. The comments in the `size()` table (`649-803`) describe an encoding that does not match reality (`bytecode.rs:2181-2182`), and there was **no systematic differential test** (80 fully covering differential tests have now been added). Operator semantics also use a third parallel enumeration here (`BinaryOp` / `UnaryOp` / `CompareOp`, `bytecode.rs:70/97/106`, with another naming set for `Rem` / `Xor` / `Sar`) and should be consolidated as part of the opcode generation-time gate. The target location is `middle/bytecode/opcode.rs` (accompanying the bytecode-domain merge, eliminating the L3→L4 reverse dependency; see 01) |

### F2 Assessment: Reachability of wasm Attributes in `orchestrator.rs` (decision dated 2026-10-18; no cleanup)

**Assessment surface** = the wasm production build (the shim crate built by `wasm-pack`; see the F2
row); **assessment revision** `b5e68b3c9`. This section records only the assessment conclusions and
makes no cleanup commitment (cleanup belongs to P10 / D35).

#### 1. Counting Definition (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` contains **10 wasm attributes** = 4 direct
  (`target_arch = "wasm32"`) + 6 negated (`not(...)`).
- The counting definition is **the `#[cfg(...)]` attribute text on the same line**, counting both
  direct and negated forms (this is also the definition used for the “12” in 02); runtime
  `cfg!(...)` macros are not counted—a repository-wide
  `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` produces zero matches.
- The “12” is not an error; it is **a fact from an older revision**: `544695ea9` (when the RFC-039
  design document was first committed) had 5 direct + 7 negated = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference comes from **a pair of attributes being moved out as a pair**: `6ec330d22` (WBS
  4.2.2, slimming `check_project` into a `Program` constructor; a net deletion of 252 lines from
  `orchestrator.rs` in that commit) moved `role_context`, together with its `not(wasm32)`
  implementation and `wasm32` stub, to `src/driver/helpers.rs:360/394`—thereby reducing
  `orchestrator.rs` from 12 to 10 without eliminating the mechanism.
- A revision-by-revision review was performed (actually executed for this assessment; `6ec330d22` is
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

#### 2. The Three Questions (Splitting Them Prevents Load-Bearing Arms from Being Misclassified as Dead Code)

1. **Compile-time existence**—does the arm participate in compilation for that target?
2. **Runtime reachability**—is there a call chain from the playground entry point under that target?
3. **Deletion cost**—would deleting it break compilation for that target (are the call sites gated
   as well)?

#### 3. Assessment Starting Point (Playground Entry Point and Stage Table)

- Entry points: `wasm/src/lib.rs` (now 152 lines) `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only `Pipeline` and does not
  touch the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` follows `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`;
  `SingleFile | WasmPlayground` appears in the same table at `:135`): Parsing / Typecheck /
  DeadCodeAnalysis / ProofExecution / IrGeneration / Monomorphization—**excluding**
  VendorConsistency / Discovery / Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### 4. Item-by-Item Assessment (10 Attributes in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated Target                                                        | Compiled in wasm Build                      | Runtime-Reachable from Playground                                                                                                                                                                  | Deletion Cost (Are Call Sites Gated?)                                                             |
| --- | ---------------------------- | ------------------------------------------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| 1   | `:271` direct                | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)       | Yes                                         | **No**: the sole call site, `src/driver/arms.rs:1195` (the VendorConsistency arm), is not in the playground stage table                                                                            | High: `arms.rs:1195` is not gated, so deleting only the arm would cause the wasm build to fail    |
| 2   | `:418` direct                | wasm arm of `discover_with_used` (`:400`) (empties `lock_versions`) | Yes                                         | **No**: call sites are `arms.rs:1221` (the Discovery arm) and `src/driver/helpers.rs:686` (the Check-form reference pool `collect_package_refs`, called only by the Check branch at `arms.rs:521`) | High: same as above                                                                               |
| 3   | `:655` direct                | wasm stub for `member_context` (`:656-659`)                         | Yes                                         | **No**: the sole call site is `:404` (inside the function body from #2)                                                                                                                            | High: `:404` is not gated                                                                         |
| 4   | `:753` direct                | wasm stub for `dep_import_surface` (`:754-756`)                     | Yes                                         | **No**: call sites are `:671` (in `resolve_in_package_root`) and `:813` (in `resolve_in_vendor_with_lock`), rooted at `:468` in `resolve_module_path` (within the BFS of `discover_with_used`)     | High: same as above                                                                               |
| 5   | `:41` negated                | `use crate::package::manifest::PackageManifest;`                    | No (does not participate in the wasm build) | Not applicable                                                                                                                                                                                     | Load-bearing on native: used at `:678` / `:747`                                                   |
| 6   | `:276` negated               | native arm of `ensure_vendor_consistency`                           | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing on native: VendorConsistency appears in three stage tables at `program.rs:61/98/113` |
| 7   | `:413` negated               | native arm of `discover_with_used` (lock reading)                   | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing on native: Discovery appears at `program.rs:62/99/114`                               |
| 8   | `:607` negated               | native `member_context` (workspace resolution)                      | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing on native: call site at `:404`                                                       |
| 9   | `:677` negated               | manifest-name reading in `resolve_in_package_root`                  | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing on native: `:544/:547` ← `:468`                                                      |
| 10  | `:745` negated               | native `dep_import_surface`                                         | No                                          | Not applicable                                                                                                                                                                                     | Load-bearing on native: `:671` / `:813`                                                           |

#### 5. Conclusions

1. **The four wasm arms are runtime-unreachable in the playground scenario** (#1-#4; evidence = the
   stage table does not include the stage containing their sole call sites), but they are
   **load-bearing at compile time**. Executing D35’s literal instruction to “delete unreachable
   items” would fail to compile—the feasible form would be to “gate the entire project-mode subtree
   (the discovery/resolution functions in `orchestrator.rs` + the driver’s
   VendorConsistency/Discovery arms + the reference-pool collection in `helpers.rs`) on wasm32”; the
   actual gain would be 0.09%, with an upper bound of 0.42%, as measured in Section 6.
2. **The six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time),
   and all are load-bearing on native targets (the MultiFile / Check / Lsp stage tables).
   “Unreachable from the playground ⇒ delete” **does not apply**: deleting under that definition
   would directly break the CLI/LSP.
3. ⇒ This directory has **no “directly deletable, low-risk” item**; the only possible cleanup
   benefit from F2 is reducing the size of the wasm artifact, whose upper bound has been measured at
   0.42% (see Section 6).

#### 6. Measurements (2026-11-30; assessment surface = the wasm artifact delivered to the documentation site)

1. **Upper bound on gating benefit: 0.42%**: the release artifact `yaoxiang_wasm.wasm` is 24,139,651
   bytes (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The entire gateable surface is approximately 100 KB: `frontend::module` 62,107 (55
   functions) + `driver::arms::Driver::linking` 33,388 + several additional KB for the other project
   arms. Gating only the discovery/resolution family in `orchestrator.rs` yields 21,950 bytes (17
   functions), **0.09%**. `registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 are
   required by the typechecker and cannot be gated.
2. **Unreachable items have already been removed by whole-program optimization**: the delivered
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path`; the complete `lsp` / `package` / `repl` trees and `std::fs` are each 0
   bytes—`lto = true` + `codegen-units = 1` already prune by reachability.
3. **Method**: the same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes; the increase is the name section), and the name section was parsed to attribute each
   function body’s bytes to its function name. The two versions’ code-section function bodies total
   22,455,849 / 22,456,012 bytes (a difference of 163 bytes and one function), so the attribution
   holds for the delivered artifact.
4. **Size profile** (for later size-related tasks): `yaoxiang` 3,365,487 bytes (13.9%), `core`
   2,867,696, `alloc` 510,759, `std` 487,576, `wasm-bindgen` describe stubs 107,103; `wasm-opt` is
   not enabled (`wasm-opt = false` under `[package.metadata.wasm-pack.profile.release]` in
   `wasm/Cargo.toml`). In the 24 MB artifact, project mode accounts for less than half a percentage
   point; size is not an issue in this subtree.
5. **Still unverified (the only residual item)**: external consumers—the root crate does not set
   `publish = false`; if a third party compiles the main crate for `wasm32-unknown-unknown` and
   invokes project-mode APIs, it receives a set of silently degraded stubs
   (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` receives empty lock
   versions). This is the **only realistic difference between silent degradation and a compilation
   error**, and the only remaining reason to gate beyond size considerations. There are no known
   consumers of this surface, so the current behavior is retained without gating (closed on
   2026-11-30).
6. On native targets, **“load-bearing” means a static call chain + stage table**: this assessment
   produces no code changes, so there is no need for end-to-end verification after gating.

#### 7. Appendix: Repository-Level Count Review (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # includes the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # contains actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! definition
```

The “wasm status” in `02` uses the same definition as the F2 row: the current tree contains the
literal `wasm32` in **29** files / **22** files contain actual `#[cfg(...)]` attributes / **7**
merely mention it; `orchestrator.rs` contains **16** occurrences = **10 attributes** (4 direct + 6
negated) + 6 comments (the seven files that merely mention it are `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, and `src/util/wasm_z3_shims.rs`).

## G. Gate and Criterion Findings Registry (Added from 2026-10-06 and Continued During Each Stage)

`scripts/ci/check-concepts.py` (Prohibition 1 A/B/C/D) first ran on 2026-10-06. Under the division
of labor in which “the gate reports only suspects and humans adjudicate” (see “Known Limitations” in
[08](08-maintenance-mechanism.md)), this section records adjudication results and disposition
ownership. Unexpanded matches (25 Criterion A violations and all Criterion B suspects) will be
reviewed pairwise as the corresponding stage proceeds.

| #   | Target                                                                                               | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Disposition Ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | ---------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                        | **Legitimate structure, not parallel representations**: a value/type-tag pair maintained in a 1:1 relationship by the exhaustive `value_type()` (`value.rs:326-369`); missing an arm causes a compilation failure. However, external consumption of `ValueType` is effectively limited to `{:?}` formatting on std/os/fs/net error paths and the constant `Void` assignment at `executor.rs:410`; its 21 variants far exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | P10 S5 slimming candidate: reduce to `pub(crate)` and evaluate trimming; during S5, also adjudicate the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| G2  | Duplicate `ConstValue` (Criterion A, J=0.56)                                                         | **True positive**, including inconsistent f32/f64 widths and an active `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Recorded in E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| G3  | String-based type-name dispatch at 11 locations (true Criterion D positives)                         | **True positives with one common root cause**: built-in container names have no single authoritative identification point. List: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table at `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` at `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25` contradicts decision 4 for #300), and `"Clone" \| "Dup"` at `trait_data.rs:187`                                                                                                                                                                                                                                                                                                 | **P6 extended verification item**: these points are on the typecheck / eval / middle side and are outside the parser-data-flow coverage in 03 §5.4; during P6, handle them under the same principle as 03 §5.3 (`NameKind` determined once; match arms no longer compare strings). The copy table has been corrected to seven locations (03 §2.3)                                                                                                                                                                                                                                                                                |
| G4  | Four Criterion D false positives                                                                     | **Legitimate lookup / dispatch tables, not cases that should be converged**: tool-installation guidance at `package/build/requirements.rs:17-25`, build-result display names at `package/vendor/mod.rs:134-139`, REPL command aliases at `repl/mod.rs:241-396` (8 arms; user-interface aliases are legitimate UX), and `parse_runtime_mode` at `util/diagnostic/mod.rs:462-468` (a single boundary point with commented historical aliases)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | When P9 becomes strict, add a `// reason:` exemption to each location; review the exemptions as they appear in the gate report                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| G5  | `ReleasePlan.drops` span-key mismatch (P2 2.4.4 criterion test, no P0 match)                         | **True positive; a contract defect empirically confirmed by D20**: ownership records keys by the span of the last use of an **expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up by the span of the **statement**, so expression-level keys never match—across the full corpus, **168 files / 373 keys** were not consumed, and Drops were silently lost (see the file header of `src/middle/core/tests/release_plan_spans.rs` for per-case evidence)                                                                                                                                                                                                                                                                                                                                                                                                                                                  | **P4/D20** (Span key → PlanId; the behavioral surface covers approximately 168 files and must wait for the C2 criterion and corpus differential). The `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`), and turns green when D20 is implemented                                                                                                                                                                                                                                                                                                                                                |
| G6  | Three IR metadata defects (P2 2.1.2 criterion `verify_loose` corpus run; D38’s prediction confirmed) | **Three true positives, all fixed under 2.1** (corpus differential baseline self-comparison, zero behavioral difference): ① the locals table of method IR is truncated to the parameter count (`ir_gen.rs` originally used `take_cur_locals(param_types.len())`)—the local count is underestimated, and the runtime silently tolerates this through out-of-bounds resizing by `Frame::set_slot` (`frames.rs:103-105`); ② unannotated parameters in the lambda / curry intermediate layer / function path are discarded by `filter_map` (three locations), misaligning the parameter count with the frame layout—aligned with the existing method-path convention by filling `Int(64)` placeholders; ③ the match-result slot depends on the frame’s implicit Void preinitialization (the failure landing point for a failed final-arm guard has no defined path on the CFG)—`generate_match_expr_ir` now explicitly preinitializes Void at entry | Fixed in the same batch as 2.1. **Narrowed assessment scope recorded** (`verify.rs`’s file header is authoritative): temp-slot dominance is not checked (Void preinitialization is frame semantics and `ir_gen` intentionally depends on it); trusted sources for type consistency are narrowed to parameter-slot signatures + constants (`ir_gen` never writes `LocalSlot.ty`; all entries use the `Int(64)` placeholder—the complete assessment scope belongs to the P7 value table 04 §262); `init_locals` is the #368 debugging view, not an allocation upper bound, and out-of-bounds `Local` initialization is not checked |

## H. Giant-Function Inventory (Pre-Release Audit Definition, Effective 2026-10-16)

> Definition (set by `/pre-release-audit` on 2026-10-16): a function span > 150 lines is an
> **initial-screening threshold**, not a command to “report every function”—listing everything would
> turn the inventory into a pile of line counts and bury the new signal in the existing backlog.
> Every report entry must contain three numbers: **host lines / lines inserted this time / lines
> before insertion**. There are two categories: **A. existing giant functions into which branches
> were inserted** (>150 lines and >50 lines inserted this time); **B. large functions newly added
> this time** (almost entirely new and >100 lines). The line numbers below come from audit revision
> `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Giant Functions Into Which Branches Were Inserted

| Function                | Location                                                    | Host Lines | Inserted This Time | Before Insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ------------------ | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1,594      | 358                | 1,236            |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                | 642              |

### B. Large Functions Newly Added This Time

| Function                     | Location                                            | Lines | Newly Added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing giant functions not included in the inventory** (≤ 4 lines inserted this time; recorded
but not acted upon): `infer_expr` (`expressions.rs:2999`, 955 lines), `collect_function_signature`
(`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`, 441 lines),
`generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Approach

- **Category A**: resolve these together with the subsequent decomposition tasks for
  `infer_call_expr` / `generate_call_expr_ir`—these are the two heaviest hosts in the repository,
  and the current named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for `Task`-worklist-style type formatting (its
  180-line host is the newly added function), and its responsibilities differ from those of
  `mono.rs:123 increment_level_string` (174 lines, which rewrites hierarchical names); **they are
  not duplicates and must not be merged**. `consumer_stage_skipped` and `local_count_of` can be
  decomposed independently.

## Key Decisions and Rationale

The authorization is “permission for outright deletion,” but this article recommends **different
dispositions** for several items:

| Category                                                               | Disposition                                      | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ---------------------------------------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                       | B1 (415 lines), B3 (the dispatch chain), B6 (96 lines), B7 (the empty function), C6 (14 lines), E1 (the empty directory)                                                                                                                                                                                                                                                                                                                                                         |
| **Paper design documents**                                             | **Delete or rewrite**                            | After C1 and C2 are deleted, rewrite them to point to the actual implementation; rewrite C3’s boundary table; **the `config.js` cleanup must be performed in sync** (E6)—**action completed (caebf3f)**                                                                                                                                                                                                                                                                          |
| **RFCs whose status does not match their implementation**              | **Change the status**                            | Move C4 (RFC-018) back to `draft` or add `impl_status: 'not-started'`; add `impl_status: 'not-started'` to C5 (RFC-028). **Do not delete them**—the design itself may have value; the problem is inaccurate status marking. **Both C4/C5 actions were completed (444a9771a)**                                                                                                                                                                                                    |
| **Orphan tests with real assertions**                                  | **Revive, do not delete**                        | **1,005 lines / 78 tests** in total: lexer 629 lines / 55 + 311 lines / 16 hidden in live directories (`precedence_inline` / `overload_inline` / `json`) + `package/template/tests/` 65 lines / 7. **The revival cost is a one-line `mod` declaration, and the benefit is restoring these tests to CI**. Deleting them would be a net loss                                                                                                                                       |
| **Zero-call but semantically important `pub` items**                   | **Reduce visibility rather than delete**         | B2 (`TypeSystem`), B4 (`check_type_equivalence`)—move them to `pub(crate)` so the compiler can identify them, or add an implementation. **`is_subtype` in B4 must be retained**. Disposition result: after B2 was narrowed, the compiler reported it as never used and it had no remaining semantic value ⇒ deleted (1d0b767); after B4 was narrowed, it was likewise identified and, because it is semantically important, was retained and explicitly annotated (1d0b767)      |
| **Opcodes / instructions that cannot produce a value**                 | **Add a construction site or delete the opcode** | B8 (`TailCall`), B9 (`Switch`, whose opcode round-trip test is explicitly registered through `WHITELIST=["SWITCH"]`). B10 was completed under D33 on 2026-11-14 (`opcode()` distinguishes the `op` field + dedicated opcode `I64_NOT`; see the commit message for task 3.20.29) and was removed from the backlog. The remaining item requires one of three choices and cannot remain as is; D32/D33/D34 have been adjudicated and will be handled with the `.42` version upgrade |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e (D52)**          | The two genuine losses in Section E + one false positive (`exception_handlers` is a dead field and **was deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                          |
| **Valid code without module identity**                                 | **Transform, do not delete**                     | Convert F1 (`semantic_tokens.rs`) from `include!` to a real `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                     |
| **Items requiring decisions**                                          | **List as open questions**                       | The wasm32 cleanup in F2 was closed on 2026-11-30 with measurements as **not implemented** (the upper bound of 0.42% does not justify adding cfg to 31 call sites; all three previously unverified items have now been filled in; see §6 of “F2 Assessment”); layer-order correction will expose new diagnostics                                                                                                                                                                 |

### Directions Not Adopted

- **Treat everything as “outright deletion,” including orphan tests**—the 1,005 lines of tests with
  real assertions are assets. Their deletion cost is one `mod` declaration, while the benefit is
  restoring coverage in CI. The authorization means “may delete,” not “should delete.”
- **Add gates without changing code**—gates can prevent regressions, but B1’s 415 lines, the
  dispatch chain, and 96 lines of dead ladder code **already exist**; gates would merely freeze them
  in the baseline.
- **Retain the `accepted` status for RFC-018 / RFC-028 and only supplement the
  documentation**—`rfc/index.md:131` defines “accepted” as “entering the implementation stage,” so
  readers would reasonably assume an implementation exists. `TRACKING.md` already has precedent for
  an `impl_status` field (5 RFCs use it), and adding the field costs far less than allowing the
  status to become misleading.

## Implementation Notes

**This article does not require equivalence criteria** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **each item must still be confirmed to
have no references**. In RFC-039’s global stage sequence, S1 corresponds to P1, and S2-S6 correspond
to P10.

| Stage | Content                                                                                                                          | Acceptance                                                                                                                                                                                                                                                                         |
| ----- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphan tests with assertions (**1,005 lines / 78 tests**)                                                                 | The test counts for the lexer / pratt / passes / emitter / template modules increase under `cargo test`; **real defects are expected to be exposed** (the overflow path in `literals.rs`, and previously untested invalid `\x` / `\u` escapes), so time must be reserved for fixes |
| S2    | Delete pure placeholder dead code (B1/B3/B6/B7 together with the 05 cleanup/C6/E1)                                               | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                           |
| S3    | Dispose of paper design documents (C1-C3 + synchronized `config.js` cleanup in E6)                                               | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                                |
| S4    | Correct RFC status (C4/C5/F3—add the “Implementation Status” column to `TRACKING.md`)                                            | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically; **do not edit it manually**)                                                                                                                                                            |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                     | The compiler can identify genuine dead code                                                                                                                                                                                                                                        |
| S6    | Decide and implement items involving opcodes that cannot produce values (B8/B9/F8 pending, under D32/D33/D34; **B10 completed**) | Remove the dead paths for `Switch` / `TailCall`; implement the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated opcode `I64_NOT`; see the commit message for task 3.20.29)                                                   |
| S7    | Convert `include!` (F1) + correct layer order (F4)                                                                               | See `02-stage-contract.md`                                                                                                                                                                                                                                                         |

**S1 must be performed first, and time must be reserved for defect fixes.** Its value is not
“cleanup” but **restoring 1,005 lines / 78 tests that have never run to CI**—until then, every
judgment about test coverage rests on false numbers.

## Known Limitations and Risks

- **S1 will expose real defects.** The four radix scanners in `literals.rs` have four isomorphic
  branches that “continue consuming after an overflow without reporting an error,” the entire
  `scan_leading_dot` function, and the invalid `\x` / `\u` escape paths have never been tested.
  Reviving the tests will probably require code fixes, delaying subsequent refactoring.
- **B9/B10 involve language-behavior decisions.** Whether `Switch` and `UnaryOp::Not` should receive
  construction sites or have their opcodes deleted requires considering whether they are surface
  behavior on which released corpora depend.
- **After C1-C3 are deleted, documentation of cross-file analysis will be temporarily absent** until
  `check/cross-file-analysis.md` is rewritten to point to the actual architecture under
  `src/frontend/module/`.
- **Reachability analysis can discover only “unreachable” code, not “reachable but meaningless”
  code.** Judgments other than Form 2 require item-by-item human analysis, and **this inventory does
  not constitute an exhaustive proof**.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types (B2, B4)
  cannot be discovered automatically by the compiler and must be found through searches.
- **Deleting the half-finished RFC-023 residue** (B1) realizes the decision that “closures have been
  removed from the language”; **correcting status inaccuracies** (C4/C5/F3) restores `TRACKING.md`’s
  reference value.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) for the item-by-item
> decisions (D1–D64). **This article leaves no pending items.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  source decision for the B1 residue
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — the unwired `§4.1` runtime check insertion from B3
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Cache and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — the formal home of C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — the overarching framework
- [Refactoring Equivalence Criteria](07-equivalence-oracle.md) — criterion requirements for the C6
  category
- `src/frontend/core/typecheck/layers/README.md` — the proof layer’s actual call order and the true
  identity of `equivalence` (F4 handled)
- `build.rs:19-55` — an example of this repository’s generation-time gate

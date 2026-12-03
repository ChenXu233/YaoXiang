# Dead Code and Paper-Only Design Cleanup

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). See
> the main RFC-039 text for the four-layer model, acceptance-criteria tiers, and execution phase
> ordering; see the [index for this directory](index.md) for the role of each companion document.

## Scope and Coverage

This document provides an inventory of dead code and paper-only designs in the YaoXiang repository,
the methods used to identify them, item-by-item disposition decisions, and the execution order.
There are four categories of cleanup targets:

| Category                                                                      | Scale                                                                  |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Files that have never participated in compilation                             | 24 files / 2,628 lines (of which 23 are genuine orphans / 1,081 lines) |
| Dead code that is compiled but never called                                   | 1,500+ lines                                                           |
| Design documents describing architecture that never existed                   | Three documents under `docs/src/dev/design/check/`                     |
| Features attached to the default entry point, with zero tests and zero output | `src/repl/`, 1,152 lines                                               |

**The authorized scope is “permission to delete outright”** (decision dated 2026-10-03). However,
this document recommends dispositions **contrary to “delete directly”** for several items—the
rationale is given in [Key Decisions and Rationale](#key-decisions-and-rationale).

This document **does not cover**: module boundaries and dependency direction (see `01-routing.md`),
phase contracts (see `02-stage-contract.md`), or criterion design (see `07-equivalence-oracle.md`).
B3 records that the entire `layers/dispatch.rs` chain was never wired in; its removal is assigned to
S2.

## Current State

### The Three Forms of Technical Debt from Dead Code

**Form 1: Placeholder.** The code exists and appears to be doing something, but does nothing in
practice.

- The entire chain in `src/frontend/core/typecheck/layers/dispatch.rs` (`dispatch` /
  `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`) has **zero calls** in the
  compiler. It is the “runtime check insertion” mechanism designed by `RFC-027 §4.1` and is
  **completely unwired**.
- `check_type_equivalence` in `src/frontend/core/sema/layers/equivalence.rs:391` (the `ProofContext`
  entry point) is called only by three test modules within the crate; **it has been narrowed to
  `pub(crate)` (1d0b767, P10 S5)**. **Note:** `is_subtype` in the same file is used in production by
  `inference/assignment.rs:17`, so **the entire file cannot be deleted**.
- `src/backends/runtime/engine.rs` (1,047 lines) is a pure DAG task scheduler. Its `pub` surface
  consists only of `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` /
  `RuntimeStats` / `RuntimeError` / `LocalRuntime`. It is **not a second execution backend**—the
  `Executor` trait in `backends/mod.rs:356` currently has only one implementor (the interpreter).
  This point needs clarification because the directory name is potentially misleading.

**Form 2: Residue.** An upstream decision has already been made, but removal was only half
completed.

- `src/middle/passes/mono/instance.rs:416-830` (**415 lines**) retains six types: `FunctionInstance`
  (416), `GenericClosureId` (562), `ClosureId` (628), `ClosureInstance` (724),
  `ClosureSpecializationKey` (760), and `CaptureVariable`. **Clear provenance:** When `RFC-023`
  deprecated the “closure capture model,” it declared that “**roughly 850 lines of code would be
  removed along with the closure model**.” These 415 lines are the surviving remnants of those 850
  lines—**removal was only half completed**. **Verification:** A whole-repository word-boundary
  search for these six types produces **zero hits outside `instance.rs`** (including tests). The
  `pub use passes::mono::instance::*;` in `middle/mod.rs:40` is merely a glob re-export and does not
  constitute consumption.

**Form 3: False Coverage.** This is the most dangerous form—**it makes the repository appear more
reliable than it actually is**.

`src/frontend/core/lexer/mod.rs` has only five `pub mod` declarations (`literals` / `state` /
`symbols` / `tokenizer` / `tokens`) plus one
`#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;` (`:104-106`). **No location declares
`mod tests;`**, so the entire 13-file, 686-line `lexer/tests/` subtree **has never participated in
compilation**.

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

(`fstring.rs` is indeed compiled at 90 lines / 11 tests, but through the `#[path]` bypass rather
than `mod tests;`; `mod.rs` is a 38-line declaration file with no assertions.)

**Only one file and 12 tests are actually running in the lexical layer, and all of them test only
the raw-brace protocol of f-strings.**

The danger of this class of problem lies in the fact that `cargo test` does not fail—tests that
never ran cannot fail—and CI has no test-count baseline or wiring check.

### Paper-Only Designs

The three documents under `docs/src/dev/design/check/` describe an architecture that **never
existed**. This is not a case of “the design is complete but unimplemented”; **the documents
describe a different system that never existed**, and present “a possible future design” as “a
defect in an implemented system.”

## Method and Confidence Statement

### Reachability Analysis Method

Starting from the two crate roots, `src/lib.rs` and `src/main.rs`, this method parses the `mod` /
`pub mod` / `#[path]` declarations in all 509 `.rs` files, builds a module graph, and performs BFS
reachability analysis. `include!` targets are adjudicated separately and are not counted as
reachable.

**This method has known false-positive patterns, two of which were actually triggered while writing
this document:**

1. `Split-Path` returns `\` on Windows, which does not match forward-slash keys → this briefly
   produced a false report of 499 orphans.
2. **The submodule directory of a non-`mod.rs` file is `its own name/`, not
   `the parent directory/`** → `mod tests` in `orchestrator.rs` was resolved to
   `src/frontend/module/tests/`, nearly classifying 753 lines of live tests as dead code.

Therefore, **every conclusion was confirmed through both “actually reading the file + actually
searching for references.”** Items that failed secondary confirmation were not included in this
document.

### Line-Count Metric

All line counts in this document were measured with `(Get-Content).Count`. **Note that
`Measure-Object -Line` skips blank lines and systematically undercounts by about 5%** (for example,
`manifesto.md` is reported as 658 lines with `-Line`, versus an actual count of 893). An earlier
round of analysis in this repository produced an overly low total because of this metric; the total
has been corrected here.### Known Limitations

- **Reachability analysis can only discover “unreachable” code; it cannot discover code that is
  “reachable but meaningless.”** Forms beyond Form 2 require item-by-item manual judgment.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types must be
  found through searches; this method does not cover them.
- This document does not involve running the compiler, so all “has never run” conclusions are static
  determinations.

## A. Files That Have Never Participated in Compilation

**Total: 24 files / 2,628 lines.** Of these, `semantic_tokens.rs` belongs to Form 4 (see Section F),
while the remaining **23 files / 1,081 lines are genuine orphans**.

| Path                                                          | Scale                   | Contents                                                                      | Basis for Classification                                                                                                                                                                                   |
| ------------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entire `src/frontend/core/lexer/tests/` subtree, 13 files     | 686 lines               | 7 empty shells (19 lines) + `mod.rs` 38 lines + **629 lines / 55 real tests** | `lexer/mod.rs:4-8` declares only five `pub mod` declarations; the only test declaration at `:104-106` is a `#[path]` to `tests/fstring.rs`. A repository-wide `grep 'mod tests'` matches only `mod.rs:105` |
| `src/frontend/pipeline/tests/`, 3 files                       | 14 lines                | All placeholder documentation comments, 0 assertions                          | The entire 740-line `src/frontend/pipeline.rs` contains no `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` declaration (`Select-String` returns zero matches)                                               |
| `src/package/template/tests/`, 3 files                        | 65 lines                | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 `#[test]` functions**           | The 7-line `src/package/template/mod.rs` declares only `mod gitignore; mod main_yx;`, with no `mod tests;`                                                                                                 |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs`   | 95 lines / **6 tests**  | Hidden inside a **live** directory                                            | `pratt/tests/mod.rs` declares only `led` / `nud` / `precedence`                                                                                                                                            |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 lines / **7 tests** | Same as above                                                                 | `passes/tests/mod.rs` declares only `dead_code` / `overload`                                                                                                                                               |
| `src/util/diagnostic/emitter/tests/json.rs`                   | 46 lines / **3 tests**  | Same as above                                                                 | `emitter/tests/mod.rs` declares only `ansi` / `text`                                                                                                                                                       |

**The final three entries total 16 tests / 311 lines of code that have never run.** They are hidden
inside active directories, and their `mod.rs` files appear complete, making them more deceptive than
an entirely orphaned directory.

Two other files under `lexer/tests/` also fall into the “declared but omission” form, but are
already included in the 629 lines in the first row and **are not counted again**: `lexer_mod.rs` (89
lines / 5 tests; `lexer/tests/mod.rs` declares 11 `mod` declarations but no `mod lexer_mod;`) and
`symbols.rs` (70 lines / 3 tests, likewise).

**Total real tests that have never run: 1,005 lines / 78 tests**: lexer 629/55 + pratt / passes /
emitter 311/16 + package/template 65/7.

**Pay particular attention to `precedence_inline.rs`**: it tests the `Precedence` enum +
`PrecedenceContext` in `precedence.rs`, which have **zero production use** (96 lines of dead code).
Even if the test were wired in, it would still be testing a dead path.

Another item hidden among the 23 orphans is `src/frontend/core/typecheck/tests/semantic_db.rs` (5
lines, 0 tests): `typecheck/tests/mod.rs` declares 23 test modules but omits this one—the file
consists of a single `use` statement and is pure residue. It should be deleted or given assertions
when S1 revives the wiring.

## B. Dead Code That Is Compiled but Never Called

| #   | Location                                                                                              | Scale               | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --- | ----------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| B1  | `src/middle/passes/mono/instance.rs:416-830`                                                          | 415 lines / 6 types | **Deleted (8571889e0, P10 S2)**: A whole-repository word-boundary search yields zero hits outside `instance.rs` (including tests). RFC-023 called for the removal of roughly 850 lines, but only half were removed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| B2  | `src/frontend/core/sema/inference/types.rs` (previously `typecheck/inference/types.rs`)               | 36 lines            | `TypeSystem` + **three** associated functions (`infer_element_type` / `make_list_type` / `is_iterable`; the original description of “four pure functions” was inaccurate). The only reference chain is `pub mod types;` and `pub use types::TypeSystem;` in `inference/mod.rs` (both are re-exports), with zero call sites repository-wide. **Deleted (1d0b767, P10 S5)**; the two declaration lines were removed as well                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| B3  | Entire `src/frontend/core/typecheck/layers/dispatch.rs` chain                                         | —                   | **Deleted (e4cc99045, before P10 S2)**: `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` had zero calls. Runtime check insertion from RFC-027 §4.1 was never wired. Note that it was declared in `layers/mod.rs:6`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| B4  | `src/frontend/core/sema/layers/equivalence.rs:391` (previously `typecheck/layers/equivalence.rs:216`) | —                   | `check_type_equivalence` is called only by tests. **Narrowed to `pub(crate)` and annotated with `#[allow(dead_code)]` as a “compatibility entry point with no current production caller” (1d0b767, P10 S5)**; **`is_subtype` in the same file must be retained** (used in production by `inference/assignment.rs:17`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| B5  | `src/frontend/core/typecheck/layers/termination.rs:959`                                               | Strategy 2          | Self-described as a “framework placeholder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| B6  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                      | 96 lines            | **Eliminated (`3e216b443` deleted the enum; `precedence_inline` was wired in by `0865d690d`, and `pratt/tests/mod.rs` now declares that module)**: `Precedence` enum + `PrecedenceContext`. **Its only external consumer was `pratt/tests/precedence_inline.rs` (95 lines / 6 tests)—but that test file was itself never compiled** (`pratt/tests/mod.rs` declared only `led`/`nud`/`precedence`). Therefore, **both must be removed together**: removing only the tests would leave 96 lines of dead code, while removing only the enum would cause the tests to fail to compile                                                                                                                                                                                                                                                                                                                                                                      |
| B7  | `src/frontend/core/parser/statements/declarations.rs:82`, `:120-122`, `:145-167`                      | About 120 lines     | `is_old_function_syntax` is called at `:719`, and `skip_old_function_syntax` is called at `:725`—**they are active legacy-syntax rejection gates, not unreferenced dead code**. The body of `skip_old_function_syntax` (`:120-122`) contains only the comment `// legacy syntax has been removed`, but **the function consumes no tokens when called**—this is an independent behavioral issue (whether the rejection path correctly advances the parser position), not dead code. **The disposition is to review the behavior together with 05-frontend-paradigm.md (decision D27: naturally removed with the grammar migration), rather than delete it directly as dead code**                                                                                                                                                                                                                                                                       |
| B8  | `Instruction::TailCall` (`src/middle/core/ir.rs`)                                                     | —                   | **Deleted (6753bbe, P10 S6.1)**. The only repository-wide references were match arms, with no construction sites. The “no generation site (dead path)” comment in `bytecode.rs:2156` is **accurate** (the encoding branches in `translator.rs:530`/`1109` exist but are unreachable)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| B9  | `Switch` opcode                                                                                       | —                   | **Completed (7e.1 `92b3229` reclaimed the opcode value and removed the variant)**. `backends/common/opcode.rs` defined it, with a variant, `opcode()`/`size()` arms, and a decoding arm, **but there were zero construction sites repository-wide**. The interpreter has an active implementation at `ops/control.rs:90`. **It was explicitly registered as a known dead path by tests**: `WHITELIST: &[&str] = &["SWITCH"]` in `tests/bytecode.rs:1035-1040` (the test fails if the difference is non-empty)                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| B10 | `UnaryOp::Not` (bytecode unary logical negation)                                                      | —                   | **Fixed (WBS 3.20.29, 2026-11-14, issue #562 closed)**. The original defect was that `opcode()` encoding ignored the `op` field (`Not` and `Neg` both emitted `I64_NEG`), and the decoder only constructed `Neg`—the encoding/decoding round trip rewrote logical negation as negation (`.42` direct execution changed `!x` into `-x`; the interpreter’s in-memory Neg-on-Bool compensation arm happened to produce the correct answer, so the defect was an encoding-fidelity issue rather than an incorrect current result). The fix added a dedicated instruction code `I64_NOT` (0x2C): `opcode()` now branches on the `op` field + the decoder restores `Not` in a new arm + the translator’s `Not` arm emits it + `opcode_name` records it; the executor’s existing `Not` execution arm is naturally connected; the old `.42` behavior for decoding `I64_NEG` remains unchanged. See the commit message for task 3.20.29 for the criterion chain |
| B11 | Four `#[allow(dead_code)]` occurrences                                                                | —                   | `ownership.rs:36` `ParamOwnership` / `emitter/text.rs:237` `hint_prefix` (these two are genuine dead code); `proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown` (a conservative exemption for an extern binding, **reasonably retained**); `std/tests/stdlib_docs.rs:250` `docs_path_for` (test helper)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef`                                                 | —                   | **Zero production construction sites** (the only construction site is a test manually creating the node at `parser/tests/ast.rs:828`), but it has **12 production consumers + 2 exhaustive-match arms** (see the complete list in 03-type-unification.md §2.6): `spawn/placement.rs:122`, `spawn/analysis.rs:912`, `formatter/handlers/expr.rs:43`, `frontend/module/orchestrator.rs:1492`, `ir_gen.rs:4325/5097`, `checker.rs:1642`, `semantic_tokens.rs:1416`, `inference/expressions.rs:3374`, `inference/existential.rs:55`, `passes/dead_code.rs:305`, `layers/ownership.rs:1207`, and `layers/termination.rs:752`; additionally, `ast.rs:1026` `Expr::span()` and `pratt/mod.rs:47` `expr_end_line`. Actual function definitions use `Expr::Lambda`(`nud.rs:425-429`) + `StmtKind::Assign`(`declarations.rs:462-479`). Removal is assigned to P6 (the 16-item change list in 03 §5.5)                                                            |
| B13 | `Instruction::Cast` / `Instruction::TypeTest` (`src/middle/core/ir.rs`)                               | —                   | The only repository-wide references are consumer arms, with **no construction sites** (the same pattern as B8), and their payloads are discarded downstream—`translate_cast` cannot obtain `target_type`, and the `TypeTest` arm emits `vec![0, 0, 0]` as a no-op operand placeholder. **WBS 6.6.11 deleted them** (both variants + all `normalize`/`verify`/`mono`/`translator` consumer arms + the `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast` functions that consequently lost their only caller); grep over 216 IR snapshots finds zero matches for this form. **Removal does not affect syntactic `as` support**, but makes the existing gap that “`as` semantics are not implemented” more visible ⇒ the gap and its evidence chain are recorded in the commit message for task 6.6.11; see the SPEC annotation in `docs/src/reference/language-spec/syntax.md` §2.6                                      |

## C. Paper-Only Designs

| #   | Object                                                                          | Scale                                       | Facts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | `docs/src/dev/design/check/incremental-checking.md`                             | 53 lines                                    | **Deleted (caebf3f, P10 S3)**: The described `CheckSession` (including the Rust code draft at `:31-42`), `ModuleDependencyGraph`, `affected_modules`, `ModuleCache`, and `HotReloader` have **zero repository-wide matches**. The “known limitations” at `:46-47` admit that `check_incremental` still calls `check_files_with_diagnostics` (the full path); `:46` also cites the busy-wait debounce in `command.rs`—but **`command.rs` contains neither `Instant` nor `recv_timeout`** (the only repository-wide occurrence of `recv_timeout` is in `backends/runtime/tests/facade.rs`)             |
| C2  | `docs/src/dev/design/check/cross-file-analysis.md`                              | 43 lines                                    | **Deleted (caebf3f)**: `:37` claims that placeholder implementations under `traits/` (coherence / impl_check / object_safety / resolution) are incomplete—but **the `traits/` directory does not exist** (`Test-Path` = False), and all of these identifiers have zero repository-wide matches. `:38` claims that `check_single_module` creates a separate Compiler for each file—**that function does not exist**; it appears only in a comment at `util/diagnostic/tests/mod_tests.rs:248`                                                                                                         |
| C3  | `docs/src/dev/design/check/index.md`                                            | 29 lines                                    | **Rewritten (caebf3f)**: Rewritten around the 12-phase table and actual entry points, correcting the two hard errors that said it “only does the first two steps” and “watches incrementally”. Original evidence: `:14` claimed that “watch mode rechecks only affected files”, while `:27` claimed that “check only does the first two steps”. In reality: `check_project` also performs vendor consistency checks, project-role classification, dead-code analysis, and W1006; the `Check` subcommand of `main.rs` **has no `--watch` flag** (all `#[arg]` declarations were checked individually) |
| C4  | `RFC-018` LLVM AOT                                                              | 1,037 lines of design / **0 lines of code** | **Landed (444a9771a, P10 S4)**: Moved back to `draft/` under D46, with `index.md` and all repository links synchronized. Original evidence: the AOT matches in `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` were **all comments**. `Cargo.toml` has no cranelift / llvm / inkwell. `:861-876` retains an implementation checklist with every item marked `- [ ]`, but the status was `accepted`                                                                                                                                                                    |
| C5  | `RFC-028` JIT                                                                   | 419 lines of design / **0 lines of code**   | **Landed (444a9771a)**: Added `impl_status: 'not-started'`; `TRACKING.md` now shows “Not Started”. Original evidence: `:99-126` in `028-jit-compiler.md` requires six files under `src/backends/jit/` plus `middle/passes/ir_normalize.rs`, **none of which exist**. The status was `draft` (which is more accurate)                                                                                                                                                                                                                                                                                 |
| C6  | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 3 lines each                                | **Deleted (22927b127, P10 S2)**: **Physical-evidence level evidence**: The filenames correspond precisely to the `ModuleCache` and incremental scheduler from the C1 design. **Someone created test skeletons based on the design, found that the pipeline had no corresponding implementation, and set them aside**                                                                                                                                                                                                                                                                                 |
| C7  | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md`        | —                                           | `//! §6.1: CheckSession incremental checking` in `util/diagnostic/tests/mod.rs:4`, and the `§4.4` / `§5.2` references in `mod_tests.rs:4`, point to this **gitignored planning document** (`.gitignore` includes `superpowers/`). These § references are **archaeological references to an obsolete API**                                                                                                                                                                                                                                                                                            |

### The Actual Location of Cross-File Analysis

The cross-file analysis capabilities described in C1–C3 **do genuinely exist**, but under entirely
different paths:

| Component           | Location                              | Lines           |
| ------------------- | ------------------------------------- | --------------- |
| Module registry     | `src/frontend/module/registry.rs`     | 439             |
| Resolver            | `src/frontend/module/resolver.rs`     | 195             |
| Role classification | `src/frontend/module/roles.rs`        | 388             |
| Consistency checks  | `src/frontend/module/consistency.rs`  | 206             |
| Orchestration       | `src/frontend/module/orchestrator.rs` | 1,528           |
| **Total**           |                                       | **About 2,670** |

Therefore, the disposition for C1–C3 **is not to remove the capability, but to remove misleading
documentation** and rewrite the boundary table in `check/index.md` to point to the actual
architecture under `src/frontend/module/`.

### Clarifying the Disposition of RFC-019

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` **is already under `deprecated/`**, and the
residual audit found it **clean** (`homoicon` has zero repository-wide matches; the end of the
document contains the honest conclusion that, if the work is restarted in the future, it should
begin with proofs/prototype experiments rather than from the RFC). **It requires no additional
disposition**—it is included in the authorized inventory, but the audit confirmed that it is already
in its terminal state.

## D. Feature-Level Dead Code: REPL

`src/repl/` contains 4 files / **1,152 lines**, with **zero `#[cfg(test)]` and zero `#[test]`**.
Meanwhile, `src/main.rs:440` uses `args.command.unwrap_or(Commands::Repl)`—**running `yaoxiang`
without arguments directly enters the REPL**.

| #   | Fact                                         | Evidence                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **`EvalResult::Value` is never constructed** | It appears only twice throughout `src/repl/`: the definition at `eval.rs:23` and the **match arm** at `mod.rs:180`. Therefore, `Repl::format_value` (`mod.rs:493-502`) is dead code; **the REPL never echoes evaluation results**                                                                                                                                                                                   |
| D2  | **No cross-turn state**                      | `extract_definitions` (`eval.rs:345-377`) calls only `define_variable` (which stores a **type string**) and never calls `define_var` (which stores a `RuntimeValue`); `wrap_code` also does not inject historical definitions. The `VariableInfo::Value` branch (`eval.rs:23`) is unreachable. `REPLContext.variables` exists solely for completion and does not participate in evaluation                          |
| D3  | **Wrapper syntax is probably obsolete**      | `eval.rs:314`/`316` produce `main() -> () = () => { code }` (the old-style `name() -> Ret` function declaration header), whereas the current canonical form is `main: () -> Void = { }` (`tests/yaoxiang/00-smoke/hello.yx:12`; the specification table in RFC-007:94 consistently uses `name: (a: Type) -> Ret`). **This was not tested by running the compiler; if true, every REPL evaluation fails to compile** |
| D4  | `:debug` is a stub                           | `mod.rs:454-466` prints two lines and returns; breakpoints are stored (`mod.rs:319`) but **the interpreter never queries them**                                                                                                                                                                                                                                                                                     |
| D5  | `:history` is a stub                         | `mod.rs:387` prints "not yet implemented"                                                                                                                                                                                                                                                                                                                                                                           |
| D6  | Duplicates `lib.rs`                          | `eval_code` in `lib.rs:85` and `wrap_code` in `repl/eval.rs` are **two independent implementations of “automatically wrap as main”**, and their wrapper forms differ                                                                                                                                                                                                                                                |

## E. Local Cleanup Items

| #   | Location                                                                                                | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| E1  | `undefined/temp/33-calib/`                                                                              | **No longer exists (the current tree has no such directory)**: A root-level empty directory tree. It is almost certain that some code concatenated the string `"undefined"` into a path. **Delete directly**                                                                                                                                                                                                                                                                                                                                                                                                                   |
| E2  | `src/lib.rs:568`, `:582` (now `:639` / `:654`)                                                          | **Changed to degraded output (2a744c14e, P10 S2)**: `dump_type_detail` / `dump_const_detail` each have a `_ => todo!()` panic path. `ConstValue::LibraryRef \| ExternRef` are FFI-related, so the panic paths are predictable. They should be changed to meaningful degraded output                                                                                                                                                                                                                                                                                                                                            |
| E3  | `src/frontend/module/consistency.rs:71-135` vs `:142-199`                                               | `check_vendor_lock_consistency` and `check_workspace_consistency` are **approximately 60 near-duplicate lines**, differing only in their dependency source and path-dependency skip. **Merge them**                                                                                                                                                                                                                                                                                                                                                                                                                            |
| E4  | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167`                  | Legacy-function-syntax detection and rejection, approximately 120 lines. The body of `skip_old_function_syntax`(`:120-122`) contains only one comment. **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                        |
| E5  | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133`                                        | 96 lines of dead code (see B6). **Delete together with 05-frontend-paradigm.md**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| E6  | `docs/src/.vitepress/config.js:259-268`                                                                 | The “Tool Design” sidebar explicitly listed `check/diagnostic-system`, `check/cross-file-analysis`, and `check/incremental-checking`. **If the C1–C3 documents are deleted, this location must be cleaned up in sync**, or the documentation site will contain 404 links. **Cleaned up (caebf3f)**: The actual behavior at `:413-414` now leaves only `check command` and `Diagnostic System` in the sidebar                                                                                                                                                                                                                   |
| E7  | Duplicate `ConstValue`: `src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | Five variants have the same names (`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`), but **`Float` has inconsistent width (f32 × f64)**; there is no `From` / `TryFrom`, and hand-written conversions are scattered across call sites (`const_eval.rs` / `ir_gen.rs`). `kind()` in `const_data.rs:44` has an active `todo!()` for `LibraryRef` / `ExternRef`. **Disposition: merge into one definition + add explicit conversions + change `todo!()` to degraded output; assign to P10 (local cleanup category E)**. Registered with the P0 gate on 2026-10-06 (Criterion A, J=0.56)                                     |
| E8  | Duplicate downstream mappings from `Literal` (Prohibition 3 A)                                          | At least three identical arms for `Literal → MonoType` (`inference/expressions.rs`, `checker.rs`, and `inference/patterns.rs`, such as `Literal::Int(_) => MonoType::Int(64)`); `Literal → ir::ConstValue` (19 hand-written occurrences in `ir_gen.rs`) and `Literal → const_data::ConstValue` (4 hand-written occurrences in `const_eval.rs`), with no shared conversion point. **Disposition: move the three typecheck-side occurrences to a shared layer and assign them to P6; consolidate the `ir_gen` / `const_eval` side together with the E7 `ConstValue` merge under P10.** Registered with the P0 gate on 2026-10-06 |

### Data Loss: Two Locations, Not Three

The original `impl From<BytecodeFile>` (now `src/middle/bytecode/mod.rs`) had three hard-coded
discards. The 7e re-review found two genuine losses and one false positive:

| Line (Old) | Discarded Content                | Re-Review Conclusion                                                                                                                                                                              |
| ---------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `2312`     | `upcode_count: 0`                | **Genuine loss**: Persisted with v5 (7e.1)                                                                                                                                                        |
| `2315`     | `exception_handlers: Vec::new()` | **False positive**: The field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030/036) ⇒ it is a dead field and is not persisted; **deleted (6753bbe, P10 S6.1)** |
| `2341`     | `globals: Vec::new()`            | **Genuine loss**: Persisted with v5 (7e.3), with the carrier unified as `MonoType` (7e.4)                                                                                                         |

Criterion: an empty table with no producer is not lost data; it is a dead path (the same criterion
as D32). The `.42` `VERSION` was raised from 4 to 5 in one change covering both genuine losses
(decision D52). This section is listed only to prevent them from being mistakenly cleaned up as
“dead code.”

## F. Do Not Delete, but Mark or Decide

| #   | Object                                                                                                                                                                                                                                                                                         | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | `src/frontend/core/typecheck/checker/semantic_tokens.rs` (**handled in P5 5.1**: then 1,547 lines, now 1,553 lines and a genuine `mod`)                                                                                                                                                        | **Not dead code.** At the time, it was spliced into the end of `checker.rs` through `include!` (the repository’s only `include!`), and the file **was not declared as any module** (`grep 'mod semantic_tokens'` returns zero repository-wide matches). Its first line was directly `impl TypeChecker {`, with no `use` header of its own, and it was the only file under the `checker/` directory. Consequences: it had no module identity, visibility isolation was ineffective, rust-analyzer navigation and symbol search were broken, and the toolchain treated it as part of `checker.rs`. At the time, the real `checker` module was 5,618 + 1,547 ≈ 7,165 lines (now `checker.rs` is 4,167 lines + three `checker/` submodules of 1,553/1,107/470 lines). **Change it to a genuine `mod`** (completed on 2026-10-26 by [09](09-execution-wbs.md) §P5 5.1; the B1 inventory under `check-boundary` is now clear), rather than deleting it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| F2  | wasm attributes (both positive and negative forms on the same line are counted): the current tree has `wasm32` literals in **29** files under `src/`, with **22** containing actual attributes and **7** mentioning it only; `orchestrator.rs` has **10** attributes (4 positive + 6 negative) | **Not dead code.** The wasm target is carried by an **independent shim crate**: `wasm/Cargo.toml:10-11` specifies `crate-type = ["cdylib"]`, `:18` specifies `wasm-bindgen = "0.2"`, and `:17` depends on the main crate; the root `Cargo.toml:3` has `exclude = ["wasm", ...]`, precisely because it is an independent crate. Looking only at `crate-type = ["rlib"]` in root `Cargo.toml:31` would misclassify these branches as defensive dead code—**that inference is invalid**. The wasm build in CI is defined in `.github/workflows/_build-wasm.yml:30` (`targets: wasm32-unknown-unknown`) + `:77` (`cd wasm && wasm-pack build --target web`), with callers at `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`. **These branches are load-bearing**: they determine which main-crate APIs `wasm/src/lib.rs` (now **152** lines) can call under the wasm target (`src/lib.rs:151` / `:170` / `:187` gate off `run_file` / `run_project` / `build_bytecode` as a whole). **Cleanup scope has been determined**: four wasm arms are unreachable at runtime in the playground scenario but load-bearing at compile time (their call sites are not gated); six `not(wasm32)` arms are load-bearing for the native three-stage table ⇒ **there are no directly deletable low-risk items**—item-by-item decisions and evidence appear in “F2 Assessment” below (decision D35: delete unreachable items and retain reachable ones; assign to P10) |
| F3  | Column structure of `docs/src/rfc/TRACKING.md`                                                                                                                                                                                                                                                 | **Landed (444a9771a)**: `TRACKING.md` gained an “Implementation Status” column, generated by `check_tracking.py` from frontmatter’s `impl_status` (five-value vocabulary, default `--`, unknown values shown verbatim with a WARNING). Original evidence: There was only a “Status” column (document status), and **no “Implementation Status” column**—it **could not express** the error where “an RFC is marked complete but has no code.” Only 5 of 52 RFCs had an `impl_status` field (`027` in-progress, `017`/`014`/`014b` complete, `review/027a` partial). **All 26 accepted RFCs omitted implementation status**, including 009, 009a, 013, 018, and 038                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F4  | `src/frontend/core/typecheck/layers/README.md`                                                                                                                                                                                                                                                 | **Handled (4.4.1)**: The README now describes the actual call sequence of `checker.rs::check_module_impl` (refinement walk → `predicate` → `termination` → `ownership` → type-constraint solving); parenthetical line numbers are taken from the current tree, and function names/call sites are used as location anchors. It no longer states that “lower layers do not run if an upper layer fails” (there is actually no short-circuit); `equivalence` is described according to its true identity as a “shared type-comparison utility + proof entry point used only by tests.” This entry now serves only as a record of a handled item and no longer points to the old line ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| F5  | `docs/src/rfc/index.md`                                                                                                                                                                                                                                                                        | `:79` places RFC-026a in the “Accepted RFCs” table, but its status column says “RFCs Under Review”; the “RFCs Under Review” section at `:48-49` lists only 032 and 027a, omitting 026a. This is inconsistent with the three review entries in `TRACKING.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| F6  | `tools/cargo-dist/` (`dist.exe`, 21,108,736 bytes) and `benches/shootout/out/` (8 binaries)                                                                                                                                                                                                    | **Neither is tracked by Git** (`git ls-files` returns nothing), and both are excluded by `.gitignore`. **Not a problem**; recorded only to prevent later audits from mistakenly classifying them as “committed binaries”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| F7  | `tools/code-tables/src/lib.rs:66-78`                                                                                                                                                                                                                                                           | **Landed (a2e570c, P10 S6.2)**. `extract_code_from_entry_line` is a **line-start prefix matcher** (`trim_start().strip_prefix("(")` takes it to the next quote), and depends on the `("E1001", ...)` tuple syntax; **it is not a parser**. Its architecture (`parse` + `validate` + build.rs gate + `--fix` remediation) is worth reusing for the opcode table, but **the extractor must be rewritten for the opcode form (approximately 30 lines)**. Assigned to follow-up work in 06-cleanup-inventory.md or to an independent RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| F8  | Gate gap in `src/backends/common/opcode.rs`                                                                                                                                                                                                                                                    | **Landed (a2e570c, P10 S6.2)**. There are 80 constants, no duplicates, and a range of `0x00..0xE2` (span 227, **144 gaps**). The same opcode facts were once expressed in **five places** (converged to a single `OPCODE_INFO` table on 2026-11-28): `BytecodeInstr::opcode()`(`bytecode.rs:558-646`)/ `size()`(`649-803`)/ `opcode::opcode_name()`(`opcode.rs:120-206`)/ decoding match(`bytecode.rs:978-2302`)/ 48 `translate_*` functions(`translator.rs:676-1577`). **The compiler enforces only two of these locations** (the dispatch table in `backends/.../executor/debug.rs:194` + the exhaustive matches in each `ops/*.rs` family of functions); missing one occurrence in `opcode()` / `size()` / a decoding arm / an encoder **only crashes when a `.42` artifact is run**. The comments in the `size()` table (`649-803`) state that its content differs from the actual encoding (`bytecode.rs:2181-2182`), and **there is no systematic differential test** (80 full-coverage differential tests have now been added). Operator semantics also use a third parallel enumeration here (`BinaryOp`/`UnaryOp`/`CompareOp`, `bytecode.rs:70/97/106`, with another naming scheme for `Rem`/`Xor`/`Sar`), to be consolidated together with opcode-generation-time gating. The target location for the vocabulary is `middle/bytecode/opcode.rs` (following the bytecode-domain merge migration, eliminating the L3→L4 reverse dependency; see 01)           |

### F2 Assessment: Reachability of wasm Attributes in `orchestrator.rs` (Assessment dated 2026-10-18; No Cleanup)

**Assessment surface** = wasm production build (the shim crate built by `wasm-pack`; see the F2
row); **assessment revision** `b5e68b3c9`. This section records the assessment conclusion only and
makes no cleanup commitment (cleanup belongs to P10 / D35).

#### I. Counting Metric (Retaken from the Current Tree)

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- The current `orchestrator.rs` has **10 wasm attributes** = 4 positive (`target_arch = "wasm32"`) +
  6 negative (`not(...)`).
- Metric = **the `#[cfg(...)]` attribute text on the same line**, counting both positive and
  negative forms (this is also the metric used by 02’s “12”); runtime macros of the form `cfg!(...)`
  are not counted—a repository-wide `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` returns
  zero matches.
- “12” is not an error; it is **a fact from an old revision**: `544695ea9` (when the RFC-039 design
  document was first committed) had 5 positive + 7 negative = 12:

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- The difference comes from **a pair of attributes being migrated as a pair**: `6ec330d22` (WBS
  4.2.2; `check_project` was reduced to a `Program` constructor, and the commit removed a net 252
  lines from `orchestrator.rs`) moved `role_context`, together with its `not(wasm32)` implementation
  and `wasm32` stub, **to** `src/driver/helpers.rs:360/394`—reducing `orchestrator.rs` from 12 to 10
  without eliminating the mechanism itself.
- Revision-by-revision re-review (actually executed for this assessment; excerpts below, with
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

#### II. The Three-Question Criterion (Separating Load-Bearing Arms from Dead Code)

1. **Compile-time existence**—does the arm participate in compilation under the target in question;
2. **Runtime reachability**—does a call chain from the playground entry point exist under that
   target;
3. **Cost of deletion**—would deleting it break compilation for that target (are the call sites
   equally gated)?

#### III. Assessment Starting Point (Playground Entry Point and Phase Table)

- Entry points: `wasm/src/lib.rs` (now 152 lines) `run_code:122` / `test_compile:71` →
  `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`; `test_compiler:26` →
  `Compiler::new()` (`src/frontend/compiler.rs:45`, which constructs only a `Pipeline` and does not
  reach the orchestrator); `test_smt:36` → `default_solver()`.
- **`WasmPlayground` follows `SINGLE_FILE_STAGES`** (`src/driver/program.rs:51-58`;
  `SingleFile | WasmPlayground` appears in the same table at `:135`): Parsing / Typecheck /
  DeadCodeAnalysis / ProofExecution / IrGeneration / Monomorphization—**excluding**
  VendorConsistency / Discovery / Registry / RoleClassification / GlobalSlotAlloc / Linking.

#### IV. Item-by-Item Assessment (10 Attributes in the Current Tree)

| #   | Location (`orchestrator.rs`) | Gated Object                                                        | Compiled in wasm Build                      | Runtime-Reachable in Playground                                                                                                                                                                       | Cost of Deletion (Are Call Sites Gated?)                                                   |
| --- | ---------------------------- | ------------------------------------------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| 1   | `:271` positive              | wasm arm of `ensure_vendor_consistency` (`:267`) (`Ok(None)`)       | Yes                                         | **No**: Its only call site, `src/driver/arms.rs:1195` (the VendorConsistency arm), is not in the playground phase table                                                                               | High: `arms.rs:1195` is not gated; deleting only the arm ⇒ wasm compilation fails          |
| 2   | `:418` positive              | wasm arm of `discover_with_used` (`:400`) (empties `lock_versions`) | Yes                                         | **No**: Call sites are `arms.rs:1221` (the Discovery arm) and `src/driver/helpers.rs:686` (the Check-form reference pool, `collect_package_refs`, called only from the Check branch at `arms.rs:521`) | High: Same as above                                                                        |
| 3   | `:655` positive              | wasm stub for `member_context` (`:656-659`)                         | Yes                                         | **No**: Its only call site is `:404` (inside the function from #2)                                                                                                                                    | High: `:404` is not gated                                                                  |
| 4   | `:753` positive              | wasm stub for `dep_import_surface` (`:754-756`)                     | Yes                                         | **No**: Call sites are `:671` (`resolve_in_package_root`) and `:813` (`resolve_in_vendor_with_lock`), rooted in `resolve_module_path` at `:468` (inside the BFS of `discover_with_used`)              | High: Same as above                                                                        |
| 5   | `:41` negative               | `use crate::package::manifest::PackageManifest;`                    | No (does not participate in the wasm build) | Not applicable                                                                                                                                                                                        | Load-bearing natively: used at `:678` / `:747`                                             |
| 6   | `:276` negative              | native arm of `ensure_vendor_consistency`                           | No                                          | Not applicable                                                                                                                                                                                        | Load-bearing natively: VendorConsistency appears in three tables at `program.rs:61/98/113` |
| 7   | `:413` negative              | native arm of `discover_with_used` (lock reading)                   | No                                          | Not applicable                                                                                                                                                                                        | Load-bearing natively: Discovery appears at `program.rs:62/99/114`                         |
| 8   | `:607` negative              | native `member_context` (workspace resolution)                      | No                                          | Not applicable                                                                                                                                                                                        | Load-bearing natively: call site `:404`                                                    |
| 9   | `:677` negative              | manifest-name reading in `resolve_in_package_root`                  | No                                          | Not applicable                                                                                                                                                                                        | Load-bearing natively: `:544/:547` ← `:468`                                                |
| 10  | `:745` negative              | native `dep_import_surface`                                         | No                                          | Not applicable                                                                                                                                                                                        | Load-bearing natively: `:671` / `:813`                                                     |

#### V. Conclusions

1. **Four wasm arms are unreachable at runtime in the playground scenario** (#1–#4; evidence = the
   phase table does not include the stage containing their only call sites), but they are
   **load-bearing at compile time**. Executing D35 literally as “delete unreachable items” would
   fail to compile—the feasible form is to “gate the entire project-mode subtree (the
   discovery/resolution functions in `orchestrator.rs` + the VendorConsistency/Discovery arms in the
   driver + the reference-pool collection in `helpers.rs`) under wasm32”; the actual gain is 0.09%,
   with an upper bound of 0.42%, as measured in Section VI.
2. **Six `not(wasm32)` arms do not exist in the playground build** (excluded at compile time), and
   all are load-bearing on the native side (the MultiFile / Check / Lsp three-phase table).
   “Unreachable in the playground ⇒ delete” **does not apply**: deleting them by this criterion
   would directly break the CLI/LSP.
3. ⇒ This directory contains **no item that can be “deleted directly with low risk”**; F2’s cleanup
   benefit is limited to “whether the wasm artifact becomes smaller,” and this has been measured at
   an upper bound of 0.42% (see Section VI).

#### VI. Measurement (2026-11-30; assessment surface = wasm artifact delivered to the documentation site)

1. **Upper bound on gating benefit: 0.42%**: the release artifact `yaoxiang_wasm.wasm` is 24,139,651
   bytes (`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`,
   including Z3). The total size of everything that could be gated is approximately 100 KB:
   `frontend::module` 62,107 (55 functions) + `driver::arms::Driver::linking` 33,388 + several KB
   from the remaining project arms; gating only the discovery/resolution family in `orchestrator.rs`
   yields an actual gain of 21,950 (17 functions, **0.09%**). `registry` 22,273 / `symbol` 4,108 /
   `resolver` 1,573 / `roles` 504 are load-bearing through the typechecker and cannot be gated.
2. **Unreachable code has already been removed by whole-program optimization**: the delivered
   artifact has zero matches for `compile_project`, `check_project`, `analyze_source_in_project`,
   `compile_embedded_module`, `parse_file`, `extract_module_info`, `ensure_vendor_consistency`,
   `check_vendor_lock_consistency`, `member_context`, `dep_import_surface`, and
   `resolve_module_path`; `lsp` / `package` / `repl` and the entire `std::fs` tree are all 0
   bytes—`lto = true` + `codegen-units = 1` have already pruned by reachability.
3. **Method**: The same revision was rebuilt with `CARGO_PROFILE_RELEASE_STRIP=false` (30,363,535
   bytes; the increase is in the name section), and the name section was parsed to assign each
   function-body byte range to a function name; the two versions’ code sections contain a combined
   22,455,849 / 22,456,012 function-body bytes (a difference of 163 bytes and one function), so the
   attribution holds for the delivered artifact.
4. **Size profile** (for future size-related tasks): `yaoxiang` 3,365,487 bytes (13.9%), `core`
   2,867,696, `alloc` 510,759, `std` 487,576, `wasm-bindgen` describe stubs 107,103; `wasm-opt` is
   not enabled (`wasm/Cargo.toml` has
   `[package.metadata.wasm-pack.profile.release] wasm-opt = false`). Project mode accounts for less
   than half a percentage point of the 24 MB artifact; size is not an issue in this subtree.
5. **Still unverified (the sole remaining item)**: consumers outside the repository—the root crate
   does not set `publish = false`. If a third party compiles the main crate for
   `wasm32-unknown-unknown` and calls project-mode APIs, it receives a set of silently degraded
   stubs (`ensure_vendor_consistency` returns `Ok(None)`, and `discover_with_used` has empty lock
   versions). This is the only practical difference between “silent degradation” and “compilation
   error,” and is the only remaining reason to gate beyond size considerations; no known consumers
   exist for this surface, so the current state is retained without gating (closed on 2026-11-30).
6. **“Load-bearing” on the native side = static call chain + phase table**: This assessment produces
   no code changes, so there is no requirement for end-to-end verification after gating.

#### VII. Appendix: Repository-Wide Count Re-Review (Same Revision)

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # includes the wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # has actual cfg attributes
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # no runtime cfg! metric
```

The “wasm status” in `02` uses the same metric as the F2 row: the current tree has `wasm32` literals
in **29** files / actual `#[cfg(...)]` attributes in **22** files / **7** files with documentation
mentions only; `orchestrator.rs` has **16** occurrences = **10** attributes (4 positive + 6
negative) + 6 comments (the seven files that mention it only: `src/driver/arms.rs`,
`src/frontend/core/typecheck/proof/smt/backend.rs`, `src/frontend/core/typecheck/proof/smt/mod.rs`,
`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`, `src/frontend/module/roles.rs`,
`src/tests/mod.rs`, `src/util/wasm_z3_shims.rs`).

## G. Gate and Criterion Findings Registry (Added on 2026-10-06 and Updated as Work Progresses)

`scripts/ci/check-concepts.py` ([09](09-execution-wbs.md) §P0 0.2.1, Prohibitions 1 A/B/C/D) was
first run on 2026-10-06. Under the division of responsibility “the gate reports only suspected
cases, and a human adjudicates” ([08](08-maintenance-mechanism.md) §Known Limitations), this section
records adjudication results and disposition ownership. Unexpanded findings (25 Criterion-A
violations, all Criterion-B suspected items) are to be reviewed pair by pair as the corresponding
work proceeds.

| #   | Object                                                                                                   | Adjudication                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Disposition Ownership                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1  | `ValueType` × `RuntimeValue` (`backends/common/value.rs:86` × `:236`, J=0.95)                            | **Legitimate structure, not parallel representations**: a value/type-tag pair maintained in 1:1 correspondence by the exhaustive `value_type()` (`value.rs:326-369`), where a missing update causes a compilation failure. However, the external consumption of `ValueType` is substantively limited to `{:?}` formatting on std/os/fs/net error paths and the constant `Void` assignment in `executor.rs:410`; its 21 variants greatly exceed actual needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | P10 S5 slimming candidate: reduce to `pub(crate)` and evaluate trimming; during S5, adjudicate this together with the necessity of the `AsyncValue.value_type` field (`value.rs:217`)                                                                                                                                                                                                                                                                                                                                                                                                                 |
| G2  | Duplicate `ConstValue` (Criterion A, J=0.56)                                                             | **True positive**, including inconsistent f32/f64 widths and an active `todo!()` in `kind()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Recorded in E7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| G3  | Eleven string-based type-name dispatches (true positive for Criterion D)                                 | **True positive, same root cause**: there is no single authoritative recognition point for built-in container names. List: `"List" \| "Vec" \| "Array"` ×4 (`inference/existential.rs:120`, `inference/expressions.rs:2921`, `ir_gen.rs:4826`, `ir_gen.rs:4652`), `"String" \| "Bytes"` ×4 (`inference/expressions.rs:1738`, `eval/normalizer.rs:230`, `trait_data.rs:180`, `ir_gen.rs:62`), the size table in `eval/const_eval.rs:498-511` (including the dead `"Uint"` arm), `to_type_id` in `middle/passes/codegen/bytecode.rs:744-756` (`"Set" => 25`, contradicting decision 4 of #300), and `"Clone" \| "Dup"` in `trait_data.rs:187`                                                                                                                                                                                                                                                                                            | **P6 extended verification item**: these locations are on the typecheck / eval / middle side, outside the parser data-flow coverage in 03 §5.4; during P6, handle them according to the same principle in 03 §5.3 (`NameKind` is determined once, and match arms no longer perform string comparisons). The duplicate table has been corrected to seven locations (03 §2.3)                                                                                                                                                                                                                           |
| G4  | Four Criterion-D false positives                                                                         | **Legitimate lookup / dispatch tables, not cases to consolidate**: `package/build/requirements.rs:17-25` (tool installation instructions), `package/vendor/mod.rs:134-139` (build-result display names), `repl/mod.rs:241-396` (REPL command aliases; eight arms, where user-interface aliases are legitimate UX), and `util/diagnostic/mod.rs:462-468` (`parse_runtime_mode`, with commented historical aliases and a single boundary point)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | When P9 is converted to a hard gate, add a `// reason:` exemption at each location; the number of exemptions is reviewed as the gate report is inspected                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| G5  | Mismatch between `ReleasePlan.drops` span keys (P2 2.4.4 criterion test, not a P0 finding)               | **True positive, contractual defect—D20’s prediction empirically confirmed**: ownership records keys using the span of the **last-used expression** (`ownership.rs:2574 build_release_plan`), while `ir_gen.rs:1956` looks them up using the span of the **statement**, so expression-level keys never match—an empirical test across the full corpus found **168 files / 373 keys** unconsumed, silently losing Drops (case-by-case evidence is in the header of `src/middle/core/tests/release_plan_spans.rs`)                                                                                                                                                                                                                                                                                                                                                                                                                       | **P4/D20** (Span key → PlanId; behavioral surface approximately 168 files, requiring C2 criteria and corpus differencing to be in place); the `test_release_plan_spans_consumed` criterion remains permanently red (`#[ignore]`) and turns green when D20 is implemented                                                                                                                                                                                                                                                                                                                              |
| G6  | Three IR metadata defects (P2 2.1.2 `verify_loose` corpus test process, fulfillment of D38’s prediction) | **Three true positives, all fixed in 2.1** (the corpus differencing baseline self-comparison produced zero differences, confirming behavioral equivalence): ① The method IR locals table was truncated to the parameter count (`ir_gen.rs` originally used `take_cur_locals(param_types.len())`), causing `local_count` to be underestimated and `Frame::set_slot` to silently resize out of bounds (`frames.rs:103-105`); ② Unannotated parameters in lambda / curry intermediate layers / function paths were discarded by `filter_map` (three locations), misaligning parameter count and frame layout—align with the existing method-path convention by filling in `Int(64)` placeholders; ③ Match-result slots depend on implicit Void pre-initialization of the frame (the fallback landing point when the last arm’s guard fails is undefined on the CFG)—`generate_match_expr_ir` now explicitly pre-initializes Void at entry | Fixed in the same 2.1 batch. **Narrowed assessment surface** (the header of `verify.rs` is authoritative): temporary-slot dominance is not checked (Void pre-initialization is frame semantics, and ir_gen intentionally depends on it); trusted type-consistency sources are narrowed to parameter-slot signatures + constants (ir_gen never writes `LocalSlot.ty`, and all entries are the placeholder `Int(64)`—the full assessment surface belongs to P7 value table 04 §262); `init_locals` is the #368 debugging-view table, not an allocation limit, and local `Local` overflow is not checked |

## H. Inventory of Large Functions (Pre-Release Audit Metric, Effective 2026-10-16)

> Metric (defined on 2026-10-16 by `/pre-release-audit`): a function span greater than 150 lines is
> an **initial screening threshold**, not a command to “report every one.” A complete list would
> turn the inventory into a pile of line counts and drown out the new signal from this change among
> the existing stock. Every report entry must contain three numbers: **host lines / lines inserted
> in this change / lines before insertion**. There are two categories: **A. Existing large functions
> into which branches were inserted** (>150 lines with >50 lines inserted in this change); **B.
> Newly added large functions in this change** (almost entirely new and >100 lines). The line
> numbers below are taken from audit revision `1935aab53` (the `v0.8.4..1935aab53` range).

### A. Existing Large Functions into Which Branches Were Inserted

| Function                | Location                                                    | Host Lines | Inserted in This Change | Before Insertion |
| ----------------------- | ----------------------------------------------------------- | ---------- | ----------------------- | ---------------- |
| `infer_call_expr`       | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1,594      | 358                     | 1,236            |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694`                            | 813        | 171                     | 642              |

### B. Newly Added Large Functions

| Function                     | Location                                            | Lines | Newly Added |
| ---------------------------- | --------------------------------------------------- | ----- | ----------- |
| `push_joined` (local helper) | `src/frontend/core/types/mono.rs:603`               | 180   | 177         |
| `consumer_stage_skipped`     | `src/driver/obligations.rs:650`                     | 122   | 122         |
| `push_children`              | `src/middle/passes/mono/instance.rs:191`            | 159   | 130         |
| `local_count_of`             | `src/backends/interpreter/executor/executor.rs:321` | 130   | 107         |

**Existing large functions not included in the inventory** (≤4 lines inserted in this change;
recorded but not acted upon): `infer_expr` (`expressions.rs:2999`, 955 lines),
`collect_function_signature` (`checker.rs:1738`, 669 lines), `check_module_impl` (`checker.rs:1153`,
441 lines), `generate_local_stmt_ir` (`ir_gen.rs:3265`, 368 lines), and others.

### Disposition Direction

- **Category A**: Resolve together with the follow-up decomposition tasks for `infer_call_expr` /
  `generate_call_expr_ir`—these are the repository’s two largest hosts, and this change’s
  named-argument refactoring inserted 358 lines into the former.
- **Category B**: `push_joined` is a **local** helper for formatting `Task`-style work-list types
  (its host is the 180-line addition), and its responsibilities differ from those of
  `mono.rs:123 increment_level_string` (174 lines, which rewrites hierarchical names); **they are
  not duplicates and must not be merged**. `consumer_stage_skipped` and `local_count_of` can be
  decomposed independently.

## Key Decisions and Rationale

The authorization is “permission to delete outright,” but this document recommends **different
dispositions** for several items:

| Category                                                               | Disposition                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ---------------------------------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Pure placeholders** (skeletons with no assertions or implementation) | **Delete**                                      | B1 (415 lines), B3 (the dispatch chain), B6 (96 lines), B7 (empty function), C6 (14 lines), E1 (empty directory)                                                                                                                                                                                                                                                                                                                                                                     |
| **Paper-only design documents**                                        | **Delete or rewrite**                           | Delete C1 and C2, then rewrite them to point to the actual implementation; rewrite the boundary table in C3; **the `config.js` cleanup must be synchronized** (E6)—**landed (caebf3f)**                                                                                                                                                                                                                                                                                              |
| **RFCs whose status does not match their implementation**              | **Change the status**                           | Move C4 (RFC-018) back to `draft` or add `impl_status: 'not-started'`; add `impl_status: 'not-started'` to C5 (RFC-028). **Do not delete them**—the design itself may have value; the problem is the inaccurate status marker. **C4/C5 have both landed (444a9771a)**                                                                                                                                                                                                                |
| **Orphan tests with real assertions**                                  | **Revive, do not delete**                       | Total: **1,005 lines / 78 tests**: lexer 629 lines / 55 tests + 311 lines / 16 tests hidden inside live directories (`precedence_inline` / `overload_inline` / `json`) + `package/template/tests/` 65 lines / 7 tests. **Revival costs one `mod` declaration, and the benefit is restoring this coverage to CI**. Deleting them would be a net loss                                                                                                                                  |
| **Zero-call but semantically important `pub` items**                   | **Reduce visibility rather than delete**        | B2 (`TypeSystem`), B4 (`check_type_equivalence`)—move them to `pub(crate)` so the compiler can identify them, or complete the implementation. **B4’s `is_subtype` must be retained**. Outcome: after narrowing, the compiler identified B2 as never used, and because it had no remaining semantic value, it was deleted (1d0b767); B4 was likewise identified but, because it is “semantically important,” was retained and explicitly annotated (1d0b767)                          |
| **Opcodes / instructions that cannot produce a value**                 | **Add construction sites or delete the opcode** | B8 (`TailCall`), B9 (`Switch`; the opcode round-trip test explicitly registers it through `WHITELIST=["SWITCH"]`). B10 was fixed under D33 (2026-11-14: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29) and was removed from this todo list. The remaining item must choose one of three options and cannot remain as-is; D32/D33/D34 have been adjudicated and will be handled together with the `.42` version upgrade |
| **Data-loss defects**                                                  | ~~Separate issue~~ **P7 batch e (D52)**         | The two genuine losses in Section E + one false positive (`exception_handlers` is a dead field, **deleted (6753bbe, P10 S6.1)**)                                                                                                                                                                                                                                                                                                                                                     |
| **Effective but lacking module identity**                              | **Refactor, do not delete**                     | Change F1 (`semantic_tokens.rs`) from `include!` to a genuine `mod` (see `02`)                                                                                                                                                                                                                                                                                                                                                                                                       |
| **Items requiring a decision**                                         | **List as open questions**                      | F2’s wasm32 cleanup is registered under [09](09-execution-wbs.md) §P10 **S7** (gate the project-mode subtree under wasm32; user decision B on 2026-10-18). Measurement closed the matter on 2026-11-30 with **no implementation** (upper-bound benefit 0.42%, insufficient to justify adding `cfg` to 31 call sites; the three previously unverified items have been completed; see “F2 Assessment” §VI); layer-order corrections expose new diagnostics                             |

### Directions Not Adopted

- **Treat everything as “delete outright,” including orphan tests**—the 1,005 lines of tests with
  real assertions are assets. The deletion cost would be one `mod` declaration, while the benefit
  would be restoring coverage to CI. The authorization means “deletion is permitted,” not “deletion
  is required.”
- **Only add gates without changing code**—gates can prevent regression, but B1’s 415 lines, the
  dispatch chain, and 96 lines of dead code **already exist**; gating them would merely freeze them
  in the baseline.
- **Retain the `accepted` status for RFC-018 / RFC-028 and only update
  documentation**—`rfc/index.md:131` defines “accepted = enter the implementation phase,” so readers
  would reasonably assume that an implementation exists. `TRACKING.md` already provides precedent
  for an `impl_status` field (five RFCs use it), and the cost of adding the field is far lower than
  the cost of inaccurate status.

## Implementation Essentials

**This document does not require equivalence criteria** (it belongs to the
[C6 pure-deletion category](07-equivalence-oracle.md)), but **every item still requires confirmation
that it has no references**. In RFC-039’s global phase sequence, S1 corresponds to P1, and S2–S6
correspond to P10.

| Phase | Content                                                                                                                                     | Acceptance                                                                                                                                                                                                                                                                      |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Revive orphan tests with assertions (**1,005 lines / 78 tests**)                                                                            | The test counts for the lexer / pratt / passes / emitter / template modules increase under `cargo test`; **real defects are expected to be exposed** (overflow paths in `literals.rs` and invalid `\x`/`\u` escapes have never been tested), so time must be reserved for fixes |
| S2    | Delete pure placeholder dead code (B1/B3/B6, B7 together with 05, C6/E1)                                                                    | `cargo test` passes; `cargo clippy -D warnings` produces no new warnings                                                                                                                                                                                                        |
| S3    | Dispose of paper-only design documents (C1–C3 + synchronized cleanup of `config.js` in E6)                                                  | The documentation site builds without 404s; `scripts/ci/check-docs-truth.py` passes                                                                                                                                                                                             |
| S4    | Correct RFC statuses (C4/C5/F3—add an “Implementation Status” column to `TRACKING.md`)                                                      | `python scripts/rfc/check_tracking.py` passes (`TRACKING.md` is regenerated automatically and **must not be edited manually**)                                                                                                                                                  |
| S5    | Reduce the visibility of `pub` items (B2/B4)                                                                                                | The compiler can identify genuine dead code                                                                                                                                                                                                                                     |
| S6    | Implement decisions for opcode items that cannot produce values (B8/B9/F8 pending, following D32/D33/D34; **B10 is complete**)              | Delete the dead paths for `Switch` / `TailCall`; implement the F8 gate; B10 is complete (2026-11-14, WBS 3.20.29: `opcode()` distinguishes the `op` field + dedicated code `I64_NOT`; see the commit message for task 3.20.29)                                                  |
| S7    | Refactor `include!` (F1; construction steps assigned to [09](09-execution-wbs.md) §P5 5.1) + correct layer order (F4, assigned to P4 4.4.1) | See `02-stage-contract.md`                                                                                                                                                                                                                                                      |

**S1 must be performed first, and sufficient time must be reserved for defect fixes.** Its value is
not “cleanup” as such; it is **restoring 1,005 lines / 78 previously unrun tests to CI**. Until
then, every assessment of test coverage is based on false numbers.

## Known Limitations and Risks

- **S1 will expose real defects**. The four radix scanners in `literals.rs` have four isomorphic
  branches that “continue consuming after overflow without reporting an error,” the entire
  `scan_leading_dot` function, and the invalid `\x`/`\u` escape paths have all never been tested.
  Reviving the tests will probably require code fixes, which will delay the subsequent refactoring.
- **B9/B10 involve language-behavior decisions**. For `Switch` and `UnaryOp::Not`, the choice
  between “adding construction sites” and “deleting the opcode” requires considering whether they
  are part of the public surface on which released corpora depend.
- **After C1–C3 are deleted, cross-file analysis capability documentation will be temporarily
  absent**, until `check/cross-file-analysis.md` is rewritten to point to the actual architecture
  under `src/frontend/module/`.
- **Reachability analysis can only discover “unreachable” code; it cannot discover code that is
  “reachable but meaningless.”** Judgments beyond Form 2 must be made item by item, and **this
  inventory does not constitute exhaustive proof**.
- **`pub` items do not trigger `dead_code` warnings in Rust**, so zero-call `pub` types (B2, B4)
  cannot be discovered automatically by the compiler and must be found through searches.
- **Deleting the half-finished RFC-023 remnants** (B1) fulfills the decision that “closures have
  been removed from the language”; **correcting status inaccuracies** (C4/C5/F3) restores the
  reference value of `TRACKING.md`.

> **All open questions originally listed in this section have now been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for the
> item-by-item decisions. **This document leaves no pending items.**

## See Also

- [RFC-023 Closure Capture Model (Deprecated)](../../rfc/deprecated/023-closure-capture-model.md) —
  provenance of B1’s remnants
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — the unwired `§4.1` runtime check insertion in B3
- [RFC-018 LLVM AOT](../../rfc/draft/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT Compiler (Draft)](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a Module Cache and Incremental Recompilation (Draft)](../../rfc/draft/029a-module-cache-incremental.md)
  — the formal home of C1/C6
- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — the overarching framework
- [Refactoring Equivalence Criteria](07-equivalence-oracle.md) — criterion requirements for category
  C6
- `src/frontend/core/typecheck/layers/README.md` — the actual call order of the proof layer and the
  true identity of `equivalence` (F4 handled)
- `build.rs:19-55` — an example of this repository’s generation-time gate

# Compilation Stage Contracts and the Obligations Ledger

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). See
> the body of RFC-039 for the four-layer model, tiered acceptance criteria, and execution-stage
> ordering; see the [index for this directory](index.md) for the positioning of each companion
> document.

## Positioning and Scope

This document is the implementation blueprint for RFC-039's **L1 orchestration layer**. It addresses
one problem: **“Which stages ran during this compilation, which did not, and why?” is currently
wired manually across six paths and ten entry functions, with no single place able to answer the
question.**

The current state can be summarized in one sentence:

> **Invariants declared by the code itself are being broken by the architecture rather than by the
> logic.**

The original comment inside `revalidate_refined` in `checker/refinement.rs` states (originally
`checker.rs:5165`, moved by P5 5.2.1): “Unproven → compile-time error, no degradation, no silent
pass… silent pass must never return.” However, this invariant holds only on the **single-file
path**: proof-function constraints such as `x: Sorted(3)` silently pass on the multi-file
`yaoxiang run`, `yaoxiang check`, and LSP paths. The proof function is never executed, and no
diagnostic is produced.

### Covered

- The `Stage` enum (exhaustively enumerable, not registered at runtime) and `StageScope`;
- The `Obligations` ledger and `assert_drained()` settlement;
- A unified `Driver` with a single `dispatch`, and the individual migration path for each of the ten
  entry functions;
- Stage failure semantics (`Continue` / `Abort` / `Warn`) and diagnostic aggregation modes
  (`FailFast` / `CollectAll`);
- Every file and line range affected by these changes, compatibility impact, and implementation
  order.

### Not Covered

- The four-layer model, dependency-direction rules, and anti-regression gates → `01-routing.md`
- Equivalence criteria (C1–C6 tiers and the three criterion layers) → `07-equivalence-oracle.md`
- Convergence of the three parallel type representations → `03-type-unification.md`; SSA conversion
  → `04-ssa.md`; frontend paradigm → `05-frontend-paradigm.md`
- Dead-code and wasm branch reachability cleanup → `06-cleanup-inventory.md`
- The global execution order of P1–P10 and G1–G10 acceptance gates → body of RFC-039

### Division of Responsibility with RFC-039

RFC-039 explains **why** the refactoring is needed and **in what order** it should be performed.
This document defines L1's **concrete shape**, **file-by-file change list**, and **implementation
stages within this document** (corresponding to P3 “Correctness Fixes” and P4 “Stage Contracts and
Unified Driver” in RFC-039's global sequence). If this document conflicts with RFC-039, RFC-039
takes precedence.

Equivalence criteria are implemented under the **C2 (orchestration change)** category of the
[equivalence criteria document](07-equivalence-oracle.md): the diagnostic sets of all entry points
are identical + corpus behavior is identical.

## Current State

> Every item in this section is a **verified fact**, with a file path and line number. Line numbers
> are based on `9e02e4db`.

### Stage Boundaries Are the Only Structural Defect Where “One Miswritten Place Silences the Entire Repository”

This differs in nature from the other two classes of defects, module boundaries and test wiring:

| Defect                  | Typical manifestation                    | Is there a signal?       |
| ----------------------- | ---------------------------------------- | ------------------------ |
| Lexical/syntactic error | Source code is wrong                     | Yes, a diagnostic        |
| Type mismatch           | Types are wrong                          | Yes, a diagnostic        |
| Omitted stage           | A stage is never invoked                 | **No signal whatsoever** |
| Unconsumed obligation   | A field is populated but nobody reads it | **No signal whatsoever** |

The latter two share a defining characteristic: **failure does not produce an error**. They
therefore cannot be solved by “writing the code more carefully” or “reviewing more strictly”—code
review can show what was written, but not **what was omitted**. This is precisely the root cause
identified by RFC-039: “This project treats ‘design’ as a documentation convention rather than as an
executable constraint.”

### Existing Enforcement Mechanisms in This Repository

The same repository already contains mature enforcement mechanisms; they simply have not been
extended to the stage layer:

- The **145 error codes** in `src/util/diagnostic/codes/` (137 E codes and 8 W codes) are subject to
  a **build-time hard gate** through `build.rs:19-55` and `tools/code-tables`. Every entry is
  compared against the RFC-013 code table, and any mismatch directly triggers `panic!` and rejects
  the build.
- `src/package/` has a high test density (**76 files / 13,012 lines**, including 6,227 lines under
  `tests/`, or 47.9%). Every module's test subtree is explicitly wired, making this the repository's
  most complete example of test wiring and a useful structural reference for a stage-layer gate.

**The design capability is sufficient. What is missing is “a gate of the same level in the
orchestration layer as well.”**

(Line-count convention: `(Get-Content).Count`; see the “Line-count convention” section of
`06-cleanup-inventory.md`.)

### Six Compilation Paths and Ten Entry Functions

| #   | Path                       | Entry function                                        | Location                                         | Compilation path used                                                                                                 |
| --- | -------------------------- | ----------------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| 1   | **Single-file pipeline**   | `Pipeline::run`                                       | `src/frontend/pipeline.rs:154-173`               | Constructs `Program { kind: SingleFile }` and calls Driver                                                            |
| 2   | **Single-file wrapper**    | `Compiler::compile` / `Compiler::compile_with_source` | `src/frontend/compiler.rs:95` / `106`            | Wraps `Pipeline`                                                                                                      |
| 3a  | **Multi-file compilation** | `orchestrator::compile_project`                       | `src/frontend/module/orchestrator.rs:131-167`    | Constructs `Program { kind: MultiFile, aggregation: FailFast }` and calls Driver                                      |
| 3b  | **Multi-file checking**    | `orchestrator::check_project`                         | `src/frontend/module/orchestrator.rs:188-213`    | Constructs `Program { kind: Check, aggregation: CollectAll }` and calls Driver (12 stages, IR remains in memory only) |
| 3c  | **LSP within a project**   | `orchestrator::analyze_source_in_project`             | `src/frontend/module/orchestrator.rs:239-276`    | `Program { kind: Lsp }`; one compilation produces both diagnostics and the semantic data plane                        |
| 3d  | **Embedded std**           | `orchestrator::compile_embedded_module`               | `src/frontend/module/orchestrator.rs:999-1034`   | `Program { kind: Embedded }` (separate ModuleIR, then merged)                                                         |
| 4a  | **CLI single file**        | `lib::run_file`                                       | `run_file` in `src/lib.rs`                       | → `run_with_source_name` → path 1                                                                                     |
| 4b  | **CLI multi-file**         | `lib::run_project`                                    | `run_project` in `src/lib.rs`                    | → `compile_project` (path 3a)                                                                                         |
| 5   | **LSP / `yaoxiang check`** | Project branch of `lsp::handlers::diagnostics`        | From `src/lsp/handlers/diagnostics.rs:11`        | Within a project, uses `analyze_source_in_project` (Lsp form); see the same file for the single-file branch           |
|     |                            | `check_files_with_diagnostics`                        | `src/util/diagnostic/mod.rs:795-855`             | Grouped, then uniformly routed through `check_project` (`check_single_file` has been deleted)                         |
| 6   | **wasm playground**        | `run_code` / `test_compile`                           | `run_code` / `test_compile` in `wasm/src/lib.rs` | `compile_playground` (`Program { kind: WasmPlayground }` + `Driver::run`) → path 1                                    |

The five stages on the single-file path (`pipeline.rs`) are:

| Stage               | Call site     | Implementation                                                            |
| ------------------- | ------------- | ------------------------------------------------------------------------- |
| lexing              | `149`         | `run_lexing` (`230-239`)                                                  |
| parsing             | `161`         | `run_parsing`                                                             |
| typecheck           | `173`         | `run_typecheck` (`268-285`)                                               |
| **proof_execution** | **`187-203`** | `run_proof_execution` (`306-311`) — RFC-027 Phase 2.5                     |
| ir_generation       | `205`         | `run_ir_generation`, with **monomorphization embedded in it** (`381-389`) |

### 11 Stage-Coverage Inconsistencies

The following table provides cell-by-cell evidence. **A blank cell does not mean that the entry
point “does not do this”; it means that “no code in this entry point does this”**—which is precisely
the essence of the defect.

| #   | Stage / behavior                                         | `pipeline` (single file)                                | `compile_project`                                          | `check_project`                                              | `analyze_source_in_project` (LSP)  | `compile_embedded_module`                |
| --- | -------------------------------------------------------- | ------------------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------- | ---------------------------------------- |
| 1   | **proof_execution**                                      | **Present** `187-203`                                   | **Absent**                                                 | **Absent**                                                   | **Absent**                         | **Absent**                               |
| 2   | Dead-code analysis                                       | Present `275-278` (gated by `config.dead_code.enabled`) | **Absent**                                                 | Present `356-377` (role-aware, no configuration gate)        | **Absent**                         | **Absent**                               |
| 3   | W1006 local module shadowing                             | **Absent**                                              | **Absent**                                                 | Present `336-348`                                            | **Absent**                         | **Absent**                               |
| 4   | W1003 unused imports                                     | Present (`277` collects `type_result.warnings`)         | **Collected but never emitted**                            | Present `350`                                                | **Absent**                         | **Absent**                               |
| 5   | W1001/W1002 dead-code family                             | Present (same as 2)                                     | **Absent**                                                 | Present (same as 2)                                          | **Absent**                         | **Absent**                               |
| 6   | **Monomorphization**                                     | Present `381-389` (gated by `config.mono.enabled`)      | **Absent**                                                 | Not applicable                                               | Not applicable                     | **Absent**                               |
| 7   | typecheck branch                                         | `check_module`                                          | `check_module` (`124`), **returns on first error** (`132`) | `check_module_collect_all` (via `315` → `493`), collects all | `check_module_collect_all` (`493`) | `check_module` (`1386`)                  |
| 8   | File discovery                                           | Not applicable                                          | `discover` (`101`, discards `used_by`/`shadow_events`)     | `discover_with_used` (`275`)                                 | `discover` (`454`)                 | Not applicable                           |
| 9   | Role context (`surfaces`/`test_rules`/`roles::classify`) | **Absent**                                              | **Absent**                                                 | Present (`321-328`)                                          | **Absent**                         | **Absent**                               |
| 10  | Global slot allocation                                   | Not applicable                                          | Present `allocate_global_slots` (`147`)                    | **Absent**                                                   | **Absent**                         | **Absent**                               |
| 11  | IR generation + qualified-name rewriting + linking       | Present (`205`)                                         | Present (`152-236`)                                        | **Absent**                                                   | **Absent**                         | Present (separate ModuleIR, then merged) |

> **Review note (WBS 3.4.3, cell-by-cell verification on 2026-10-07):** This table is the diagnostic
> snapshot of the `9e02e4db` baseline and is retained unchanged. Current differences after P3:
>
> - **Row 1 has been fixed**: all five entry points share the same `frontend/proof_execution.rs`
>   implementation (pipeline + four orchestrator entry points); the sole-consumer defect no longer
>   exists.
> - **Rows 2/4/5 have been fixed** (WBS 3.4.6, user decision “implement” on 2026-10-19): multi-file
>   `run` now emits W1003 and the dead-code-family warnings, and the W-code sets of four paths
>   (single-file run / multi-file run / single-file check / multi-file check) have been
>   normalized—the single source of truth is the shared implementation in the `dead_code_analysis`
>   arm.
> - **Row 6** (monomorphization exclusive to single file) → assigned to WBS 3.4.8 (prerequisite
>   4.1.3; potential risk not yet proven to be a defect).
> - **Row 7**, the dual `check_module` / `check_module_collect_all` entry points → assigned to 4.2.7
>   (driven by the `Aggregation` parameter).
> - The code-side reference to “decision #434” previously had no documentation registration—it has
>   now been registered as RFC-039 **D57**.
> - **Asymmetry in embedded std inclusion (new fact outside the table, registered on 2026-10-09)**:
>   the single-file path unconditionally injects std.list through `merge_embedded_std_ir` (required
>   for for-loop desugaring, #117 hard switch), whereas multi-file `discover` previously recognized
>   only explicit `use` statements—project-level for loops compiled successfully but failed at
>   runtime with E6006 (confirmed by probes). This has been fixed and WBS 4.10.2 has been closed;
>   the related “multi-file path lacks the single-file parse hard-abort peculiarity” is tracked as
>   WBS 4.10.1—**that has also been fixed** (immediately after 4.2.2; the Check path was degraded to
>   per-file collection. This audit method examines the “stage coverage and field consumption”
>   dimension; this case is a difference in compilation-unit membership and falls outside that
>   dimension).
>
> - **Embedded std registry-surface coverage (discovered during 4.2.5 implementation, fixed)**: the
>   Registry arm repeatedly harvests registrations for embedded std units through
>   `extract_module_info`, which overwrites the native half registered through `with_std()`
>   (`result.is_err`, etc. disappear → false E1043 in std.test). This exposes the third overlooked
>   dimension of the audit: the merge semantics of “two registration sources for the same module
>   key.” The single-file path forms its registry only once through `with_std()`, whereas the
>   multi-file/Check Registry arm inserts each unit separately and therefore has broader coverage.

**Two points require precise wording; otherwise the text would be wrong:**

- **Rows 4/5 have been fixed (WBS 3.4.6)**: the W-code sets of the four paths—multi-file `run`,
  single-file `run`, single-file `check`, and multi-file `check`—have been normalized, with the
  single source of truth in the dead-code analyzer. Rows 4/5 of this table are a snapshot from the
  time of the audit.
- **The `main` entry criterion has been normalized**: `check_project` and `compile_project` share
  the `Stage::RoleClassification` arm. This arm holds both signals—`ExplicitSurfaces.bins` (the
  manifest-declared surface) and `is_bin_role` (whether a manifest exists)—rather than each path
  applying a separate criterion.

### Correctness Flaw: Proof Obligations Are Silently Discarded (Complete Evidence Chain)

**This is the core of this document. All eight steps below are independently verifiable.**

**Step 1 — There is exactly one source of proof obligations.**
`src/frontend/core/sema/layers/predicate.rs:232-239` is the **only** location in the entire
repository that constructs a non-empty `proof_calls`:

```rust
// predicate.rs:232-239
return ProofResult::Unproven {
    reason: UnprovenReason::ProofFunctionRequired,
    proof_calls: vec![ProofFunctionCall {
        func_name: func.clone(),
        args: const_args,
    }],
    budget: budget_report,
};
```

Its meaning is: “the predicate arguments of this refinement constraint are compile-time literals, so
the proof function must actually be executed to determine the result.”

**Step 2 — The consumer is inside the checker, but it only produces obligations and never consumes
them.** `src/frontend/core/sema/checker.rs` has **three isomorphic branches** that handle
`ProofResult::Unproven`:

| Branch                                                                                     | Location                                                                                                                         | Behavior                |
| ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Parameter refinement validation (`revalidate_refined`, originally `checker.rs:5164`)       | `if calls.is_empty()` → emits a hard error (originally `5170-5177`); `ctx.proof_calls.extend(calls.clone())` (originally `5179`) | **Emits no diagnostic** |
| Call-site argument validation (`check_call_arg_refinements`, originally `checker.rs:5306`) | Emits a hard error (originally `5308-5316`); `ctx.proof_calls.extend(calls)` (originally `5318`)                                 | **Emits no diagnostic** |
| Return-position obligation (`check_return_refinement`, originally `checker.rs:5420`)       | Emits a hard error (originally `5442-5446`); `ctx.proof_calls.extend(calls)` (originally `5448`)                                 | **Emits no diagnostic** |

The original comment inside `revalidate_refined` in `checker/refinement.rs` (originally
`checker.rs:5165-5169`) states:

> `RFC-027 §4/§9: Unproven → compile error, no degradation, no silent pass.` ……
> `This branch therefore becomes a real line of defense rather than a forward-looking placeholder: silent pass must never return.`

In other words, the author knew that “not producing a diagnostic” was a defect and explicitly
classified it as a **known intermediate state with nowhere to go**, on the design assumption that
“someone will eventually read `proof_calls`.”

**Step 3 — The field is indeed populated in the result.** Inside `check_module_impl`, a local
`proof_calls` is declared and collected (originally `checker.rs:1234-1235`), then written into
`TypeCheckResult` as `proof_calls, // Phase 2.5 pre-registration of proof-function obligations`
(originally `:1439`). The field is defined in `types.rs:29`.

**Step 4 — There is exactly one read site in the entire repository.** In production code,
`TypeCheckResult.proof_calls` (`types.rs:29`) is read in **exactly one place**,
`src/frontend/pipeline.rs:187`, which passes it as an argument at `189`:

```rust
// pipeline.rs:187-203
if !typecheck_result.type_result.proof_calls.is_empty() {
    let proof_result = self.run_proof_execution(
        &typecheck_result.type_result.proof_calls, ... );
    ...
}
```

(The other occurrences of the `proof_calls` identifier fall into three categories and are not
consumers of this field: three production-side collection sites in `checker.rs` and
`checker/refinement.rs` (originally `:1234/4564/5494`); a same-named field of `ProofResult` in
`verdict.rs:61`; and `tests/rfc027_*.rs`, which reads `ProofResult`.)

**Step 5 — All four orchestrator entry points bypass that layer.** The four entry points in
`src/frontend/module/orchestrator.rs`—`compile_project` (`99`), `check_project` (`273`),
`check_source_in_project` (`450`), and `compile_embedded_module` (`1374`)—**do not call
`pipeline.rs`**. They call `TypeChecker::check_module` directly (`124` / `493` / `1386`). They
therefore never reach the sole read site at `pipeline.rs:187`.

**Step 6 — Consequence: refinement obligations in the standard library itself are also discarded.**
`compile_embedded_module` (`1374`, with the `check_module` call at `1386`) compiles the embedded
std. This means **the embedded std module's own proof obligations are not executed either**.

**Step 7 — Consequence: constraints silently pass.** `y: Sorted(3) = 5`
(`Sorted: (x: Int) -> Type = { ... }`) **compiles successfully, runs successfully, and produces no
diagnostic** on the multi-file, check, and LSP paths. The proof function is never called.

**Step 8 (supplementary verification) — There is a second silent discard point inside the layer.**
When `check_module_impl` handles the ownership-layer result (originally `checker.rs:1303-1314`), it
contains:

```rust
// 原 checker.rs:1313（现 check_module_impl 内）
ProofResult::Unproven { .. } => {}
```

**The ownership layer's `Unproven` is swallowed by an empty match arm, with no diagnostic and no
accounting.** This directly contradicts the promise at the `5164` branch that “silent pass must
never return,” and it is **independent of the orchestrator problem**—even after the entry layer is
completely fixed, this point will remain silent. It should be handled in the same batch as the
obligations ledger because it is the same class of problem.

### Why Tests Did Not Catch It

**`tests/integration/multifile.rs` (726 lines / 27 `#[test]` functions) has zero hits for the three
keywords `Sorted`, `proof`, and `refin`.** Proof obligations on the multi-file path have zero
coverage.

RFC-027's three unit tests (`src/frontend/core/sema/tests/rfc027_phase25_proof_fn.rs`,
`rfc027_refined_transparency.rs`, and `rfc027_return_refinement.rs`) do assert that `proof_calls` is
non-empty—for example, `rfc027_return_refinement.rs:350-359` asserts that `result.proof_calls`
contains a `SumUpTo` call. However, they **all go through `check_source` →
`checker.check_module(&module)`** (`rfc027_return_refinement.rs:45/75`,
`rfc027_refined_transparency.rs:27/57`), and therefore **stop immediately before `pipeline.rs`**.

The test file's own documentation comment already states this.
`rfc027_refined_transparency.rs:13-15`:

> `This file only asserts what check_module can see. Proof calls (E4018) are executed by pipeline.rs after check_module, so refinement-violation cases belong at the .yx level.`

**This is exactly the shape of the problem: the tests verify that “the obligation was populated,”
while the bug is that “the consumer never reads it.”** A test that covers only the producer and not
the consumer is inherently immune to this class of defect.

### Stronger Finding: The Main Corpus for the Equivalence Criteria Uses Only the Single-File Path

The [equivalence criteria document](07-equivalence-oracle.md) defines the end-to-end differential
execution of 293 `.yx` corpus files under `tests/yaoxiang/` as the **third criterion layer** and the
primary acceptance mechanism for C2 stage changes. In practice:

- There is **no `yaoxiang.toml` anywhere under `tests/`** (zero glob matches in the entire
  directory).
- Consequently, `check_files_with_diagnostics` (`diagnostic/mod.rs:565`) takes the `standalone`
  branch for every corpus file (`614-616`) → `check_single_file` (`623-661`) →
  `Compiler::compile_with_source` (`635`) → `Pipeline::run` → **proof_execution executes**.
- In other words, **all 293 corpus files use the single-file path, all cover proof_execution, and
  none cover the multi-file path.**

`tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx` is direct
evidence of this. The file is annotated `// expect: compile-error E4018` (line 15), and its header
comment states on line 7 that its status is “❌ should be rejected at compile time”—**it passes
precisely because it uses the only path that executes the proof function**.

**Conclusion: the third criterion layer needs an additional multi-file corpus layer; otherwise it
cannot serve as the acceptance mechanism for this document.** See implementation point S1.

### Obligation Fields: 16 “Produce-and-Contract” Fields with Zero Mechanistic Guarantees

Of the fields in `TypeCheckResult` at `src/frontend/core/sema/types.rs:16-107`, **16 fields** have
documentation comments that explicitly state “produced by stage X → consumed by stage Y”; in other
words, they are inherently **cross-stage obligations**:

| Field | Definition line | Producer → consumer |
| ----- | --------------- | ------------------- |

> **Line-number convention**: the definition line is the **declaration line** of the field in
> `types.rs` (the line containing `pub` / `pub(super)`), not the first line of its doc comment—the
> comment block for the same field may span multiple lines, and only the declaration line provides a
> unique anchor. The **struct range** in the sentence above
> (`src/frontend/core/sema/types.rs:16-107`) moves with the struct's line numbers and is
> mechanically reconciled by gate **F5** (an error turns the gate red); definition lines are
> reconciled by **F4**. | `proof_calls` | `36` | typecheck → **proof_execution** | | `release_plan`
> | `38` | ownership → IR generation (**keyed by `PlanId`**: read at `ir_gen.rs:360`
> (`type_result.release_plan.clone()`), used at `:3103` (`ReleasePlan::consume`); settlement
> completion marker `:1095`) | | `escaped_refs` | `40` | ownership → IR generation | |
> `instantiation_requests` | `42` | typecheck → monomorphization (`pipeline.rs:381`) | |
> `existential_coercions` | `44` | typecheck → IR generation | | `implementation_proofs` | `46` |
> typecheck → IR generation | | `sum_types` | `54` | typecheck → IR generation | |
> `sum_type_param_names` | `57` | typecheck → IR generation | | `operator_dispatches` | `66` |
> typecheck → IR generation (keyed by span) | | `overload_resolutions` | `69` | typecheck → IR
> generation (**keyed by `PlanId`—call-site identity: produced at `inference/expressions.rs:4550`,
> consumed at `ir_gen.rs:7697` / `:7772` (`OverloadResolutions::get`); settlement completion marker
> `:1097`) | | `try_expr_impls` | `74` | typecheck → IR generation (keyed by span: implementation
> **type identity** + success payload + residual payload, all three settled together by one
> `query_try_impl`; IR uses this to name four methods and assign their result types) | |
> `match_scrutinee_types` | `78` | typecheck → IR generation (keyed by span) | | `module_namespaces`
> | `81` | typecheck → IR generation | | `record_models` | `88` | typecheck (one pass during
> declaration) → IR generation (quantifier propagation; from B.2 onward, witness-field
> `TypeDeclField.quantity` and constructor-argument/default-value population both read this table) |
> | `type_identity_index` | `64` | typecheck → IR generation (**keyed by `Nominal`—type identity:
> `Nominal → name`; the identity of lowered constructor calls, field tables, and the reverse lookup
> from “written name → identity” all read this derived index; D64 §2.5, “identity must not be
> inferred from a name string”) | | `expr_result_types` | `106` | typecheck → IR generation (**keyed
> by `PlanId`—call-site identity: produced in the Call arm of `inference/expressions/expr.rs`,
> consumed by `lower/query.rs::expr_value_type`; the export point converges, and un-converged
> entries are not exported) |

**Adjudication record (3.4.9, user decision A on 2026-10-13):** the original row 14,
`interface_impl_registry` (`types.rs:49`), has been **reclassified as an in-tree fact**. By design,
it is consumed within a phase and has no cross-stage reads, so it is not an obligation:

- **In-phase consumption points (live)**: `operator_interfaces.rs:623` (operator queries read
  `env.interface_impl_registry`), seven constraint-solving queries in `inference/expressions.rs`
  (`:1514` / `:1646` / `:3151` / `:3876` / `:3899` / `:4400` / `:4408`), the read-only accessor at
  `checker.rs:214-217`, and injection into `body_checker` at `checker.rs:974`.
- **Cross-stage zero reads (direct proof)**: `git grep -n 'interface_impl_registry' -- src/middle` →
  empty; on the `src/driver` side, only the ledger's own registration and documentation remain
  (removed in this round).
- **Disposition**: delete the declaration in the documentation comment that it is a “mirror for
  middle/LSP consumers”; retain the field and its in-phase consumption. The field is registered in
  `NON_OBLIGATION_FIELDS` in `src/driver/obligations.rs`, with a reason. If LSP genuinely needs the
  table in the future, register it through 4.6.x; **do not invent a consumer in this round**.

**These fields cross layer boundaries keyed by `PlanId` (statement/call-site structural identity),
`Span`, or name tables.** The equivalence criteria document already notes that mismatches in
span-keyed contracts “fail silently, with no error” (`ReleasePlan` is a typical example: any
difference in how either side computes spans → the `Drop` instruction silently disappears).

Why did `release_plan` survive while `proof_calls` died? The difference is **structural, not
accidental**:

- The consumer of `release_plan`, `ir_gen.rs:360`
  (`release_plan: type_result.release_plan.clone()`), is inside `generate_ir_with_context`, while
  `compile_project:154-156` **happens to pass the complete `&TypeCheckResult` to it**—the consumer
  is in a downstream module, and that downstream module lies on every entry point's mandatory path.
- The consumer of `proof_calls` is at the **top level** of `pipeline.rs`, which belongs to **another
  entry-point implementation**. The orchestrator's four entry points never pass through the
  `pipeline.rs` layer.

**Verified fact**: the repository currently has **no mechanism** guaranteeing that these 16 fields
are consumed. The only “protection” is that `ReleasePlan` happened to ride along with IR generation.

### Registration of Non-Obligation Fields: Channel / In-Phase / In-Tree-Fact Fields in `TypeCheckResult`

**`NON_OBLIGATION_FIELDS` (9 entries)**: every field in `TypeCheckResult` that is not a cross-stage
obligation is individually registered, with its field name and reason. This list is
**complementary** to the obligation-field table above:

| Field                     | Why it is not a cross-stage obligation (summary)                                                                                                                                                                                                                                                                                                                                |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `module_name`             | Unit identity metadata (zero hits in `src/middle`)                                                                                                                                                                                                                                                                                                                              |
| `diagnostics`             | Error diagnostic channel (an existing channel, not “produce-and-contract”)                                                                                                                                                                                                                                                                                                      |
| `bindings`                | Has cross-stage reads (`ir_gen.rs:735/:5034`), but its documentation comment does not declare a cross-stage contract ⇒ not adopted                                                                                                                                                                                                                                              |
| `local_var_types`         | Used for diagnostic rendering (`ir_gen.rs:852/:4543/:4794`), like `bindings`—no declared contract                                                                                                                                                                                                                                                                               |
| `semantic_db`             | Consumer is LSP (externally emitted through the `DriverOutcome.semantic_db` channel from 4.6.1 onward, `src/lsp/server.rs:482`); not a compilation-stage obligation                                                                                                                                                                                                             |
| `trait_table`             | Has cross-stage reads at `ir_gen.rs:4336/:6867`, but its documentation comment does not declare a contract                                                                                                                                                                                                                                                                      |
| `warnings`                | Warning diagnostic channel (same category as `diagnostics`)                                                                                                                                                                                                                                                                                                                     |
| `interface_impl_registry` | In-tree fact (3.4.9, user decision A; see the in-phase consumption points in the “Obligation fields” section)                                                                                                                                                                                                                                                                   |
| `method_def_ir_names`     | Cross-stage mapping (typecheck produces mixed names keyed by the method declaration statement's `PlanId` → IR generation reads only the name, WBS 7c.3); a miss produces a loud E3005 failure, with no silent surface; consumption granularity is per declaration rather than non-empty per unit, so the ledger's “a unit's output must be delivered” convention does not apply |

**Why this is not “wiring up consumers”**: creating downstream consumers for these fields would
invent spurious obligations and disguise fields that “by design need not be consumed across stages”
as contract defects. The correct closure mechanism is **reverse containment**—the field set of
`TypeCheckResult` = the obligation inventory ∪ the non-obligation registry (hard-checked by
criterion 1 of `scripts/ci/check-obligations.py`: adding a field without registering it, deleting a
field without synchronizing the registry, a non-obligation entry without a reason, or overlap
between the two tables all turn the gate red immediately).

### Four Additional Contract Defects in the Proof Layer

All of the following come from proof-layer analysis. They are independent of the entry-point split,
but belong to the same class: “stage contracts are not enforced.”

**(a) Layer order is declared only in documentation; the `equivalence` layer is not in the
pipeline.**

`src/frontend/core/sema/layers/README.md` describes the actual call order of
`checker.rs::check_module_impl` (anchored by function name/driver point, with line numbers taken
from the current tree):

| Actual order | Call site                                                                                                                                                                                                                        | Corresponding layer |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1            | Refinement traversal driver `predicate::check_predicate` (two sites: `revalidate_refined` carries the E2030 criterion; `judge_refined_obligation` is the sole decision unit shared by call-site and return-position obligations) | `predicate.rs`      |
| 2            | `termination::TerminationChecker::check_module`                                                                                                                                                                                  | `termination.rs`    |
| 3            | `ownership::check_ownership`                                                                                                                                                                                                     | `ownership.rs`      |
| 4            | Type-constraint solving `env.solver().solve()` (not under `layers/`)                                                                                                                                                             | —                   |
| —            | `equivalence::check_type_equivalence` — **zero calls in `checker.rs`** (narrowed to `pub(crate)` by P10 S5)                                                                                                                      | `equivalence.rs`    |

The layer-number labels (`equivalence.rs` = 0, `ownership.rs` = 1, `predicate.rs` = 3) exist only in
each module's own header comment and do not correspond to the call order. The README has no “number
→ invocation point” mapping.

`equivalence` is used only as an `is_subtype` utility by `inference/assignment.rs:17`, and has
nothing to do with `ProofResult`. At the same time, **there is no
short-circuiting**—`check_module_impl` adds termination errors one by one and then continues
downward, so “a lower layer failing prevents an upper layer from running” is not a fact.

**(b) The SMT backend has three acquisition strategies and two failure philosophies.**

> **Review note (2026-10-07):** the hard-failure panic was removed by P3 3.3.1 (the SOLVER slot was
> made optional, and absence is conservatively degraded to `SMTResult::Unknown`); “silent skipping
> (no injection)” was given an W1081 signal by 3.4.2. Unification of the three forms
> (singletonization) is performed according to **RFC-039 D58**, at the actual fix location
> `proof/smt/backend.rs` (adding a process-wide shared singleton + `with_shared_solver` closure
> interface). The wording in the change list for document 02 that describes
> `default_solver() → &'static` is superseded by D58 (a bare `&'static` reference is infeasible:
> `dyn Solver` is not `Sync`).

| Consumer                                                                               | Acquisition strategy                                      | When the solver is unavailable                                        |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------- | --------------------------------------------------------------------- |
| `predicate.rs:34-36`                                                                   | Global `static SOLVER: LazyLock<Mutex<Box<dyn Solver>>>`  | **`.expect("Z3 solver initialization failed…")` → panic**             |
| `termination.rs` (injected via `check_module_impl`, originally `checker.rs:1265-1268`) | Injected at construction time through `with_solver_owned` | `None` → **silently skipped** (not injected)                          |
| `ownership.rs:627` (back-edge-cut decision)                                            | Calls `default_solver()` **on every invocation**          | `None => return false` (`629`) → conservatively does not cut the edge |

The comment at `predicate.rs:31-32` explicitly chooses hard failure: “initialization failure remains
a **hard failure**: softening it would misdiagnose ‘Z3 is not installed’ as ‘the constraint exceeds
the solver's capabilities’.” By contrast, the contract documentation at `backend.rs:60` says
“`None`: backend unavailable… **callers should degrade conservatively**.” **Two philosophies coexist
in the same codebase, and the hard-failure path panics instead of returning an error.**

**(c) Every back-edge decision creates a new Z3 context, making the cache effectively useless.**
`ownership.rs:627` calls `default_solver()` on the hot path of back-edge-cut decisions. Meanwhile,
`src/frontend/core/sema/proof/smt/backend.rs:67-72` contains:

```rust
pub fn default_solver() -> Option<Box<dyn Solver>> {
    match super::z3_backend::Z3Backend::new() {
        Ok(b) => Some(Box::new(b)),
        Err(_) => None,
    }
}
```

**This is a factory function, not a singleton**—each call invokes `Z3Backend::new()`, creating a new
Z3 context. The `Z3Backend` cache field (`cache: RefCell<HashMap<u64, SMTResult>>` at
`proof/smt/z3_backend.rs:26`) is **per instance**, while the documentation comment at
`z3_backend.rs:17` claims “SMT query results are cached in `cache`.” Because it is not shared across
calls ⇒ **the cache can never be hit in this invocation mode**.

(For comparison, the `LazyLock` in `predicate.rs:34-36` is indeed a singleton. It is the same
backend with two lifetime strategies.)

**(d) The checker silently degrades, and the comments do not match actual behavior.** The two
`body_checker` fallbacks in `check_module_impl` (originally `checker.rs:1283-1287` and `1289-1293`)
are:

```rust
let ledger = self.body_checker.as_ref()
    .map(|bc| bc.var_type_ledger().clone())
    .unwrap_or_default();          // body_checker 为 None → 空类型账本
let call_ownership = self.body_checker.as_ref()
    .map(|bc| bc.call_ownership.clone())
    .unwrap_or_default();          // body_checker 为 None → 空调用所有权表
```

When `body_checker` is `None`, ownership checking receives an **empty type ledger and empty call
table** and runs as usual—ownership analysis degrades to “nothing conflicts,” **with no warning
whatsoever**. Recommended handling: record a warning-level diagnostic, or at least leave a trace in
the obligations ledger.

The comment in `check_module_impl` says termination checking runs “after type checking and before
constraint solving.” In reality, `self.env.solver().solve()` runs after it (originally
`checker.rs:1320`; termination originally `:1256`, ownership originally `:1296`)—**the “before” in
the comment is actually “after two layers.”**

### Current wasm State: Carried by a Shim Crate, with 29 Files of Live Branches

The wasm target **has been built and is built in CI**. The `cdylib` is not in the main crate but in
a separate shim crate.

| Fact                                                                                               | Evidence                                                                                                                                                                                                                                                                                                           |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The main crate provides only `rlib`                                                                | `Cargo.toml:29-31`                                                                                                                                                                                                                                                                                                 |
| **The shim crate provides `cdylib` + `wasm-bindgen`**                                              | `wasm/Cargo.toml:10-11` (`crate-type = ["cdylib"]`), `wasm/Cargo.toml:18` (`wasm-bindgen = "0.2"`)                                                                                                                                                                                                                 |
| The shim depends on the main crate's `rlib` as a library                                           | `wasm/Cargo.toml:17` `yaoxiang = { path = "..", default-features = false }`                                                                                                                                                                                                                                        |
| The main crate has a wasm-target dependency section                                                | `Cargo.toml:139-140` `[target.'cfg(target_arch = "wasm32")'.dependencies]` / `web-time = "1"` (`Cargo.toml:131-137` is the corresponding non-wasm section: tokio/ureq/tempfile)                                                                                                                                    |
| The shim directory is excluded from the main workspace                                             | `Cargo.toml:3` `exclude = ["wasm", ...]`                                                                                                                                                                                                                                                                           |
| **CI contains four wasm builds**                                                                   | `_build-wasm.yml` (reusable workflow, `:77` `wasm-pack build --target web --out-name yaoxiang`); callers `dist-release.yml:267-273` (artifact `yaoxiang-wasm`), `docs-deploy.yml:23-56` (unpacked into `docs/src/.vitepress/public/wasm`, i.e. the playground), and `nightly.yml:110-114`                          |
| The Z3 wasm static library is prebuilt with Emscripten and published through the `z3-wasm` Release | `_build-z3-wasm.yml` (build and publish; `:12` onward explains the reason for pinning the Release); consumer `_build-wasm.yml:43` downloads the pinned URL `z3-wasm-4.16.0.tar.gz`; **a download failure is a hard error** (`:50` reports `::error::` and aborts, see #435), no longer a warning-level degradation |
| **29 files** contain the literal `wasm32`                                                          | **22** have actual `#[cfg(...)]` attributes, while the other 7 only mention it in documentation (see the “F2 determination” section of `06-cleanup-inventory.md` for the list and item-by-item determination)                                                                                                      |
| `orchestrator.rs`: 16 occurrences                                                                  | 10 attributes (4 positive + 6 negative) + 6 comments                                                                                                                                                                                                                                                               |
| `src/lib.rs`: 11 occurrences                                                                       | All are attributes (`28/31/33/47/145/147/151/170/187/196/269`)                                                                                                                                                                                                                                                     |

**Conclusion: the `#[cfg(target_arch = "wasm32")]` branches in these 29 files are load-bearing.**
They determine which main-crate APIs `wasm/src/lib.rs` (152 lines) can call under the wasm
target—`src/lib.rs:151/170/187` gate off `run_file`, `run_project`, and `build_bytecode` entirely
(all three require `std::fs`), while the shim takes a different path.

**This directly affects the subject of this document:** the playground entry point
`compile_playground` (`wasm/src/lib.rs:84`) constructs `Program { kind: WasmPlayground }` and passes
it to `Driver::run` (the JS-side entry point is `run_code`, `:122`)—that is, the **single-file
path**. Therefore:

| Path consuming `proof_calls`                              | Executes proof functions? |
| --------------------------------------------------------- | ------------------------- |
| Single-file CLI (`run_file` in `src/lib.rs`, `:152`)      | **Yes**                   |
| wasm playground (`run_code` in `wasm/src/lib.rs`, `:122`) | **Yes**                   |
| `build_bytecode` (`src/lib.rs`, `:188`)                   | **Yes**                   |
| Multi-file `run` (`compile_project`)                      | No                        |
| `check` (`check_project`)                                 | No                        |
| LSP within a project (`analyze_source_in_project`)        | No                        |

In other words, **the existence of `wasm/` changes “proof_execution has only one consumer” into “it
has three,” but all three are on the single-file side.** During unification of Driver, this path is
already covered by `ProgramKind::WasmPlayground` (`src/driver/program.rs:31`, sharing the same
single-file stage table as `SingleFile`, `:135`); the implementation record appears in the **4.2.8**
row of `09-execution-wbs.md` (`wasm` now uses `ProgramKind::WasmPlayground`, `:274`).

(Cleanup scope—which of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative) are
unreachable in playground scenarios—is assigned to the “F2 determination” section of
`06-cleanup-inventory.md`: four wasm arms are unreachable at playground runtime but load-bearing at
compile time; six `not(wasm32)` arms are load-bearing across the three native stage tables; there
are no low-risk items that can be deleted directly. RFC-039's open question “build a wasm target, or
delete these branches?” is **now obsolete**: the target has been built.)

---

## Target Design

### 1. Stage Model: The `Stage` Enum (Exhaustively Enumerable, Not Registered at Runtime)

**Core constraint: `Stage` is a compile-time exhaustive enum; runtime registration is forbidden.**
The reason is that Rust's exhaustive `match` forces the orchestration layer to handle every new
stage at compile time—precisely the mechanism already proven effective by the opcode table (RFC-039
routing table B).

```rust
// src/driver/stage.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    VendorConsistency,  // Vendor consistency check              Project
    Discovery,          // File discovery                         Project
    Parsing,            // Lexing + parsing                       PerModule
    Registry,           // Module registry construction           Project
    RoleClassification, // Role classification (Script/Bin/…)     Project
    Typecheck,          // Type checking (including proof layers) PerModule
    DeadCodeAnalysis,   // Dead-code-family analysis              Project
    ProofExecution,     // Compile-time proof-function execution  PerModule
    GlobalSlotAlloc,    // Global slot allocation                 Project
    IrGeneration,       // AST → ModuleIR                          PerModule
    Monomorphization,   // Monomorphization                        Project
    Linking,            // Cross-module linking / IR merging      Project
}

impl Stage {
    /// All stages. When a variant is added, this array and the exhaustive match in `dispatch` will both fail to compile.
    pub const ALL: &'static [Stage] = &[ /* All 12, in topological order */ ];

    pub fn scope(self) -> StageScope {
        match self { /* PerModule / Project */ }
    }
}

pub enum StageScope { PerModule, Project }
```

**Purpose of `StageScope`**: `PerModule` (run once per compilation unit) and `Project` (run once per
project) turn “which stages must run per module and which must run once per project” into a
type-level fact. Stages with `Project` scope are structurally guaranteed by `dispatch` to run only
once, eliminating questions that currently require human reasoning, such as whether
`allocate_global_slots` in `orchestrator.rs` should be called once per file.

**The stage table is ordered topologically rather than alphabetically**, because failure propagation
depends on order.

#### Correcting Stage Order According to the Data Flow

**The order is determined by the data flow**:

1. **`Parsing` precedes `Registry` / `RoleClassification`**: signature collection
   (`extract_module_info`) and `ast_has_main` consume AST products. Hiding parsing inside the
   Registry arm would make the stage table misrepresent the data flow, and multi-file parsing would
   change from one pass to two. Parse failures use Rust-style collection semantics: the Check path
   degrades to per-file diagnostic collection, with the malformed file leaving the compilation unit
   (not entering the registry, and importers reporting E5001); the MultiFile path retains hard abort
   (under FailFast, a malformed file cannot produce IR, which is the correct semantics and a
   long-standing invariant).
2. **`Monomorphization` follows `IrGeneration`**: monomorphization consumes IR products
   (`Monomorphizer::monomorphize(&ir, …)`, pipeline.rs).
3. **The Check form executes in `Stage::ALL` topological order**: dead-code analysis precedes proof
   (there is no data dependency between them, and the diagnostic sets are identical—C2 set
   semantics; only within-file diagnostic order is normalized). The single-file path embeds
   dead-code analysis in typecheck and places it before proof, which is already within ALL's order.
4. **The Check form has 16 data-dependency edges**: `RoleClassification` consumes Discovery's
   `used_by` edge set, and `DeadCodeAnalysis` consumes Discovery's W1006 shadowing events. E3020
   entry validation is in the `RoleClassification` arm (Check has no Linking stage, so the arm
   holding surfaces and the AST performs validation). Within-file diagnostic order equals stage
   topological order (E3020 → typecheck → W1006/W1003/dead code → proof); the diagnostic set does
   not change (C2).

### 2. Obligations Ledger: `Obligations` + `assert_drained()`

**Design goal**: turn “a field was produced but nobody consumed it” from an undetectable condition
into a fact that can be asserted at compile time or test time. RFC-039 already identifies this as
“the single highest-value item.”

```rust
// src/driver/obligations.rs
pub struct Obligations {
    pub proof_calls:             Vec<ProofFunctionCall>,     // types.rs:29
    pub release_plan:            ReleasePlan,                // types.rs:38
    pub escaped_refs:            HashSet<String>,            // types.rs:40
    pub instantiation_requests:  Vec<InstantiationRequest>,  // types.rs:42
    pub existential_coercions:   Vec<ExistentialCoercion>,   // types.rs:44
    pub overload_resolutions:    OverloadResolutions,         // types.rs:62
    pub try_expr_impls:          TryExprImpls,               // types.rs:74
    // …remaining span-keyed fields
}

impl Obligations {
    /// Settlement: called once at the end of the stage table.
    /// Each unconsumed field produces one W-level diagnostic (by default) or a hard error (strict mode).
    pub fn assert_drained(&self) -> Vec<Diagnostic>;
}
```

**Settlement semantics have three tiers**:

| Situation                                       | Criterion                                                        | Disposition                                                                                    |
| ----------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| The obligation is read by its declared consumer | The field in `Obligations` is `take()`n / marked consumed        | Pass                                                                                           |
| The obligation is non-empty but has no consumer | Field is non-empty + consumer stage has run + no delivery marker | Emit `W1090` (**emission severity `E`**; the code remains in the W family, as explained below) |
| The obligation is empty                         | Field is empty                                                   | Pass (no consumption required)                                                                 |

**The emission severity is `E`** (from 4.3.2 onward): fixing obligation discard **changes the
diagnostic set**, while the C2 criterion requires that “the diagnostic sets of all entry points be
identical.” First observe at W level, confirm that the criterion is usable, and then raise it to E,
so that `yaoxiang check` does not suddenly emit a large number of previously silent `Unproven`
diagnostics. The code remains in the W family (`src/util/diagnostic/codes/w1xxx.rs`); the settlement
point explicitly sets `Severity::Error`. See implementation point S4.

**The call site of `assert_drained()` is unique**: `Driver::run`, at the end of the stage table and
before producing `CompilationResult`.

**Companion static gate**: RFC-039 has already proposed `scripts/ci/check-obligations.py` (a field
appears at least twice but has no read in a third file → failure). `assert_drained()` is the
**runtime** gate, while the script is the **static** gate. The two are complementary, and both are
required.

#### Landed Form of the Obligations Ledger (`Obligations` / `assert_drained`)

The **delivered artifacts, measured values, and 4.3.2 interface** correspond one-to-one to code
file:line locations (implementation commit `1941cc47a`, verification tree `99079bc52`). It
simultaneously serves as the **third of the three “must not remain silent” mechanisms** (the other
two are the audit surface and the static gate).

**I. Delivered artifacts (file:line)**

- Ledger `src/driver/obligations.rs`: a 13-entry obligation inventory `INVENTORY` (`:201`, field
  name/consumer stage/red-list status), **non-obligation field registry `NON_OBLIGATION_FIELDS`
  (`:175`, 9 entries with reasons)**, delivery-marker ledger `DeliveryLedger`, pure settlement
  function `settle_obligations` (`:577`), external emission `emit_obligation_diagnostics` (`:654`),
  non-consumer gating `consumer_visible_unit` (`:538`), skip criterion `consumer_stage_skipped`
  (`:549`), IrGeneration delivery set `IR_GENERATION_DELIVERED` (`:285`), and W1090 code constant
  `OBLIGATION_UNDRAINED_CODE`.
- **Sole settlement point**: at the end of the `Driver::run` stage table, before `into_outcome()`
  produces `CompilationResult`—`src/driver/mod.rs:110` (`State::assert_drained`,
  obligations.rs:570). The early-return path of `Aggregation::FailFast` also settles (the ledger
  must balance).
- **Seven delivery points** (one per arm; removing any one makes the runtime W1090 sound):
  ProofExecution `src/driver/arms.rs:554` (`proof_calls()` is the sole outward read path for this
  obligation on `TypeCheckResult`, `types.rs:170`); IrGeneration `arms.rs:672` (Check) / `:726`
  (Embedded) / `:781` (SingleFile·WasmPlayground) / `:842` (MultiFile) — four instances of the same
  delivery interface: `AstToIrGenerator::new_with_type_result` / `middle::generate_ir_with_context`;
  Monomorphization `arms.rs:936` (direct single-file request-table read) / `:1221` (MultiFile·Check:
  aggregated by the Linking arm, with `driver/helpers.rs:295` reading each unit's
  `instantiation_requests`).
- Audit surface: `DriverOutcome.obligations` (`src/driver/state.rs:73`) =
  `ObligationSettlement{ findings, pairs, empty, consumer_stage_absent, consumer_stage_skipped, delivered, drained_kinds, emitted }`;
  the conservation identity
  `pairs = empty + consumer_stage_absent + consumer_stage_skipped + delivered + findings.len()` is
  pinned by test cases.
- Diagnostic code: W1090 is registered at `src/util/diagnostic/codes/w1xxx.rs:32`
  (`span_exempt=true`, with the reason written above the entry at `:26-31`—settlement granularity is
  “unit × obligation,” with no user-identifiable source location, so no dummy span is inserted);
  six-language message text is in `locales/*.json`. **Emission severity**: from 4.3.2 onward it is
  **error** (same code raised to E; see part III)—determined by the explicit
  `.severity(Severity::Error)` in `to_diagnostic` (obligations.rs:444); the code itself remains in
  the W family.
- Static gate: `scripts/ci/check-obligations.py`; new CI job `obligations`
  (`.github/workflows/ci.yml:140-155`, including `--selftest`).

**II. Cell-by-cell implementation of the three-tier table above + two additional tiers**

| Situation from the three-tier table above       | Implementation criterion                                                                                 | Code                   |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ---------------------- |
| The obligation is read by its declared consumer | **A delivery marker exists** (the static gate reconciles the marker against the actual read; see part V) | obligations.rs:618-623 |
| The obligation is non-empty but has no consumer | Non-empty + consumer stage has run + no marker → W1090 (**error severity**, see part III)                | obligations.rs:624-630 |
| The obligation is empty                         | `Obligation::is_produced` tests each field for emptiness → pass                                          | obligations.rs:587-591 |

Two **additional tiers** (user decisions on 2026-10-13, not present in the sketch):

1. **S1**: the obligation's consumer stage is not in the current `ProgramKind`'s stage table → **not
   considered outstanding** (obligations.rs:593-597). Evidence: `LSP_STAGES` has no
   IrGeneration/Monomorphization (program.rs:112-119), and `EMBEDDED_STAGES` has no Monomorphization
   (`:121-126`).
2. **Skip exemption**: the consumer stage was skipped because of `SkipReason::UpstreamFailed` /
   `ConfigDisabled` → not considered outstanding (obligations.rs:598-602). `NoObligations` does
   **not** grant an exemption—if an obligation is non-empty while that stage declares that it has
   none, the ledger is unbalanced and must be reported.

**III. External-emission policy (decision “C”) and the measured values behind it**

**4.3.1 (observation period)**: this mechanism emits only **W level** (W1090); there is **no strict
switch**. **4.3.2 (final state, user decision A on 2026-10-13)**: **the same code is raised to
E**—the W1090 code number remains unchanged, but the emission severity is raised to `error`
(explicit `.severity(Severity::Error)`, `to_diagnostic` obligations.rs:444); **no new E code is
added** (one fact with two codes would create parallel representations). **The upgrade changes only
the emission severity, not the emission conditions.** This is a D-class breaking item under D59 (an
externally observable behavior change), and is registered truthfully: healthy programs emit nothing
(all obligations have delivery markers), so existing corpora and user programs are unaffected
(342/342 “difference: empty”); however, when a run actually encounters an undelivered obligation,
that diagnostic **counts toward `error_count`, renders as `error[W1090]`, and produces a nonzero
exit code**, unlike the previous “W level does not block compilation.” The code family and emission
severity are decoupled as recorded in RFC-013's “Emission channel” section (the code prefix
determines only numbering membership; severity is explicitly set at construction). Mechanically,
severity comes from an explicit `.severity()`; otherwise, “a code beginning with `W` → Warning”
(`codes/builder.rs:186-203`). The registry's `ErrorCategory` does **not** participate in severity
determination. Exit codes are determined by `(error_count, warning_count)`
(`util/diagnostic/command.rs:87`) and `--deny-warnings` (`src/main.rs:567-568`); **because W1090 has
an explicit error severity, it follows `error_count` from 4.3.2 onward**.

**Red-list fields are not included in the user-visible diagnostic stream** (captain's decision C on
2026-10-13; the current red list has been reduced to zero; see part IV), for a reproducible reason:

- Decision A (emit red-list fields at W level) had a measured cost: `interface_impl_registry` is
  populated from typecheck's prebuilt table and is **always non-empty**, so emitting it per
  compilation unit produces a **constant signal** with no discriminative value, yet breaks three
  existing outward contracts—“clean programs emit no diagnostics / LSP emits no diagnostics /
  `warning_count == 0`.” A measured `cargo test --lib --all-features` turned **12 existing test
  cases red**, of which **8 were on out-of-scope paths**
  (`orchestrator/tests/namespace_data_access.rs` ×5, `lsp/handlers/tests/diagnostics.rs` ×2,
  `util/diagnostic/tests/mod_tests.rs` ×1; the other 4 were under `src/driver/tests/`). The corpus
  baseline changed for 24/342 fixtures, and the only viable fix was “filter W1090 out of
  zero-diagnostic assertions,” which weakens an existing criterion.
- Decision B (downgrade to Info level) still breaks 9/12 list-style assertions, and Info is not
  “emitted according to the adjudicated severity.”
- Measured result of decision C: **zero changes to existing test cases**, zero changes to the corpus
  baseline (342/342 “difference: empty, behavior equivalent”). Runtime W1090 becomes a
  **discriminative regression detector**—the healthy tree remains silent throughout, and removing
  any one delivery marker makes it sound (all three delivery-point families were tested by removing
  their markers; removing the marker in the Check arm made CLI `check` print two `warning [W1090]`
  diagnostics).

The red list's “must not remain silent” property is carried by three mechanisms: ①
`DriverOutcome.obligations.findings`, the audit surface (emitted on every run, including the WBS ID
and evidence pointers); ② `check-obligations.py`, which prints the red list on every run (currently
empty) and performs stale detection; ③ this section.

**IV. Current state of the red list (ledger closure) and implementation records for
3.4.4/3.4.5/3.4.9**

The red list has gone from 3 → **0**; all three cleanup tasks were completed on 2026-10-13:

Note: the line anchors below record the file state as of **2026-10-22**. P5 (2026-10-26) split the
checker into `checker.rs` + `checker/{semantic_tokens,refinement,annotations}.rs`, shifting the line
numbers in `checker.rs`; the anchors below no longer correspond to the current file and are retained
only as historical evidence.

- **3.4.4 `variant_ctor_calls` → field deleted**. Its declared responsibility (“ir_gen generates
  CreateVariant”) is fulfilled equivalently by in-place AST-shape detection on the IR side:
  `src/middle/core/ir_gen.rs:7448 fn detect_variant_ctor_call` (the same AST shape
  `FieldAccess{Call(Var)/Var}` + declaration order from `sum_type_variants`), with the call site at
  `:7496` replacing the entire Call with `CreateVariant`. The function's doc comment explicitly
  states that “span keys are unreliable across systems (the two sides interpret Call-node spans
  differently), so detection is performed in place”—**wiring up a consumer would reintroduce the
  already-fixed span-mismatch defect**. Deletion scope: the `types.rs` field, collection in
  `checker.rs:1489-1493/:1565`, the collection chain in `inference/expressions.rs` and
  `inference/statements.rs`, and the `VariantCtorCall` structure in `environment.rs`; type inference
  and all diagnostics for `infer_variant_ctor_call` remain **unchanged**.
- **3.4.5 `method_overload_ir_names` → cross-stage mirror deleted** (the in-phase candidate-name
  table and `overload_resolutions` are retained). All read/write sites: written in-phase
  (`environment.rs:205-219`, registered alongside `method_overloads` → `checker.rs:972` →
  `inference/statements.rs:2871-2874` → `inference/expressions.rs:498`), read in-phase
  (`expressions.rs:4490-4550` decision point, with the sole write to `overload_resolutions` at
  `:4550`); what was deleted is the **zero-reader mirror** copied into `TypeCheckResult` at
  `checker.rs:1558`. The naming fact still has a single expression: the candidate-name table
  (in-phase) + the span-keyed decision (cross-stage, `ir_gen.rs:380` construction, `:7632/:7705`
  consumption); the mixed-name definition side is computed independently by `method_def_ordinals`
  (`:1828`).

- **3.4.9 `interface_impl_registry` → reclassified as an in-tree fact** (user decision A; see the
  adjudication record in this document's “Obligation fields” section). What was deleted is the
  documentation declaration that it is a “mirror for middle/LSP consumers” (`types.rs:47-48`); the
  field and its in-phase consumption are retained (`operator_interfaces.rs:623` for operator
  queries, seven constraint-solving queries in `inference/expressions.rs`, and the read-only
  accessor at `checker.rs:214-217`). Direct proof of zero cross-stage reads:
  `git grep -n 'interface_impl_registry' -- src/middle` → empty. **Why not wire up a consumer**: the
  table is an environment mirror populated from typecheck's prebuilt table (always non-empty); if
  LSP genuinely needs it, register it under 4.6.x. Creating a consumer for a field that “by design
  needs no cross-stage consumption” would introduce a false obligation into the ledger.

After the cleanup, **the field census is closed by “obligation inventory ∪ non-obligation field
registry (`NON_OBLIGATION_FIELDS`, with reasons)”**—the reverse-containment end of gate criterion 1
protects this end-to-end (adding a field without registration / deleting a field without
synchronization immediately turns the gate red). The red-list **mechanism** is retained: criterion
4's stale detection and the `--selftest` `stale-red-list` fixture continue to cover its detection
surface; any future re-registration requires an explicit decision.

The cleanup synchronously changed the inventory from 16 → **13** obligations (`INVENTORY` /
`Obligation::ALL` / this document's “Obligation fields” table). The gate's `--selftest` now covers
seven fixture categories (adding “unregistered field,” “stale anchor,” and “empty red list”), under
`tests/baselines/obligations-gate/{stale-manifest,stale-struct,stale-red-list,unregistered-field,stale-anchor}/`.

**V. Actual criteria of the static gate (9.2)**—three hard criteria beyond the sketch's single
sentence

1. **Three-way reconciliation + reverse containment (F2) + anchor validation (F1)**:
   `obligations.rs`'s `INVENTORY` ↔ the `TypeCheckResult` field definitions ↔ this document's
   “Obligation fields” table (including its header count declaration); any drift turns the gate red.
   In addition, the field set of `TypeCheckResult` must be **exactly equal** to “obligation
   inventory ∪ non-obligation registry (`NON_OBLIGATION_FIELDS`, with reasons)”—adding a field
   without registration, deleting one without synchronization, a non-obligation entry without a
   reason, or overlap between the two tables all turn the gate red immediately.
2. **Read evidence**: every non-red-list obligation must have a real read (`.field_name` member
   access) in the **declared consumer file**—comments, tests, and strings do not count. This makes
   “delivery marker ↔ actual downstream read” a hard criterion (the principal risk of mechanism A is
   precisely drift between the two).
3. **Delivery markers**: every non-red-list obligation must be marked at a delivery point;
   conversely, red-list fields must not be marked.
4. **Red-list stale detection**: red-list fields must have zero real reads (the appearance of a
   consumer turns the gate red), and each entry must carry a WBS ID and evidence pointer. There is
   also `--selftest`: it includes negative/positive fixtures; negatives must be red and positives
   green, demonstrating that the detector does not pass vacuously.

**VI. Point-by-point deviations from the sketch above**

1. The sketch's `pub struct Obligations { …fields… }` **does not copy the fields one by one**: the
   obligation data remains owned by `TypeCheckResult`, and the ledger records only the inventory,
   delivery markers, and settlement conclusions. The reason: copying the data creates two sources of
   truth (the fields are produced separately by typecheck's checker and by the ownership layer) and
   therefore invites drift; the cross-layer data plane should also not be duplicated into the
   orchestration layer.
2. The sketch's `take()` / “mark consumed” **was not adopted**; it was replaced by `is_produced`
   emptiness checks plus `DeliveryLedger` delivery markers. The reason: an obligation and its
   product are the same data, and `take()` would remove what downstream code needs; moreover, 11
   IrGeneration obligations take the form of “hand the complete `&TypeCheckResult` to ir_gen,” so
   they cannot be taken field by field.
3. The sketch's signature `pub fn assert_drained(&self) -> Vec<Diagnostic>` → actual
   `State::assert_drained(&mut self)`: conclusions are written to `DriverOutcome.obligations`, and
   diagnostics are routed by `ProgramKind`: Check/Lsp use the per-file collection channel; other
   forms are routed by **severity** (from 4.3.2 onward W1090 is E level)—single-file uses
   `PipelineError::TypeCheck` (the external-emission arm at obligations.rs:654), while
   multi-file/embedded separately record an `OrchestratorError` failure (otherwise `result.errors`
   would have no consumer). The reason: returning `Vec<Diagnostic>` would lose form-specific
   routing—check diagnostics must remain attributable to individual files.
4. The first tier of the three-tier table changed from “the obligation is read by its declared
   consumer” to “a delivery marker exists”; “marker ↔ actual read” is delegated to the static gate
   (criterion 2 in part V).
5. The second tier's “raise to E in strict mode” **did not use a strict switch**; it was replaced by
   **raising the same code to E in 4.3.2** (it is raised even without a strict switch, because zero
   emission in the healthy state is sufficiently safe, R4).
6. The static-gate criterion was upgraded from “a field appears at least twice but has no read in a
   third file” to the four criteria in part V.
7. The two additional tiers not present in the sketch (S1 and the skip exemption) are described in
   part II.
8. The single test name `test_obligations_drained` mentioned in the S1/S4 table was actually
   implemented as **20 test cases** in `src/driver/tests/obligations.rs` (first an `#[ignore]`
   skeleton, then turned green; red-state record: after removing the sole settlement point,
   `pairs: 0` and six failures). The S1/S4 rows have been synchronized with the actual file.

**VII. Implementation record for 4.3.2 (severity assignment + gate hardening)**

- **Inputs for field-by-field review**: `ObligationSettlement.drained_kinds` (the obligation kinds
  actually drained in the current run, available per run) and the five counters (the conservation
  identity in part II); together with the audit surface `findings`, these establish the fact of
  “whether this field has been consumed by any entry point.”
- **Severity: raising the same code to E has been implemented** (user decision A on 2026-10-13; see
  the final-state record in part III). Implementation: explicit `.severity(Severity::Error)` in
  `to_diagnostic`; the external-emission arm routes by severity into the error channel. Mutation
  evidence: removing any delivery marker causes that form's compilation to fail, and `check` to exit
  nonzero (`error [W1090]`); after restoration, the healthy state emits nothing (corpus 342/342,
  zero changes). Locale text explicitly states that the code is in the W family while its emission
  severity is error.
- **Gate hardening (F1/F2, both implemented)**:
  - **F1/R2 anchor validation**: the gate now parses `file:line` anchors in **non-obligation
    registration reasons and red-list evidence**, validating that “the file is locatable (uniquely),
    the line number is registered, and the symbol immediately following the anchor really occurs in
    the anchored file”; an anchor pointing to a nonexistent symbol turns the gate red. Negative
    fixture `tests/baselines/obligations-gate/stale-anchor/` (one nonexistent symbol, one
    out-of-range line). Note: the red list is currently empty, so the criterion's actual application
    point is **non-obligation registration** and future evidence pointers (the same code path).
  - **F2/R3 reverse containment**: the gate prints “number of `TypeCheckResult` fields − number of
    obligations − number of non-obligation registrations = difference”; a nonzero difference turns
    the gate red. Negative fixture `unregistered-field/` (a new struct field not registered).
- **Informational item F3**: the `SkipReason::UpstreamFailed` exemption is unreachable in real entry
  points (a unit whose typecheck fails does not retain its `type_result`, so the obligation does not
  exist); this tier's semantics are pinned by a synthetic `State` test case, while the real
  end-to-end path covers only `ConfigDisabled` (t3 T06).

**VIII. Closing 4.3's second-level tasks (red list reduced to zero + obligation diagnostics
finalized at E severity)**

**8.1 Three implementation rounds (each corresponding to code file:line; this round only records
conclusions and does not change code)**

| Round                     | Conclusion                                                                                                                                                                                   | Code anchor                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 4.3.1 Ledger launch       | `State::assert_drained()` is the sole settlement point; 13-entry obligation inventory + delivery markers + three-tier settlement; audit surface `DriverOutcome.obligations`                  | Call site `src/driver/mod.rs:110`; settlement `src/driver/obligations.rs:577`; external emission `:654`; seven delivery markers `src/driver/arms.rs:554/:672/:726/:781/:842/:936/:1221`                                                                                                                                                                                                                                                                                             |
| 3.4.4 Cleanup             | `variant_ctor_calls` field deleted—the declared responsibility is fulfilled equivalently by in-place AST-shape detection on the IR side                                                      | `src/middle/core/ir_gen.rs:7448` (`detect_variant_ctor_call`), `:7496` (call site)                                                                                                                                                                                                                                                                                                                                                                                                  |
| 3.4.5 Cleanup             | `method_overload_ir_names` cross-stage mirror deleted (in-phase candidate-name table + `overload_resolutions` retained)                                                                      | Decision consumption point `ir_gen.rs:380/:7632/:7705`; definition-side `method_def_ordinals` `:1828`                                                                                                                                                                                                                                                                                                                                                                               |
| 3.4.9 Cleanup             | `interface_impl_registry` reclassified as an **in-tree fact**: delete the “mirror for middle/LSP consumers” declaration and retain in-phase consumption; obligations 14 → 13, red list 1 → 0 | Declaration carrier `src/frontend/core/sema/types.rs:52` (field declaration line; its doc comment is at `:47-51` in the same file, rewritten by decision A); in-phase consumption `src/frontend/core/sema/operator_interfaces.rs:623`, seven locations in `src/frontend/core/sema/inference/expressions.rs` (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), `src/frontend/core/sema/checker.rs:214` (read-only accessor at `:214-217`); registration `src/driver/obligations.rs:150` |
| 4.3.2 Severity assignment | **Same code raised to E**: explicit `.severity(Severity::Error)`, code remains W1090; external emission routes into the error channel (first failure takes priority)                         | `src/driver/obligations.rs:450` (severity), `:676-699` (E-level branch); code-family/severity decoupling is recorded in `src/util/diagnostic/codes/w1xxx.rs:26-36`                                                                                                                                                                                                                                                                                                                  |

**8.2 Closing conclusions**

- **Red list reduced to zero**: the number of entries in `INVENTORY`
  (`src/driver/obligations.rs:201`) whose `red_list` is `Some` equals **0**
  (`git grep -c 'red_list: Some' -- src/driver/obligations.rs` → 0). The mechanism is **retained**:
  `RedListEntry` (`:120`), `Obligation::red_list()`, the gate's criterion 4 stale detection, and the
  `stale-red-list` fixture; the gate prints “red list: 0 entries—cleanup complete.”
- **Final severity of obligation diagnostics is E**: W1090's **code number and W-family membership
  remain unchanged**, but its emission severity is `error` (final D5 state, user decision A on
  2026-10-13). This is a **D59 D-class breaking item** (changes externally observable behavior) and
  is recorded in both part III of this section and the “Emission channel” section of RFC-013; **zero
  emission in the healthy state ⇒ no impact on existing corpora or user programs** (corpus 342/342
  “difference: empty,” IR snapshots with zero drift; t11 independent verification and t12 review
  each reconfirmed this).
- **Field census is closed**: the field set of `TypeCheckResult` = obligation inventory ∪
  non-obligation registry (8 entries, `src/driver/obligations.rs:150`, each with a measured
  consumption-surface reason); gate F2 explicitly prints the difference (currently
  `21 - 13 - 8 = 0`).
- **No unimplemented promises are retained**: all hardening items recorded in this section have been
  **implemented** (F1/F2/F4/F5; see parts V, VII, and VIII). The only two items not closed are the
  **known boundary** in 8.4 and t7 F5 after conversion to an issue; neither is an unimplemented
  criterion of this mechanism.

**8.3 Disposition status of findings from each acceptance/review round**

| Source        | Finding                                                                                                                                                                                     | Status                                                                                                                                                                                                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| t3 F1 / t4 R2 | Red-list evidence is a plain-text pointer, so removing the alternative consumer leaves a silently stale entry                                                                               | **Implemented**: gate F1 anchor validation (file locatable + line registered + symbol anchor, `scripts/ci/check-obligations.py:251`); negative fixture `tests/baselines/obligations-gate/stale-anchor/`                                                                               |
| t3 F2 / t4 R3 | Gate criterion 1 lacks reverse containment, so adding a field without registration silently passes                                                                                          | **Implemented**: F2 explicitly prints the difference (`:577`) + F4 declaration-line reconciliation (`:455`) + F5 range reconciliation; negative fixture `unregistered-field/`                                                                                                         |
| t4 R4         | The W-only versus raised-to-E policy was not recorded                                                                                                                                       | **Implemented**: parts III and VII of this section + RFC-013 “Emission channel” + W1090 help and error_output examples in six `locales/*.json` files                                                                                                                                  |
| t7 F5         | Dead-code analysis miscounts references to overloaded methods (a legal overload is falsely reported as `W1005`)                                                                             | **Converted to issue `#450`**, assigned to WBS **4.9 Correct Reference-Pool Implementation** (registered in the 4.9 row of `docs/src/dev/architecture/09-execution-wbs.md`); outside this second-level task                                                                           |
| t11 F7        | Under the gate's `--root` mode, F1 does not cover anchor commitments in prose comments at module headers                                                                                    | **Known boundary** (see 8.4)                                                                                                                                                                                                                                                          |
| t11 F8        | Validator-side self-record: mutation-driven verification once wrote to the main repository by mistake (cleared immediately with `git restore`; affected-round output invalidated and rerun) | Informational (not a deliverable defect)                                                                                                                                                                                                                                              |
| t11 F9        | The main repository's intermediate state (unstaged files made this document's table header differ from `INVENTORY`) triggered a red gate                                                    | Informational / resolved: the frozen commit passes in a self-consistent state; “directly committing an intermediate state turns the gate red” is precisely F2/F4's intended behavior                                                                                                  |
| t12 F12-1     | This document gave the struct range as `16-73`, but the actual range was `16-76` (t9 added three comment lines without mechanical reconciliation)                                           | **Implemented + mechanized**: range corrected to `16-76`, and new gate **F5** added (range anchor; an error turns the gate red); related numbers were aligned by grep (`17` → `20 test cases`; `16 span-keyed fields` → 13)                                                           |
| t12 F12-2     | Settlement in multi-file form once overwrote the first failure (the type error in `zzz.yx` was replaced by W1090)                                                                           | **Fixed** (the captain amended the commit message to explain this): the `failure.is_none()` guard at `src/driver/obligations.rs:686`; the regression was caught by the **existing pinned test** `test_driver_run_multi_file_proof_error_yields_to_typecheck_error`, not by a new test |

**8.4 Known boundaries (registered items, not unimplemented promises)**

- **F1's scanning surface**: anchor validation covers only text in **registered
  entries**—non-obligation registration reasons (`NON_OBLIGATION_FIELDS`) and red-list evidence.
  **Anchor commitments in prose comments at module headers are not within the scanning surface** (no
  currently registered entry is affected). If anchor commitments are later written in module
  headers, **human review must assume responsibility**, or F1's scanning surface must be
  expanded—one of the two, with no default assumption that nobody owns it.
- **The gate's static boundary**: collection-level validation of delivery markers resides on the
  static side (criterion 3), and removal of an individual arm is covered by **runtime
  settlement**—the static + runtime two-layer design is intentional, not a gap (t11's M11A/M11B/M11C
  mutation verification covered both directions).

#### Landed Form of Cross-Layer Contract Keys (`PlanId`)

The two span-keyed obligations (`release_plan` / `overload_resolutions`) have been converted to
**structural-identity keys** (`PlanId`) in accordance with RFC-039 **D20**. This section records the
implementation form, criteria, classification basis, and known boundaries. Definition lines are
still reconciled by gate **F4** (the line numbers in the table above are current code facts).

**I. Implementation form (carrier choice A: `PlanId`)**

The key is a **structural identity** carried with AST nodes, rather than a positional coincidence
produced by having both sides compute spans separately. `PlanId` (`src/util/plan_id.rs`, a monotonic
`u32`, unique within a compilation unit, with `UNPLANNED = u32::MAX` for synthetic nodes outside the
parser) is issued by the **sole allocator**, `ParserState::alloc_plan_id`. It has two carriers:
`Stmt.plan_id` (statement identity → ownership of the release plan and its consumption) and
`Expr::Call.plan_id` (call-site identity → production and consumption of overload resolutions).
`Expr::call` is the repository's only call-expression constructor, and all synthetic calls outside
the parser are recorded as `UNPLANNED` (**must not be consumed**; see part II).

- `release_plan`: `drops` is a `HashMap<PlanId, Vec<String>>` (in `layers/ownership.rs`), with the
  sole consumption entry point `ReleasePlan::consume(stmt)`—**reading and accounting occur in the
  same call**; `ir_gen.rs:360` reads it and `:3103` uses it (statement identity is provided by
  `walk_stmt`'s set/restore operations + the CFG-node-to-statement-identity table; a scope-exit Drop
  belongs to the last statement in that scope).
- `overload_resolutions`: `OverloadResolutions` (table and consumption ledger **in one object**),
  produced at `inference/expressions.rs:4550` (written by call-site `PlanId`; dispatch transparently
  passes it from `Expr::Call { plan_id }`), consumed at `ir_gen.rs:7697` (with bindings) / `:7772`
  (without bindings) through `OverloadResolutions::get` (a hit is accounted for).

**II. Consumption-reachability settlement (reuses the 4.3 ledger; no second mechanism)**: the
consumption ledger is a **single implementation**, `ConsumptionLedger<K>`
(`src/util/consumption.rs`), with one instance held by each of the two tables. When
`generate_module_ir` returns successfully, both ledgers are marked as having “completed one full
pass” **at the same point** (`ir_gen.rs:1095` for the release plan / `:1097` for overload
resolutions). The three-state mapping is unique (`consumption_state` in
`src/driver/obligations.rs`), and the sole settlement point connects one row for each of the two
obligations—a nonempty set difference produces an **E-level W1090** (same code raised to E; policy
in part III). The exemption criterion is attached to the **ledger's own completion marker**, not to
whether `unit.ir` exists, so the Check form's consumption of IR does not constitute an exemption.

**III. D59 classification basis (class C, red before green)**: before this change,
`Type.method(positional argument, name = value)` **silently returned the wrong answer** (measured:
`r: Int = t.pick(1, a = 2)` compiled cleanly and printed `1` rather than `20`—the selected binding
was discarded, and resolution fell back to the last binding in definition order); afterward, the
same program fails at compile time with `error [W1090] ... produced key was not consumed`. The fix
deliberately uses a **loud failure** rather than “put the resolved name into a call with named
arguments”: the latter would discard named arguments and merely replace one silent failure with
another (final-state semantics: [09](./09-execution-wbs.md) §3.14 / issue #452). In addition, `Drop`
instructions are no-ops in the interpreter (`src/backends/interpreter/executor/ops/control.rs` has a
wildcard arm that only calls `advance()`), so migrating the release-plan keys does not change
runtime behavior—the empty differential across 342 corpus files is direct evidence.

**IV. Criteria and evidence**: the D41-style criterion `test_release_plan_spans_consumed` (settled
by `PlanId`) and the new `test_overload_resolutions_consumed` (per-file lex→parse→typecheck→ir_gen
over the corpus; **the set difference must be empty + the evidence surface has a floor**: number of
files that produced a resolution `≥ 1`, number of genuinely consumed entries `≥ 2`, no allowlist).
Nine pinned cases cover the resolution forms in
`src/frontend/core/sema/tests/overload_resolutions.rs` (expected return / positional argument /
type-body binding / `?` operand / purely named / positional + named / ambiguous / variant
construction / unallocated identity). Mutation-driven verification: shifting a consumption key by
one position ⇒ red criterion + real program `error [W1090]` + corpus-gate difference; restoring it
turns the gate green again. Gate values: `check-obligations.py` PASS, corpus differential empty
across 342 files, `cargo test --lib` 2712 passed / 0 failed (zero IR-snapshot drift).

**V. Known boundary (registered item, not an unimplemented promise)**: the **unbound consumption
point** at `ir_gen.rs:7766-7790` is **unreachable under the current corpus and test surface**
(method declarations uniformly go through `register_type_bindings` and then the bound consumption
point), so the correctness of keying in that branch has **no red state that can falsify it**. The
reason for retaining it is that it is the symmetric branch of the bound path; deleting it would
rewrite the “method call without `type_bindings`” form into silence. This is recorded by independent
verification (t5 F-1) and review (t6 F2), and **no new task is opened**.

### 3. Unified Driver: A Single `dispatch`

```rust
// src/driver/program.rs
pub enum ProgramKind {
    SingleFile,        // Pipeline::run / run_file / build_bytecode
    MultiFile,         // compile_project
    Check,             // check_project / check_files_with_diagnostics
    Lsp,               // analyze_source_in_project (LSP within a project, results filtered to the target file)
    Embedded,          // compile_embedded_module (embedded std)
    WasmPlayground,    // compile_playground in wasm/src/lib.rs — the fourth caller of the single-file path
}

pub enum Aggregation { FailFast, CollectAll }

pub struct Program {
    pub kind: ProgramKind,
    pub units: Vec<Unit>,
    /// May only come from one of the 6 predefined combinations in `ProgramKind::stages()`
    pub stages: &'static [Stage],
    pub aggregation: Aggregation,
    pub config: CompileConfig,
}
```

**`stages()` may only return the six predefined combinations above** (one per `ProgramKind`);
callers cannot freely pass an array. This is the key constraint preventing the `Program` abstraction
from degenerating into a “free parameter that can accept anything,” and is asserted by
`test_program_stage_coverage`.

```rust
// src/driver/mod.rs
pub struct Driver { config: CompileConfig }

impl Driver {
    pub fn run(&mut self, program: Program) -> Result<CompilationResult, DriverError> {
        let mut state = State::new(program);
        for stage in program.stages() {
            // Topology determines skipping, not the stage's return value
            if !state.deps_satisfied(stage) {
                state.record_skipped(stage);   // Must produce a diagnostic; see below
                continue;
            }
            match stage {                            // Exhaustive match
                Stage::VendorConsistency => { self.vendor_consistency(&mut state)? }
                Stage::Discovery         => { self.discovery(&mut state)? }
                // … all 12 arms; none may be omitted
            }
            if state.should_abort() { break }
        }
        state.obligations.assert_drained();           // Sole settlement point
        Ok(state.into_result())
    }
}
```

#### Landed Form of `Driver` (Equivalent to the Sketch, with Fields Reassigned)

The fields and channels are reassigned relative to the sketch, with equivalent semantics:

1. The three-state §4 `StageOutcome` is not returned by stage arms. It is expressed through `State`
   failure markers + `Aggregation` gating (Continue / Warn / Abort semantics are unchanged, avoiding
   boilerplate return values in every arm).
2. `Driver` has no `config` field—the sole source of configuration is `Program.config` (the
   criterion in §5, “Avoid mutable global state in Driver,” covers the sketch's field).
3. In 4.1.3, `Skipped` diagnostics are recorded only in the internal `DriverOutcome.skipped` ledger
   and are not emitted externally—the zero-diff criterion in S2, “Deliberately fix no bugs,”
   requires this. External emission will accompany the 4.3 obligations ledger.
4. The visibility of the `proof_execution` module is relaxed to `pub(crate)`: the driver arm is the
   only new caller (L1→L2 is an allowed direction). The existing orchestrator call sites will be
   reconsidered after they move during 4.2.
5. In the multi-file form, ProofExecution is an independent stage and runs **after all
   typechecking** (A1, user decision on 2026-10-09): `compile_project` originally interleaved proof
   within the per-file typecheck loop (file N's proof ran before file N+1's typecheck). For a single
   failure, the two are byte-for-byte identical; in the multiple-failure scenario “file 1 proof
   failure + file 2 typecheck failure,” the first reported error changes from the proof error to the
   typecheck error (pinned by a test).
6. `DriverOutcome` carries products through channels determined by `ProgramKind`: `result` (pipeline
   contract) / `module` + `failure` (orchestrator contract, 4.2.1)—the external error contracts of
   the entry points (`PipelineError` / `OrchestratorError`) are not types that Driver can unify.
7. The Check channel is implemented (4.2.2): `DriverOutcome.check_diagnostics` carries per-file
   diagnostics (every discovered file has an entry; clean files have an empty Vec—the existing
   `check_project` contract). Discovery products are expanded to a “file set + `used_by` edge set +
   shadowing events” triple stored in State (the MultiFile form has no downstream consumer, so it
   records but does not externally emit them); check-path per-file parsing is reduced from two
   passes to one according to the C3 topology.
8. The Lsp form is implemented (4.2.3, file-source routing decision, user ruling on 2026-10-09):
   Parse failures for files on disk use Check's option B (collection + exit from the compilation
   unit—both sides degrade consistently); parse failures in edited buffers retain a partial AST and
   continue to typecheck (editor philosophy—an intermediate typing state should not make semantic
   functionality disappear). The Discovery arm preserves buffer source over stale on-disk content
   for LSP. Typecheck under Lsp checks only the target file (other units exist solely to provide
   signatures through the registry). Within-file diagnostic ordering is normalized for LSP as well
   (typecheck diagnostics → W-code warnings → proof errors). The old behavior—where an unrelated
   disk file's parse error caused LSP to hard-abort and the handler silently fell back to the
   single-file path—is fixed by this step.
9. The Embedded form is implemented (4.2.4): `Program` gains a `shared_registry` field—the embedded
   std module is a child compilation, and the registry is an **input**, not a product
   (`EMBEDDED_STAGES` has no Registry stage). Issue #94's SymbolTable-sharing contract is thus made
   explicit in the program declaration rather than depending on “the caller remembers to pass the
   same registry.” The error-path text changes from `<std.test> (embedded std)` to the unit virtual
   path `<std/test>` (compiler-internal error surface only, with no pinned test). All four
   orchestrator entry points have now moved to Driver.
10. Standalone check is unified (4.2.5, decision A + IR-stage decision, 2026-10-09): The Check form
    faithfully carries single-file semantics for programs without a project root—the warning surface
    covers only the entry file (neighboring files receive only errors, preferring omission over
    false positives); relative `use` is resolved relative to the importer's directory (aligned with
    rustc's single-file mod behavior). The CHECK stage table adds GlobalSlotAlloc + IrGeneration:
    the old standalone path (the full pipeline) already ran IR generation, and E3019/E1014/E1015
    etc. are produced only by ir_gen (confirmed by runner gates). IrGeneration in the Check form
    performs checking only and does not consume IR; the Script/Bin distinction is represented by the
    None/Some value of `module_key` (the existing E3023 switch, ir_gen.rs:1660). Monomorphization is
    not included in CHECK (it produces only resource-limit/internal errors, with no corpus
    dependency). **〔Withdrawn after empirical verification on 2026-10-10 by 3.4.8〕**—the claim of
    “zero corpus dependency” was merely an evidence blind spot caused by the corpus lacking
    pathological-recursion fixtures; E3005 is the sole compile-time defense for such programs. See
    note #14. An accompanying fix addresses a latent defect: the Registry arm's repeated
    registration harvesting for embedded std units overwrites the native half already merged through
    `with_std()` (false E1043)—embedded units now skip duplicate registration.
11. The LSP single-file fallback is unified (4.2.6): the manual lex→parse→check_module_collect_all
    sequence in `run_diagnostics` is deleted and replaced with
    `Program { kind: SingleFile, aggregation: CollectAll }`—LSP and CLI now use the same Driver. In
    the SingleFile+CollectAll form, Parsing collects all parse errors and retains a partial AST to
    continue typechecking (the editor philosophy extends the 4.2.3 decision; the stage is not marked
    as failed, because topological skipping would prevent typecheck from ever running); Typecheck
    dispatches the `check_module_collect_all` free function. The LSP single-file path now covers
    proof (E4018), W-code warnings (W1001–W1005, pinned by tests), and IR-level errors; lexical
    failures now report real diagnostics (the old synthetic “E0001 lexical error” text disappears
    with the sequence—the real diagnostic carries an exact span, with no information loss).
12. `check_module` / `check_module_collect_all` verified line by line (4.2.7, mandatory C5 item):
    the two entry points had already converged—both the mod.rs layer and the checker layer use a
    single `check_module_inner(ast, env, collect_all)` / `check_module_impl(module, collect_all)`
    boolean; the only divergence is `init_body_checker(collect_all)` → `set_collect_all_errors`,
    with pass-3 and drain modes both running and the difference carried by whether
    `collected_errors` is empty; statements.rs has five collection points (function
    body/use/for/block/while). Verification uncovered and fixed a duplicate-diagnostic defect:
    collection sites put the first error into both `collected_errors` and the `Err` return channel,
    and pass-3's `add_error` for `Err` produced two identical diagnostics with the same code, span,
    and message (up to three for nested cases). Two independent mechanisms were also found:
    annotation validation's signature parameters and the overall annotation were both visited
    (E1003/E1103), and the ownership layer emitted twice at the same point (E2014/E2018). The fix is
    at the module-result boundary: deduplicate by `(code, span, message)`—diagnostics are positional
    facts, and duplicates carry no information. Duplicate copies were removed from 63 corpus
    entries, with zero drift in the run list and exit code (the apparent “duplicate” in
    borrow_conflict_err is an artifact of the baseline triplet format not containing column
    numbers—the two E2018 diagnostics are legitimately in different columns).
13. The wasm playground is implemented (4.2.8): `run_code`/`test_compile` construct
    `Program { kind: WasmPlayground }` + Driver through `compile_playground`—the `Compiler` wrapper
    no longer handles it. Error text is byte-for-byte aligned with the old `CompileError` Display
    prefix (`Parse error:`/`Type error:`/`Internal error:`), producing zero visible difference in
    the playground UI. WasmPlayground shares SINGLE_FILE_STAGES + FailFast with SingleFile (the
    existing 4.1 declaration, now with a real production source).
14. Multi-file monomorphization and CHECK stage-table corrections (3.4.8, user decision on
    2026-10-10, **partially withdrawing note #10's mono exclusion**). Empirical evidence disproves
    “mono produces only resource-limit noise”: pathological generic recursion (`f(x)=f([x])`) causes
    the compiler process to overflow the stack on the multi-file path without mono (0xc00000fd—the
    interpreter recurses in Rust, with no graceful runtime error); the mono depth gate is the only
    compile-time defense. The standalone-check exclusion decision caused a silent coverage
    regression, because standalone check previously used the full pipeline and therefore had mono
    (“zero corpus dependency” proves only that the corpus lacks pathological fixtures). The
    “type-erasure fallback” assumption was invalidated by the RFC-033 reflection
    decision—`^^List(Int)` needs the real identity of an instantiated type, so monomorphization is
    the foundation of reflection, not an optional optimization. Four design points: ① typecheck
    produces an instantiation request for qualified calls (`lib.f(x)`, FieldAccess form), with
    `generic_id` set to the qualified name, sharing the merged IR's namespace (currently only bare
    Var is recognized, expressions.rs:2455); ② `Stage::ALL`'s topology is changed so Linking
    precedes Monomorphization, and the MULTI_FILE stage table gains Monomorphization at the end—it
    consumes merged IR and aggregates requests from all units (qualifying the deferred bucket's
    `containing_fn`), elevating mono from a single-module pass to a whole-program pass; the
    single-file stage table remains unchanged (no Linking; the subsequence property is preserved,
    with zero IR-snapshot drift); ③ CHECK gains Linking (pure merging—E3020 entry validation remains
    in RoleClassification to avoid duplicate reports) and Monomorphization (checking only, without
    consumption, like IrGeneration in the Check form), two stages; ④ resource protection now covers
    cross-unit recursion through whole-program BFS. The `Monomorphizer` itself is unchanged (its
    contract for consuming ModuleIR + the request set happens to match the merged-IR form).
15. 3.4.8 R1 (①) implemented (2026-10-10, a9438007). Qualified-call instantiation collection per the
    #14 design: `ExpressionInferrer` receives the module-qualified key table (registered through the
    three `use` arms—ordinary / alias / item-by-item alias, with only SubModule-class exports), and
    `callee_generic_name` obtains a uniformly qualified name through the same qualified-name
    concatenation as the merged IR (implementation of the concatenation is in
    `frontend::module::symbol`); the qualified-call first path tightens the arity criterion (when
    the parameter table cannot be resolved, it falls back to the second path and obtains actual
    arguments by signature, avoiding false E3018 reports from cross-module functions with identical
    names). During implementation, three asymmetric defects were empirically identified in the mono
    side and fixed in the same round: (1) The deletion key (generic-name set) and rewrite key
    (`containing_fn` + name + span triplet) have mismatched granularity—a site whose actual
    arguments cannot be resolved degrades to a symbol request in the deferred bucket; if the
    containing function is not generic, the bucket never drains, yet the original has already been
    deleted by name → dangling call (empirically confirmed by runtime E6006 at `list_ops.yx:53`).
    The fix restores the gate `restore_generics_with_uncovered_call_sites`, using
    `build_call_site_map` as the single source of truth to determine coverage; uncovered sites
    retain their originals. (2) Nondeterministic function-table ordering caused by `HashSet`
    iteration order in the restoration section (t2 review F1) → changed to `Vec`, sorted by name,
    making output byte-for-byte reproducible. (3) Non-rewrite forms TailCall / MakeClosure continued
    to look up mapping keys as before (despite the comment claiming conservatism) → a single-point
    `call_form_is_rewritten` decision now treats every non-rewrite form as uncovered. Each issue has
    a pinned test (red-state empirical discrimination before the fix). The corpus differential
    baseline was regenerated in the same commit, changing exactly one line (remove_at frame
    completion `(int64)`). **Commit-strategy note**: when typecheck collection and the mono fix were
    split into two commits, the staging tree containing only the former triggered a `stdlib_docs`
    failure against a pre-existing HEAD defect (`list.is_empty([])`, the same E6006 family)—the two
    halves are each the other's prerequisite for a green result, so they were combined into one
    atomic commit.
16. Five decisions registered on 2026-10-10 (after R1 closure): (1) **D2 decision A**—user-module
    exports carry `generic_fn_type_params_snapshot()` through `Export.type_params`, mirroring the
    std path (`yx_sources.rs:62/108`): the declaration name becomes the authoritative source for
    qualified-call monomorphization, while signature-based inference is degraded to a fallback
    (included in R2 scope). (2) **HKT declaration side live, call side broken** (type-argument
    inference E1002 / explicit type arguments E1010) is registered as WBS 3.5 (three third-level
    tasks). (3) **Deferred buckets in non-generic containers never drain** is included as an
    acceptance sub-item of 3.4.8 ②: the bucket must drain or fail loudly and must never silently
    fail to specialize. (4) **Closure variables called by name fail at runtime with E6006** is
    registered as WBS 3.6; the semantics (i) support indirect calls / (ii) reject at compile time
    have been decided in favor of **(i)**: indirect calls are supported—the `CallDyn` mechanism
    already exists (`ir_gen.rs:7945`, closure-expression path); what is broken is that a `Var`
    callee is downgraded to a `Call` by name, even though typecheck already accepts such programs.
    (5) **Trade-off criteria are fixed**—a proposal may be rejected only on correctness and
    readability grounds; “large change surface / introduces a new mechanism / high cost” do not
    constitute rejection reasons. Record these in part two of `coding-rules.md` and the HOWTO
    self-check list. Trade-offs requiring a user decision must follow all four items in `AGENTS.md`,
    “Requesting a user decision (mandatory)” (situation + evidence / pros and cons for each option /
    explicit recommendation + cost / explicit identification of breaking changes).
17. 3.4.8 ② implemented, with the F1 root cause (2026-10-11, 375789d2 + d922a551). ② follows the #14
    design: `Stage::ALL` is changed so Linking precedes Monomorphization, and the MULTI_FILE table
    appends mono. The Linking arm aggregates whole-program requests and qualifies `containing_fn`
    **before taking each unit's IR** (otherwise the deferred-bucket keys and merged IR do not share
    a source, and the bucket never drains). **① Closure (D2 decision A)**: user-module exports carry
    the declaration-time type-parameter snapshot through `Export::type_params`, mirroring the std
    path (`yx_sources.rs:62/108`). **During implementation, the following existing defects were
    empirically identified and fixed in the same round**: (a) **F1**—`qualify_names` rewrites only
    function bodies and never visits `ir.init`; in multi-file programs, function definitions are
    qualified while module-level calls remain bare names → runtime E6006 (**reproduces even without
    generics**, so it is unrelated to generics). The fix makes init reuse the same
    `rename`/`aliases` and the same `rewrite_call_names`. (b) On the mono side, the “whole-program
    unique suffix” heuristic and unmatched silent `continue` → remove the heuristic and change
    unmatched requests to a **loud E3018** (silent ambiguity misrouting is worse than
    non-resolution). **Independent verification caught and fixed a regression**: t6 found that a
    named import `use lib.{pick}` followed by a bare-name call was falsely rejected with E3018 (the
    IR instruction name is the alias-qualified name, while the request name is bare; the aggregation
    side qualified only by unit key) → fix the aggregation side to call ir_gen's **direct**
    `import_aliases_from` and `resolve_call_target` (extracted as a single public point, with one
    producer and one consumer), and pin both named-import forms with a matrix of tests. **Record**:
    blank `DefId` values in the init section are empirically a “consistency blank” rather than a
    live defect (codegen's name fallback can resolve them; all four init-call forms execute
    successfully); this is registered as WBS 3.7.4 to close the “function bodies use def, init
    relies on names” policy split.
18. Closure of the init-section DefId policy split (3.7.4, 2026-10-11, 38bd4b9e): `assign_defs` is
    extracted into the single-point `resolve_static_targets` (Call/TailCall string operands +
    MakeClosure), and function bodies and `ir.init` share both the implementation and the `resolve`
    closure; regenerating 208 IR snapshots changed only 309 `(def=_)`→`(def=dN)` pairs (other-lines
    0; no `(def=_)` remains anywhere in the tree's init sections). Codegen's primary DefId path and
    the name-fallback path produce identical translation results and execution values item by item
    (all four init-call forms measured). The corpus baseline has zero drift; the probe flips and is
    strengthened under the new policy (identity + exact index + execution value; an init section
    that fails to cover a definition turns it red). **Correction (2026-10-11)**: the commit IDs
    above were rewritten by `git pull --rebase`—the original b554497b/e60dcc87/b7ac7396 correspond
    respectively to 375789d2/d922a551/38bd4b9e after rebase; the pushed dev history uses the new IDs
    (the old IDs were local temporary IDs and never entered the remote history).
19. 3.4.8 ③④ implemented and verified (2026-10-11, 8ecf56f93). (③④'s design basis is in #14; ②'s
    implementation is in #17, and this entry closes it.) **Implementation**: the `CHECK_STAGES` tail
    = `…IrGeneration → Linking → Monomorphization`; Check's `Linking` performs pure merging only
    (request aggregation + `link_module_irs`), with the entire entry-validation block left to
    `RoleClassification`; after `ir_generation_check` generates `us.ir`, it is retained in memory
    only; mono failure enters the Check collection channel, while MultiFile retains `fail_with`;
    `into_outcome` calls `take_check_diagnostics` before deciding failure (structural failures no
    longer clear already-collected diagnostics). **Verification**: four rounds of independent
    verification (t3/t4/t10 + a t5 cross-form matrix) and one review round (t6) all passed; the
    corpus differential was 340/340 line-for-line IDENTICAL, IR snapshots showed zero drift, and the
    test count rose from 2643 to 2656. **Existing gaps identified and fixed in the same round**: F1
    (in rootless multi-file check, request names and IR definition keys did not share a source →
    silent failure to specialize; see the implementation note in the 3.4.8 row of the WBS) — the fix
    makes the aggregation side perform an exact reverse lookup by the actual definition key
    (non-heuristic), with the first version using the actual definition key for an exact reverse
    lookup (`flat_defs`); **same-day correction**: this bridge was subsequently deleted during
    regression fixing; the root cause was instead addressed by decoupling `module_key`'s dual use
    (`script_mode`), so all three share the same source: `{unit key}.{name}`. The localization and
    fix for this regression (the CI documentation-example gate had 10 failures across 258 blocks → 0
    failures) are recorded in the implementation note in the 3.4.8 row of the WBS. **Record
    (existing, not a regression from this round)**: E3005's help text does not match its
    resource-protection semantics; multi-file E3005 has a misaligned span label (reproducible with
    the HEAD binary); type-parameter position dependencies in the request-collection surface are
    recorded under the same family as 3.5.

20. 3.9.1 / 3.10.1 / 3.11.1 implemented, with the diagnostic surface closed (2026-10-12, 809b9b936 +
    8605a081b + two subsequent commits). **3.9.1 (execution-layer guard reachability)**: interpreted
    calls are changed to **explicitly
    stack-driven**—`CallStatic`/`CallVirt`/`CallDyn`/`Spawn`/`SpawnFromList` push frames and then
    return control to the outer `step_one`; frames carry `ReturnTarget{Host|CallerSlot|Discard}`,
    and on return write the result back to the caller's slot, with multiple call instructions
    continued through the frame's `pending_calls`. Baseline measurement showed that each interpreted
    call consumed 2,544 B of native stack, with the crash threshold at `count_down(394)` (1 MiB on
    the Windows main thread); after the fix, 20,000 levels of recursion run on a 512 KiB stack
    thread (approximately zero per level). The guard (`push_frame`) is therefore reachable from
    every entry point and every `max_stack_depth` setting. `ExecutorError::StackOverflow` now
    carries the actual limit (previously `util/diagnostic/mod.rs` always passed 0). **The original
    3.11.2 (deep-stack echo truncation) was merged into this task by user decision** (same file; the
    tasks cannot be separated by file): the echo now shows the first 16 frames + an omission count +
    the last 8 frames, with shallow-stack frames unchanged. **3.10.1 (no compile-time gate for
    native recursion, #447)**: first localize, then fix—the crash point was recursive
    `MonoType::type_name` (**328 B/level**, determined with an SP probe and an item-by-item critical
    threshold); the same path also contains derived `Clone` (~400 B/level), `substitute` deep
    copies, `type_name_hash` (164 B/level), and `collect_generic_type_refs`. After converting these
    four sites to work lists and removing one whole-request deep copy per level, pathological
    generic recursion with `mono.max_depth=5000` produces **E3005 (with the actual limit)** and no
    longer overflows the stack. **3.11.1 (task-boundary error-code fidelity, #448)**: the task
    result's error side is changed from a value to a **structured value**
    (`TaskResult = Result<SyncValue, TaskFailure>`, `TaskOutcome::Err(TaskFailure)`), with values
    restored across the boundary; messages for E6001/E6003/E6004/E6008 in tasks are word-for-word
    identical in Standard and Embedded modes. Two **pub API payload-shape changes** are marked
    `BREAKING CHANGE` in the commit. **Commit-strategy note**: 3.9.1 and 3.11.1 are inseparable at
    file granularity—`interpreter/executor/executor.rs` contains both the trampoline and the
    error-channel producer/consumer, while `TaskFailure` is defined in `runtime/engine.rs`;
    splitting them leaves code that does not compile (pre-commit compiles the staged subset and
    rejected the split twice), so, under the same policy as #15, they are combined into **one atomic
    commit**. **Known boundary and follow-up**: derived Drop (~75 B/level) ⇒
    `mono.max_depth ≳ 13000` may still crash; the E4012 (constant evaluation) gate currently rests
    on native recursion (about 3,696 B/level; the default 256 levels ≈ 924 KiB), with zero current
    call sites and therefore unreachable in production; future wiring must close the same family.
    The task interpreter in Standard mode uses the default `ExecutorConfig` ⇒ its E6004 limit is
    invariably 1024 (configuration propagation is registered as WBS 3.12, user decision B: a
    separate team); the test-runtime budget is tracked separately under issue #449 (a pathological
    fixture takes 76 s; clippy has two targets; commits run the full suite) and is outside this
    RFC's implementation scope. **Corpus directory stratification (same round, 8605a081b)**: the 212
    fixtures in `02-type-system` (78) and `06-compile-errors` (134) are split into 23 category-based
    subdirectories; the 88 IR snapshots are moved to mirrored paths; the corpus baseline is
    regenerated in the same commit (342 lines; independently recomputed and compared line by line:
    only the `file` field and two new changes), 41 snapshots are regenerated because the file-header
    paths become longer, and line-by-line inspection confirms **only span-offset changes** (zero
    differences after normalizing offsets away).
21. LSP semantic data pipeline unified (4.6.1, 2026-10-16). Diagnostics and semantic data are
    produced by the **same compilation**, and cross-file references within a project carry
    `resolves_to` pointing to the real definition—the old form triggered **two compilation passes**
    on didOpen/didChange: diagnostics used the unified Driver pipeline, while semantic data used a
    manual lex→parse→single-file typecheck in server.rs (with no module registry; project-level
    `use` resolution failed and reference events were not produced, so cross-file
    navigation/rename/find-references silently returned nothing—the silent failure registered as D55
    is closed by this task). **Implementation**: (1) `Export` carries `definition_span` (harvested
    from the AST identifier node by `extract_module_info`, with the same source and value as
    typecheck's definition event `def_span`; native std is always None), and `ModuleInfo` carries
    `definition_file` (filled by the Registry arm from `DiscoveredFile`); (2) while draining
    reference events, the checker redirects cross-file import-item `resolves_to` values from the use
    line to the actual definition location through `import_def_locations` (std imports are not
    registered and continue to resolve to the use line); (3) the checker's module identity changes
    from the unified `"<module>"` to the unit file path (this value is consumed only by the semantic
    data plane and has zero diagnostic consumers—confirmed across all four consumers of
    `env.module_name`); (4) `DriverOutcome` gains a `semantic_db` channel—CollectAll forms feed into
    it (Lsp target files regardless of diagnostic success + SingleFile fallback), and the Lsp arm's
    tail injects the top-level export-definition surface of non-target files from the registry
    (`external_definitions`, enabling navigation to files that have not been opened; type/submodule
    exports are not injected—typecheck-side type registration does not produce definition events,
    preserving the same gap on both sides); (5) orchestrator gains `analyze_source_in_project`
    (`analyze_source_in_project` delegates to it and takes only the diagnostic half); (6) the LSP
    side's `analysis.rs` single-compilation entry point replaces the manual pipeline
    (`update_semantic_db` in server.rs is deleted), and World keys are normalized to canonical file
    URIs (`uri.rs`: `path_to_uri(uri_to_path(u))` is idempotently normalized; drive-letter case and
    `%XX` encoding differences are normalized to the same key). **Incidental fix (D59 routing class
    B—old behavior silently did nothing, with no change to the outward behavior of any previously
    successful program)**: cross-file navigation/rename/find-references within a project changed
    from silently returning nothing to matching real definitions; on lexical errors, deleting
    semantic information in the old manual pipeline is replaced with retaining partial AST coloring
    (an extension of the 4.2.6 editor philosophy); when the target file has type errors, semantic
    data is no longer discarded along with `type_result` (coloring/navigation does not disappear
    during an intermediate typing state). **Pinned tests**: six at the driver level (target-file
    path key / cross-file resolves_to + external-definition-surface round trip / std-import fallback
    to use line / preservation for erroneous files / single-file fallback path key + error
    preservation), one LSP e2e test (red-before-green empirical proof—navigation previously returned
    None), and four URI-normalization tests.

**Migration method for the ten entry points (function by function)**:

| Entry point                                                               | After migration                                                                                                                                               |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Pipeline::run` (`pipeline.rs:154-173`)                                   | Only constructs `Program { kind: SingleFile }` and calls `Driver::run` (implemented)                                                                          |
| `Compiler::compile` (`compiler.rs:95`)                                    | Unchanged (already a stateless wrapper)                                                                                                                       |
| `compile_project` (`orchestrator.rs:131-167`)                             | Only constructs `Program { kind: MultiFile, aggregation: FailFast }` and calls Driver (implemented)                                                           |
| `check_project` (`orchestrator.rs:188-213`)                               | Only constructs `Program { kind: Check, aggregation: CollectAll }` and calls Driver (implemented)                                                             |
| `analyze_source_in_project` (`orchestrator.rs:239-276`)                   | Only constructs `Program { kind: Lsp }` and calls Driver; results are filtered to the target file (implemented)                                               |
| `compile_embedded_module` (`orchestrator.rs:999-1034`)                    | Only constructs `Program { kind: Embedded, units: [embedded] }` and calls Driver (implemented)                                                                |
| `lib::run_file`                                                           | Unchanged (delegates to `run_project` or `SingleFile`)                                                                                                        |
| `lib::run_project`                                                        | Unchanged (delegates to Driver)                                                                                                                               |
| Project branch of `lsp::handlers::diagnostics` (from `diagnostics.rs:11`) | Within a project, uses `analyze_source_in_project` (`Program { kind: Lsp }`); see the same file for the single-file branch (implemented)                      |
| `check_files_with_diagnostics` (`diagnostic/mod.rs:795-855`)              | The `standalone` branch is grouped by project root and uniformly routed through `Program { kind: Check }`; `check_single_file` has been deleted (implemented) |

**`check_project` and `compile_project` overlap by approximately 40% / differ by 60%.** The shared
parts are: vendor consistency checking, file discovery, `build_registry_from` (deleted on 2026-10-26
during zero-caller cleanup; the historical account is retained here), `all_method_bindings`, the
parsing loop, per-file checker assembly, and result handling. The divergent parts are items
2/3/4/5/7/8/9/10/11 in the 11-item table above. **This 40% shared skeleton is precisely Driver's
value range**—the divergent 60% consists entirely of “different stage sets” or “different
aggregation modes,” exactly the two differences that `Program`'s two fields can fully express.

### 4. Failure Semantics: `Continue` / `Abort` / `Warn`

```rust
pub enum StageOutcome {
    Continue,  // Stage succeeded; continue
    Abort,     // Stage failed; abort this compilation
    Warn,      // Stage had non-blocking problems; continue
}
```

**Key design decision: “skipping because an upstream stage failed” is not a stage return value.**

The reason is that skipping is determined by **topology**, not by the stage itself. If every stage
returned `Skipped`, information about “why did I not run?” would be scattered across 12 stages and
could not be centrally audited. Instead, `dispatch` determines this at the beginning of each loop
iteration according to dependencies:

```rust
if !state.deps_satisfied(stage) {
    state.record_skipped(stage);
    continue;
}
```

**`Skipped` must produce a diagnostic.** This rule directly addresses the flaw this document seeks
to fix—the current `if !proof_calls.is_empty()` at `pipeline.rs:187` is a silent “skip” that
produces no diagnostic, merely because the obligation happens to be empty. Once this rule is
established, every case of “Y did not run because X was not done” must be explainable.

Diagnostic text must distinguish three skip reasons:

| Reason                                                      | Text direction                                                                                                                       |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Caused by an upstream `Abort`                               | “Stage Y was not executed because upstream stage X failed”                                                                           |
| Caused by an empty prerequisite obligation                  | “Stage Y was not executed because there were no pending obligations (normal)”—**severity = Info, not included in the warning count** |
| Preconditions not met (e.g. `config.mono.enabled == false`) | “Stage Y was not executed because it was not enabled by configuration”                                                               |

The second category is critical: it distinguishes “normal skip” from “abnormal skip” in the
diagnostic stream without polluting `yaoxiang check`'s `warning_count` (the non-blocking contract
depends on this count at `diagnostic/mod.rs:637-641`).

### 5. Diagnostic Aggregation Modes: `FailFast` vs `CollectAll`

```rust
pub enum Aggregation {
    FailFast,    // Abort on the first error (compile paths)
    CollectAll,  // Collect all diagnostics (check / LSP paths)
}
```

| Mode         | Users                                                                                                                                                                             | Existing equivalent |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| `FailFast`   | `compile_project` (`orchestrator.rs:125-137`, returns `OrchestratorError::TypeCheck` on the first error), `Pipeline::run` (four early returns at `pipeline.rs:150/162/174/193`)   | Existing            |
| `CollectAll` | `check_project` (`orchestrator.rs:188-213`, via `Program { kind: Check }`), `analyze_source_in_project` (`239-276`), `lsp::handlers::diagnostics`, `check_files_with_diagnostics` | Existing            |

**`Aggregation` must be a field of `Program`, not a global Driver setting**—LSP serves both project
and single files in the same process, while CLI `run` and `check` are two independent invocations.
Placing it on Program avoids Driver holding mutable global state.

**Note the semantic difference between the current two typecheck branches**: `check_module`
(`orchestrator.rs:124`) and `check_module_collect_all` (`493`) differ not merely in “early return
versus not”—they are two different checker entry points. After unification, a single implementation
should be driven by the `Aggregation` parameter rather than retaining both functions (**this is an
item requiring additional verification; see “Known Limitations and Risks”**).

---

## Detailed Design

### Impact on the Type System

| Change                                      | Type-layer impact                                                                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New `driver/` module                        | **None**. It introduces no new type representation and does not touch `MonoType` / `PolyType` / `ir::Type`                                                 |
| `TypeCheckResult` → `Obligations` migration | **Field types do not change**; only ownership changes. `release_plan` remains `ownership::ReleasePlan`, and `proof_calls` remains `Vec<ProofFunctionCall>` |
| `Stage` / `Program` / `Obligations`         | **Entirely new types**, unrelated to the language type system                                                                                              |

**This document does not introduce a fourth type representation.** Convergence of the three parallel
type representations (`ast::Type` / `MonoType` / `ir::Type`) is in scope for
`03-type-unification.md` (RFC-039 routing table C).

**Ownership and stratification of obligation types**: what moves into the ledger is **settlement
responsibility**, not the module that owns the types. `ReleasePlan` remains defined in
`layers/ownership.rs`, `ProofFunctionCall` remains in `proof/`, and the other field types stay in
their original locations; `driver/obligations.rs` holds only the aggregate container and
`assert_drained()`. L3 consumers (for example, `ir_gen` reading `release_plan`) continue to receive
concrete field types through parameters and **must not `use crate::driver`**—consistent with the
driver reverse-dependency red line below.

**Dependency direction** (RFC-039 four-layer model): `driver` (L1) depends on the interfaces of
`frontend` (L2) / `middle` (L3) / `backends` (L4); **L2/L3/L4 must not depend on `use crate::driver`
in reverse**. The presence of `Driver` in a `TypeChecker` import is a violation, intercepted by
RFC-039's proposed `scripts/ci/check-module-boundary.py`.

### Runtime Behavior

| Scenario                            | Before                                   | After                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ----------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `yaoxiang run app.yx` (single file) | 5 stages                                 | Same 5 stages + `assert_drained()` settlement (**4.10.3 revision, 2026-10-15**: CLI `run` no longer uses this pipeline for standalone programs—it now uniformly uses `compile_project` (the MULTI_FILE stage table), with Script semantics driven by the rootless path; this row now describes only the `lib::run_file` / `Compiler::compile` library path)                                                                                                                                                                          |
| `yaoxiang run` (multi-file)         | No proof_execution, no W1001/W1002/W1003 | proof_execution was connected as a P3 stopgap; **the dead-code-family warnings and W1003 / W1004 / W1005 / W1006 now enter the MultiFile `run` path through the same criterion**—the multi-file `run` W-code set is normalized with single-file `check` (the `dead_code_analysis` arm dispatches by “non-pipeline channel”; Check / Lsp / MultiFile share the same implementation, with no second criterion; the FailFast branch of `typecheck_orchestrated` temporarily stores `result.warnings` for external emission by that arm) |
| `yaoxiang check` (multi-file)       | No proof_execution                       | Connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| LSP (within a project)              | No proof_execution                       | Connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Z3 not installed + single file      | `predicate.rs:35` **panics**             | Changed to `Abort` + E-level diagnostic (**this is a behavior change; see Compatibility**)                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Z3 not installed + multi-file       | Silently skipped                         | Same as above, unified                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |

The **only intentional behavior-breaking change** is replacing the `.expect()` at `predicate.rs:35`
with a returned diagnostic. This conforms to RFC-027 §8's positioning of “not binding to a specific
solver” and to the contract already declared in `backend.rs:60` (“callers should degrade
conservently”)—the current implementation contradicts its own contract documentation.

### Compiler Change List

**New files (6)**

| File                        | Contents                                                              |
| --------------------------- | --------------------------------------------------------------------- |
| `src/driver/mod.rs`         | `Driver`, `run()`, exhaustive `dispatch`                              |
| `src/driver/stage.rs`       | `Stage` (12 variants), `Stage::ALL`, `StageScope`                     |
| `src/driver/program.rs`     | `Program`, `ProgramKind`, `Aggregation`                               |
| `src/driver/obligations.rs` | `Obligations`, `assert_drained()`                                     |
| `src/driver/unit.rs`        | `Unit` (one for a single file / N for multiple files)                 |
| `src/driver/diagnostics.rs` | Cross-stage diagnostic aggregation, `Skipped` diagnostic construction |

**Modified files**

| File                                          | Line range                                      | Change                                                                                                                                                                                                                                                                                                                                                          |
| --------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/lib.rs`                                  | `24-36` (module declaration block)              | Adds `pub mod driver;`                                                                                                                                                                                                                                                                                                                                          |
| `src/lib.rs`                                  | `140-147`                                       | Changes `run_file` to construct `Program { kind: SingleFile }`                                                                                                                                                                                                                                                                                                  |
| `src/lib.rs`                                  | `154-167`                                       | Changes `run_project` to construct `Program { kind: MultiFile }`                                                                                                                                                                                                                                                                                                |
| `src/frontend/pipeline.rs`                    | `154-173`                                       | Replaces the `Pipeline::run` body with Program construction + Driver invocation                                                                                                                                                                                                                                                                                 |
| `src/frontend/pipeline.rs`                    | `275-278`                                       | Moves dead-code analysis out and turns it into the `Stage::DeadCodeAnalysis` arm                                                                                                                                                                                                                                                                                |
| `src/frontend/pipeline.rs`                    | `306-311`                                       | **Retains** `run_proof_execution`, moves it into `driver`, and uses it as the `Stage::ProofExecution` implementation                                                                                                                                                                                                                                            |
| `src/frontend/pipeline.rs`                    | `381-389`                                       | Moves monomorphization out and turns it into the `Stage::Monomorphization` arm                                                                                                                                                                                                                                                                                  |
| `src/frontend/module/orchestrator.rs`         | `131-167`                                       | Reduces `compile_project` to a Program constructor                                                                                                                                                                                                                                                                                                              |
| `src/frontend/module/orchestrator.rs`         | `188-213`                                       | Reduces `check_project` to a Program constructor                                                                                                                                                                                                                                                                                                                |
| `src/frontend/module/orchestrator.rs`         | `239-276`                                       | Changes `analyze_source_in_project` to use Driver                                                                                                                                                                                                                                                                                                               |
| `src/frontend/module/orchestrator.rs`         | `1374`                                          | Changes `compile_embedded_module` to `Program { kind: Embedded }`                                                                                                                                                                                                                                                                                               |
| `src/frontend/module/orchestrator.rs`         | `486-494`                                       | Makes the `check_module` / `check_module_collect_all` choice in `typecheck_with_registry_in` parameter-driven by `Aggregation`                                                                                                                                                                                                                                  |
| `src/lsp/handlers/diagnostics.rs`             | From `11`                                       | Changes the project branch to use `analyze_source_in_project` (`Program { kind: Lsp }`); deletes the manual stage sequence                                                                                                                                                                                                                                      |
| `src/util/diagnostic/mod.rs`                  | `565-619`                                       | Makes `check_files_with_diagnostics` uniformly use `Program { kind: Check }`                                                                                                                                                                                                                                                                                    |
| `src/util/diagnostic/mod.rs`                  | `795-855`                                       | After grouping, uniformly uses `Program { kind: Check }`; deletes `check_single_file`                                                                                                                                                                                                                                                                           |
| `wasm/src/lib.rs`                             | `30-36`, `42-51`                                | Changes `test_compile` / `run_code` to construct `Program { kind: WasmPlayground }` (currently reaches path 1 implicitly through `Compiler::compile_with_source`)                                                                                                                                                                                               |
| `src/frontend/core/sema/layers/predicate.rs`  | `34-36`                                         | Changes `.expect()` to return `SMTResult::Unknown` + a diagnostic (**behavior change**)                                                                                                                                                                                                                                                                         |
| `src/frontend/core/sema/checker.rs`           | `1303-1314`                                     | Changes the empty arm `ProofResult::Unproven { .. } => {}` to emit a diagnostic (**fixes the second silent discard point**)                                                                                                                                                                                                                                     |
| `src/frontend/core/sema/checker.rs`           | `TypeChecker::ownership_inputs` criterion point | Adds a warning diagnostic to the `unwrap_or_default()` degradation path                                                                                                                                                                                                                                                                                         |
| `src/frontend/core/sema/checker.rs`           | `1244`                                          | Corrects the comment that does not match `1320`                                                                                                                                                                                                                                                                                                                 |
| `src/frontend/core/sema/layers/README.md`     | Entire file                                     | Changes the layer-order table to the **actual** execution order; deletes “a lower-layer failure prevents an upper layer from running” (no short-circuit exists)                                                                                                                                                                                                 |
| `src/frontend/core/sema/proof/smt/backend.rs` | `67-72`                                         | **Per D58**: adds a process-wide shared singleton (`LazyLock<Mutex<Option<Box<dyn Solver>>>>`) + a `with_shared_solver` closure interface; changes the `predicate.rs`/`checker.rs`/`ownership.rs` consumers to use the shared interface. The bare `&'static` reference form is infeasible (`dyn Solver` is not `Sync`), and D58 supersedes the original wording |

**Deleted**: `check_single_file` and the LSP manual lex/parse sequences (the files
`diagnostic/mod.rs` and `lsp/handlers/diagnostics.rs` have converged on `Program { kind: Check }` /
`Lsp`).

**Unchanged**: the production logic of the `Unproven` branches (now distributed among
`checker/refinement.rs`'s `revalidate_refined` / `check_call_arg_refinements` /
`check_return_refinement` and checker.rs's ownership-result handling arm; originally
`checker.rs:5164/5179/5306/5318/5420/5448`, moved by P5 5.2.1)—the logic itself is correct; **the
problem is in the consumer, not the producer**, and changing the producer would mask the
architectural defect; `Cargo.toml`; any `#[cfg(target_arch = "wasm32")]` branch (wasm branch
reachability assessment is assigned to `06-cleanup-inventory.md`).

### Backward Compatibility

| Change                                                       | Compatibility                                                              | Disposition                                                                                                                                                         |
| ------------------------------------------------------------ | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Multi-file path gains proof_execution                        | **Breaking**: constraints that previously passed silently now report E4018 | `test_multifile_proof_obligation_not_dropped` is written **red first**, then fixed; staged releases, with expected diagnostic-set changes recorded in the CHANGELOG |
| Multi-file path gains W1001/W1002/W1003                      | **Breaking**: programs that previously compiled now produce warnings       | Warnings are non-blocking (`warning_count` is counted separately, `diagnostic/mod.rs:637-641`) and do not change the exit code                                      |
| First run of `assert_drained()` produces W-level diagnostics | **Breaking**: diagnostic set grows                                         | First W, then E, in two steps S2/S4                                                                                                                                 |
| `predicate.rs` panic changed to a diagnostic                 | **Improvement**: no longer crashes                                         | No breakage                                                                                                                                                         |
| `build` / `dump_bytecode` subcommands                        | **No impact**                                                              | These two paths do not pass through proof_execution                                                                                                                 |
| `TypeCheckResult` fields migrated to `Obligations`           | **Internal refactoring**                                                   | If the `pub` API surface has external dependencies, synchronize them; all in-repository consumers are listed in the change list                                     |

---

## Implementation Points

This document corresponds to RFC-039's global stage sequence **P3 (Correctness Fixes)** and **P4
(Stage Contracts and Unified Driver)**. S1–S5 below are the implementation order within this
document. **The acceptance criterion for every step cites category C2 of the
[equivalence criteria document](07-equivalence-oracle.md)** (orchestration changes: the **diagnostic
sets** of all entry points are identical + corpus behavior is identical).

### S1: Establish Criteria (Red First)

**A prerequisite; it must not be skipped.** The flaw criterion must first be written in a failing
state.

| Deliverable                                                                                                                                                      | Acceptance                                                                                                     |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `test_multifile_proof_obligation_not_dropped`                                                                                                                    | **Must be red**. If it unexpectedly passes, the flaw analysis in this document must be reviewed again          |
| Multi-file corpus layer: create `tests/yaoxiang-multifile/` (decision D48—do not mix it into the single-file corpus tree; project fixtures with `yaoxiang.toml`) | The diagnostic sets of the single-file and multi-file versions of the corpus can be compared                   |
| Skeleton for `src/driver/tests/obligations.rs` (initially `#[ignore]`)                                                                                           | Marked `#[ignore]`; turns green in S4 (red-state record: after removing the sole settlement point, `pairs: 0`) |

**Rollback point**: no code changes; pure test additions.

### S2: Introduce `Stage` + `Program` Without Changing Behavior

| Deliverable                                                   | Acceptance (C2)                                                                                 |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `driver/stage.rs`, `driver/program.rs`, `driver/unit.rs`      | `test_program_stage_coverage`: `Program::stages()` ⊆ `Stage::ALL` and equals the expected array |
| `pipeline.rs:154-173` changed to a Driver invocation          | **The single-file path's diagnostic set and exit code are byte-for-byte identical**             |
| Differential execution over the full corpus (293 `.yx` files) | Diagnostic list (sorted by `(code, file, line)`), exit code, stdout/stderr **all zero-diff**    |

**This stage deliberately fixes no bugs**—it only moves existing behavior into Driver. The
acceptance standard is C1/C2-level zero-diff.

**Rollback point**: `git revert` a single commit; `pipeline.rs` returns to its original form.

### S3: Merge the Four Orchestrator Entry Points + Fix the Flaw

| Deliverable                                                                                                                   | Acceptance (C2)                                                                                 |
| ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `compile_project` / `check_project` / `analyze_source_in_project` / `compile_embedded_module` all become Program constructors | The diagnostic sets of the four entry points are identical after normalization by `Aggregation` |
| `check_single_file` (deleted)                                                                                                 | `yaoxiang check` behaves consistently inside and outside projects                               |
| Delete the LSP manual stage sequence                                                                                          | LSP and CLI produce the same diagnostic set for the same file                                   |
| **`test_multifile_proof_obligation_not_dropped` turns green**                                                                 | The flaw is fixed                                                                               |
| Fix the ownership layer's empty `Unproven` match arm (originally `checker.rs:1313`)                                           | `test_no_silent_pass_on_unproven`: `Unproven` must produce a diagnostic in every mode           |
| `predicate.rs:34-36`: change `.expect()` to a diagnostic                                                                      | Removing the Z3 environment no longer causes a panic                                            |

**Rollback point**: the flaw fix and structural merge must be **two separate commits**. If the
structural merge causes problems, only the structural commit can be rolled back while retaining the
flaw-fix commit—at that point `test_multifile_proof_obligation_not_dropped` remains green; the
reverse (retaining the structure and rolling back the fix) turns it red, which is an unacceptable
intermediate state and must not be merged.

### S4: Enable the Obligations Ledger

| Deliverable                                  | Acceptance                                                                                                                                                                           |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `driver/obligations.rs` + `assert_drained()` | The 20 test cases in `src/driver/tests/obligations.rs` turn green (implementation form in §2, “Landed Form of the Obligations Ledger”; the test file is authoritative for the count) |
| `scripts/ci/check-obligations.py`            | The static gate takes effect                                                                                                                                                         |
| Raise obligation diagnostics from W → E      | After the full-corpus differential, manually review every new E                                                                                                                      |

**Rollback point**: the severity of `assert_drained()` can be controlled by a configuration item;
switching between W and E does not require structural changes.

### S5: Finish the Proof Layer and wasm Cleanup

| Deliverable                                                                                                                                                                                                                               | Acceptance                                                                                                                                                                  |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the layer order in `layers/README.md` to the actual order                                                                                                                                                                          | The document corresponds line by line to the call sites in `checker.rs`                                                                                                     |
| Process-wide shared singleton in `backend.rs` (D58; **hard prerequisite: Unknown must not enter the cache**—otherwise one timeout is fixed across compilations by the process-wide cache and pollutes cross-thread sharing in cargo test) | Production call sites of `default_solver()` drop to zero (tests only); cache-hit rates across the three consumers are observable (the counter was implemented in 89576fafd) |
| `checker.rs`'s `TypeChecker::ownership_inputs` criterion point (ownership block `:1296-1340`, emission point `:1531`): add a warning to the degradation path                                                                              | A diagnostic is emitted when there is no `body_checker`                                                                                                                     |
| Reachability assessment of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative)                                                                                                                                          | The conclusion is handed to the “F2 determination” section of `06-cleanup-inventory.md`; this document records only the need for assessment                                 |

**Note**: correcting the layer order changes the diagnostic set and may expose a large number of
previously silent `Unproven` diagnostics. **This item should proceed independently of S1–S4** and
must not be mixed into the same PR as the entry-point merge.

## Key Decisions and Rationale

| Decision                 | Resolution                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stage model**          | `Stage` is a compile-time exhaustive enum with 12 variants; **runtime registration is rejected**                                                                                                                                                                                                                                                                                                                                                                                                                               | Exhaustive `match` is zero-cost compile-time enforcement: adding a variant causes `dispatch` to fail to compile. This is structurally identical to the mechanism already proven by the opcode table in RFC-039 routing table B. `StageScope` further turns “per module or per project” into a type-level fact, eliminating the need for human reasoning about call counts                                                                                                     |
| **Obligation mechanism** | `Obligations` + `assert_drained()` perform **runtime** settlement and are used together with the **static** gate `scripts/ci/check-obligations.py`; **the final severity is E** (user decision A on 2026-10-13: the same code is raised to E and the code number remains unchanged; **implementation form in §2, “Landed Form of the Obligations Ledger”**: the ledger does not copy the field structure; the red list—zero entries after cleanup—retains the mechanism but does not enter the user-visible diagnostic stream) | This fixes an entire class of bugs, not one bug: at least two similar hazards have been verified (`proof_calls`, `checker.rs:1313`), and all 13 obligation fields are within scope. The W→E split was intended to make every step's C2 criterion usable; now that the inventory has been cleaned to 13 entries and the red list is zero, healthy-state zero emission makes the final state directly E (see parts VII and VIII of §2, “Landed Form of the Obligations Ledger”) |
| **Fix scope**            | Fix the **consumer side** (orchestration layer); do not change the production logic of the `Unproven` branches (now in three places in `checker/refinement.rs` and one place in `checker.rs`; originally `checker.rs:5164/5179/5306/5318/5420/5448`)                                                                                                                                                                                                                                                                           | The problem is in the consumer, not the producer. Changing the producer would disguise the architectural defect as “the logic has been fixed,” while the logic of these three branches is itself correct                                                                                                                                                                                                                                                                      |

This design additionally eliminates two classes of cracks:

- The crack between **“commentary promises” and “code behavior.”** The “silent pass must never
  return” promise in `checker/refinement.rs` (originally `checker.rs:5165`) is a **comment-level
  contract**, fulfilled by `assert_drained()`.
- The crack of **“an array entry was forgotten.”** The current form has five functions independently
  hand-writing call sequences; after unification, there is one stage table, and an omitted new stage
  causes a compile-time error.

### Rejected Approaches

- **Generic stage chain `Stage<A, B>`
  (`pipeline!(Lex -> Parse -> Typecheck<Ast> -> Proof<Ast> -> Ir)`)**—7 of the 11 inconsistencies
  (two dead-code-analysis implementations, W1006, W1003, monomorphization, role context, IR
  generation/linking) involve no type continuity; they are configuration questions of “should this
  analysis run?” This form also cannot express `Aggregation`, and merely moves the `check_module` /
  `check_module_collect_all` choice from the function layer to the type layer.
- **`dyn Stage` + runtime registration (`driver.register(Box::new(...))`)**—this removes
  compile-time exhaustiveness: when a new stage is added, `dispatch` no longer fails to compile,
  replacing “five functions independently hand-writing call sequences” with “one array entry
  forgotten,” which is precisely the cause of the current 11 inconsistencies. This repository
  already contains a counterexample of the same form: `ModuleDependencyGraph` / `affected_modules` /
  `ModuleCache` / `HotReloader`, described in `docs/src/dev/design/check/`, have no implementation.
- **Fix only the bugs without changing the structure**—this can fix the two known bugs, but covers
  only one of the obligation fields, while `Stage` remains scattered across five functions and the
  next divergence will continue to grow from the same place. **This must be done first** (as part of
  S1/S3), because the structural migration requires a known red test proving that the criterion is
  effective.
- **Make `proof_calls` public and add `debug_assert`**—`check_module` is a general entry point and
  does not know who its caller is, so `debug_assert!(<caller will handle>)` cannot hold;
  `#[must_use]` warns only when the field is discarded **as a whole**. This searches for the bug at
  the wrong layer: the bug is in the orchestration layer, so detection must also occur in the
  orchestration layer.

## Known Limitations and Risks

- **Slimming `orchestrator.rs` makes it harder to read in the short term.** After the 139-line
  `compile_project` is split into a “Program constructor + several Driver arms,” readers must
  traverse two files to understand the flow. This is the common cost of refactors that “centralize
  wiring.”
- **S3 significantly changes the diagnostic set, in the direction of “exposing previously silent
  problems.”** The fix may produce a batch of “new errors” in user reports—these are real bugs that
  simply were never reported. This must be clearly documented in the CHANGELOG.
- **Switching the severity of `assert_drained()` requires field-by-field human judgment.** For some
  obligation fields, such as `module_namespaces`, the absence of a consumer may mean that
  consumption is unnecessary by design and should not be reported. S4 must review each field
  individually rather than applying a blanket policy.
- **The `Program` abstraction may be premature.** If the stage sets of some entry points remain
  unstable for a long time, `stages()` may degrade into a free parameter that accepts a different
  array on every call, and the contractual constraint becomes ineffective. **Mitigation:
  `test_program_stage_coverage` asserts that `stages()` can only come from the six predefined
  combinations.**
- **Dependency on criteria**: S1/S3's flaw-fix criteria depend on the
  [equivalence criteria document](07-equivalence-oracle.md) establishing the multi-file corpus layer
  first. **If that document has not yet established the multi-file corpus layer, S1 cannot be
  accepted**—all 293 existing corpus files use the single-file path and provide zero coverage for
  this class of defect. This document does not cover the IR validator (`verify_loose`); that
  prerequisite work is outside its scope.
- **Correcting the layer order exposes previously silent `Unproven` diagnostics** (`equivalence` is
  not in the pipeline at all, and the actual order of `termination` and `ownership` is the reverse
  of their declared order). This is a diagnostic-set change risk and should proceed independently.
- **Thread safety after converting the SMT backend to a singleton is undetermined.**
  `backend.rs:13-19` already states that `Solver` is `Send` but not `Sync`, and `Z3Backend` uses a
  `RefCell` cache; after converting it to a shared singleton across compilation units, all access
  paths must be confirmed to pass through `Mutex`.
- **Stage parallelization has not been evaluated.** Multi-file typechecking is naturally
  parallelizable, but parallelism can **hide order-dependency defects** (such as the actual order
  dependency between termination and ownership). This should be considered only after the
  equivalence criteria are stable.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 decision register](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for each
> decision. **This document retains no pending items.**

## See Also

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) —
  four-layer model, routing tables A/B/C, G1–G10 acceptance gates, P1–P10 execution order
- [01-routing.md](01-routing.md) — stage table and dependency-direction rules,
  `scripts/ci/check-module-boundary.py`
- [03-type-unification.md](03-type-unification.md) — convergence of the three parallel type
  representations (this document does not introduce a fourth)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — wasm branch reachability cleanup;
  `checker/semantic_tokens.rs`'s `include!` migration (implementation steps assigned to
  [09](09-execution-wbs.md) §P5 5.1)
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C1–C6 tiers, three criterion layers, and
  the `test_multifile_proof_obligation_not_dropped` flaw criterion
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — design source for Phase 2.5 proof-function execution
- [RFC-013 Error Code Specification](../../rfc/accepted/013-error-code-specification.md) — reference
  code table for the `build.rs:19-55` gate
- `src/frontend/core/sema/checker/refinement.rs` — explicit declaration that “silent pass must never
  return” (originally `checker.rs:5165-5169`)
- `src/frontend/core/sema/layers/README.md` — layer-order call table and the true identity of
  `equivalence` (no short-circuit)
- `src/frontend/core/sema/layers/predicate.rs:31-32` — explicit rationale for hard failure during
  SMT initialization
- `src/frontend/core/sema/proof/smt/backend.rs:60` — contract declaration that “callers should
  degrade conservatively” (contradicts `predicate.rs`)
- `src/frontend/core/sema/types.rs:16-107` — 16 obligation fields that downstream code must consume
  (after 3.4.4/3.4.5/3.4.9 cleanup)
- `src/frontend/core/sema/tests/rfc027_refined_transparency.rs:13-15` — the unit test acknowledges
  that it “stops before pipeline”
- `tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx:12-13` —
  the corpus acknowledges that it is “executed by pipeline.rs after check_module”
- `compile_playground` in `wasm/src/lib.rs` (called by `run_code`) — the playground's fourth
  compilation caller (the single-file path, so it executes proof_execution)
- `wasm/Cargo.toml:10-18` — cdylib + wasm-bindgen live in the shim crate rather than the main crate
- `build.rs:19-55` — build-time error-code gate, an example of this project's enforcement mechanisms

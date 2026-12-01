# Compilation-Stage Contract and Obligation Ledger

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). See
> the body of RFC-039 for the four-layer model, tiered acceptance criteria, and execution-stage
> order; see the [index for this directory](index.md) for the role of each companion document.

## Purpose and Scope

This document is the implementation blueprint for RFC-039's **L1 orchestration layer**. It addresses
one problem: **“Which compilation stages ran, which did not, and why?” is currently wired by hand
across six paths and ten entry-point functions, with no single place able to answer the question.**

The current state can be summarized in one sentence:

> **Invariants declared by the code itself are being violated by the architecture rather than by the
> logic.**

The original comment inside `revalidate_refined` in `checker/refinement.rs` states (formerly
`checker.rs:5165`, moved in P5 5.2.1): “Unproven → compile-time error, no fallback, no silent pass…
silent pass must not be allowed to return.” However, this invariant holds only on the **single-file
path**: proof-function constraints such as `x: Sorted(3)` silently pass on the multi-file
`yaoxiang run`, `yaoxiang check`, and LSP paths; the proof function is never executed, and no
diagnostic is produced.

### Coverage

- The `Stage` enum (exhaustively enumerable, not registered at runtime) and `StageScope`;
- The `Obligations` obligation ledger and `assert_drained()` settlement;
- A unified `Driver` with a single `dispatch`, and the specific refactoring of each of the ten
  entry-point functions;
- Stage-failure semantics (`Continue` / `Abort` / `Warn`) and diagnostic-aggregation modes
  (`FailFast` / `CollectAll`);
- Every file and line range affected by these changes, compatibility impact, and implementation
  order.

### Not Covered

- The four-layer model, dependency-direction rules, and anti-rebound gate → `01-routing.md`
- Equivalence criteria (C1–C6 tiers and three criterion layers) → `07-equivalence-oracle.md`
- Convergence of the three parallel type representations → `03-type-unification.md`; SSA conversion
  → `04-ssa.md`; frontend paradigm → `05-frontend-paradigm.md`
- Dead-code and wasm-branch reachability cleanup → `06-cleanup-inventory.md`
- Global execution order for P1–P10 and G1–G10 acceptance gates → the body of RFC-039

### Division of Responsibility with RFC-039

RFC-039 explains **why** the refactoring is needed and **in what order** it should be performed;
this document defines L1's **concrete form**, a **file-by-file change list**, and L1's **internal
implementation stages** (corresponding to P3 “Fix correctness gaps” and P4 “Stage contracts and a
unified Driver” in RFC-039's global sequence). If this document conflicts with RFC-039, RFC-039
takes precedence.

The equivalence criteria are applied under the **C2 (orchestration changes)** category of the
[equivalence-criteria document](07-equivalence-oracle.md): identical diagnostic sets across entry
points + identical corpus behavior.

## Current State

> This entire section consists of **verified facts**, each accompanied by a file path and line
> number. Line numbers are based on `9e02e4db`.

### Stage boundaries are the only structural defect where “one incorrect omission silently affects the entire repository”

This differs in nature from the other two classes of defects (module boundaries and test wiring):

| Defect                | Typical manifestation               | Any signal?              |
| --------------------- | ----------------------------------- | ------------------------ |
| Lexical/syntax error  | Incorrect source code               | Diagnostic emitted       |
| Type mismatch         | Incorrect type                      | Diagnostic emitted       |
| Omitted stage wiring  | A stage is never invoked at all     | **No signal whatsoever** |
| Unconsumed obligation | A field is populated but never read | **No signal whatsoever** |

The latter two share the same defining characteristic: **failure does not produce an error**.
Therefore, they cannot be solved by “writing the code more carefully” or “reviewing more
strictly”—code review can reveal what was written, but not **what was omitted**. This is precisely
the root cause identified by RFC-039: “This project treats ‘design’ as a documentation convention
rather than an executable constraint.”

### Enforcement mechanisms already present in this repository

The same repository already contains mature enforcement mechanisms; they simply have not been
extended to the stage layer:

- The **145 error codes** under `src/util/diagnostic/codes/` (137 E codes and 8 W codes) are subject
  to a **compile-time hard gate** in `build.rs:19-55`, which uses `tools/code-tables` to compare
  every code against the RFC-013 code table. Any mismatch causes `panic!` and rejects the build.
- `src/package/` (**76 files / 13,012 lines**, of which 6,227 lines—47.9%—are under `tests/`) has
  high test density, and every module's test subtree has declared wiring. It is the repository's
  most completely wired test area and can serve as a formal reference for a stage-layer gate.

**The design capability is sufficient. What is missing is “a gate of the same level in the
orchestration layer as well.”**

(Line-count convention: `(Get-Content).Count`; see the “Line-count convention” section of
`06-cleanup-inventory.md`.)

### Six compilation paths and ten entry-point functions

| #   | Path                       | Entry-point function                                  | Location                                         | Compilation route                                                                                                 |
| --- | -------------------------- | ----------------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| 1   | **Single-file pipeline**   | `Pipeline::run`                                       | `src/frontend/pipeline.rs:154-173`               | Builds `Program { kind: SingleFile }` + invokes Driver                                                            |
| 2   | **Single-file wrapper**    | `Compiler::compile` / `Compiler::compile_with_source` | `src/frontend/compiler.rs:95` / `106`            | Wraps `Pipeline`                                                                                                  |
| 3a  | **Multi-file compilation** | `orchestrator::compile_project`                       | `src/frontend/module/orchestrator.rs:131-167`    | Builds `Program { kind: MultiFile, aggregation: FailFast }` + invokes Driver                                      |
| 3b  | **Multi-file checking**    | `orchestrator::check_project`                         | `src/frontend/module/orchestrator.rs:188-213`    | Builds `Program { kind: Check, aggregation: CollectAll }` + invokes Driver (12 stages; IR remains in memory only) |
| 3c  | **LSP within a project**   | `orchestrator::analyze_source_in_project`             | `src/frontend/module/orchestrator.rs:239-276`    | `Program { kind: Lsp }`; one compilation produces both diagnostics and the semantic-data plane                    |
| 3d  | **Embedded std**           | `orchestrator::compile_embedded_module`               | `src/frontend/module/orchestrator.rs:999-1034`   | `Program { kind: Embedded }` (standalone ModuleIR followed by merging)                                            |
| 4a  | **CLI single-file**        | `lib::run_file`                                       | `run_file` in `src/lib.rs`                       | → `run_with_source_name` → path 1                                                                                 |
| 4b  | **CLI multi-file**         | `lib::run_project`                                    | `run_project` in `src/lib.rs`                    | → `compile_project` (path 3a)                                                                                     |
| 5   | **LSP / `yaoxiang check`** | Project branch of `lsp::handlers::diagnostics`        | Starting at `src/lsp/handlers/diagnostics.rs:11` | Within a project, goes through `analyze_source_in_project` (Lsp form); the single-file branch is in the same file |
|     |                            | `check_files_with_diagnostics`                        | `src/util/diagnostic/mod.rs:795-855`             | Grouped and then uniformly routed through `check_project` (`check_single_file` has been deleted)                  |
| 6   | **wasm playground**        | `run_code` / `test_compile`                           | `run_code` / `test_compile` in `wasm/src/lib.rs` | `compile_playground` (`Program { kind: WasmPlayground }` + `Driver::run`) → path 1                                |

The five stages on the single-file path (`pipeline.rs`) are:

| Stage               | Call site     | Implementation                                                            |
| ------------------- | ------------- | ------------------------------------------------------------------------- |
| lexing              | `149`         | `run_lexing` (`230-239`)                                                  |
| parsing             | `161`         | `run_parsing`                                                             |
| typecheck           | `173`         | `run_typecheck` (`268-285`)                                               |
| **proof_execution** | **`187-203`** | `run_proof_execution` (`306-311`) — RFC-027 Phase 2.5                     |
| ir_generation       | `205`         | `run_ir_generation`, with **monomorphization embedded in it** (`381-389`) |

### Eleven stage-coverage inconsistencies

The following table presents the evidence cell by cell. **An empty cell does not mean that the entry
point “does not do this”; it means “there is no code in this entry point that does it”**—which is
precisely the nature of the defect.

| #   | Stage / behavior                                         | `pipeline` (single-file)                            | `compile_project`                                                          | `check_project`                                                    | `analyze_source_in_project` (LSP)  | `compile_embedded_module`                     |
| --- | -------------------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------- | --------------------------------------------- |
| 1   | **proof_execution**                                      | **Yes** `187-203`                                   | **No**                                                                     | **No**                                                             | **No**                             | **No**                                        |
| 2   | Dead-code analysis                                       | Yes `275-278` (gated by `config.dead_code.enabled`) | **No**                                                                     | Yes `356-377` (role-aware, no configuration gate)                  | **No**                             | **No**                                        |
| 3   | W1006 local-module shadowing                             | **No**                                              | **No**                                                                     | Yes `336-348`                                                      | **No**                             | **No**                                        |
| 4   | W1003 unused imports                                     | Yes (`277` collects `type_result.warnings`)         | **Collected but never emitted**                                            | Yes `350`                                                          | **No**                             | **No**                                        |
| 5   | W1001/W1002 dead-code family                             | Yes (same as 2)                                     | **No**                                                                     | Yes (same as 2)                                                    | **No**                             | **No**                                        |
| 6   | **Monomorphization**                                     | Yes `381-389` (gated by `config.mono.enabled`)      | **No**                                                                     | Not applicable                                                     | Not applicable                     | **No**                                        |
| 7   | typecheck branch                                         | `check_module`                                      | `check_module` (`124`), **returns immediately on the first error** (`132`) | `check_module_collect_all` (through `315` → `493`), collecting all | `check_module_collect_all` (`493`) | `check_module` (`1386`)                       |
| 8   | File discovery                                           | Not applicable                                      | `discover` (`101`, discarding `used_by`/`shadow_events`)                   | `discover_with_used` (`275`)                                       | `discover` (`454`)                 | Not applicable                                |
| 9   | Role context (`surfaces`/`test_rules`/`roles::classify`) | **No**                                              | **No**                                                                     | Yes (`321-328`)                                                    | **No**                             | **No**                                        |
| 10  | Global-slot allocation                                   | Not applicable                                      | Yes `allocate_global_slots` (`147`)                                        | **No**                                                             | **No**                             | **No**                                        |
| 11  | IR generation + qualified-name rewriting + linking       | Yes (`205`)                                         | Yes (`152-236`)                                                            | **No**                                                             | **No**                             | Yes (standalone ModuleIR followed by merging) |

> **Review note (WBS 3.4.3, cell-by-cell verification on 2026-10-07)**: This table is the diagnostic
> snapshot of the `9e02e4db` baseline and is retained unchanged. The differences in the current
> state after P3 lands are:
>
> - **Row 1 has been fixed**: all five entry points share the same `frontend/proof_execution.rs`
>   implementation (pipeline + four orchestrator entry points), eliminating the unique-consumer
>   defect.
> - **Rows 2/4/5 have been fixed** (WBS 3.4.6, user ruling of 2026-10-19: “do it”): multi-file `run`
>   now emits W1003 and the dead-code-family warnings, and the W-code sets across four paths
>   (single-file run / multi-file run / single-file check / multi-file check) have been
>   normalized—the single criterion source is the shared implementation in the `dead_code_analysis`
>   arm.
> - **Row 6** (monomorphization being exclusive to the single-file path) → assigned to WBS 3.4.8
>   (prerequisite 4.1.3; no proven defect yet).
> - **Row 7** (the `check_module` / `check_module_collect_all` dual entry points) → assigned to
>   4.2.7 (driven by the `Aggregation` parameter).
> - The code-side reference to the “#434 ruling” had previously not been recorded anywhere in the
>   docs—it has now been registered as RFC-039 **D57**.
> - **Asymmetry in embedded-std inclusion (new fact outside the table, recorded 2026-10-09)**: the
>   single-file path unconditionally injects `std.list` through `merge_embedded_std_ir` (required
>   for desugaring `for` loops, #117 hard switch), whereas multi-file `discover` previously
>   recognized only explicit `use` statements—`for` loops inside a project compiled successfully but
>   failed at runtime with E6006 (empirically verified with a probe). This has been fixed and WBS
>   4.10.2 has been closed; the related “multi-file path lacks the single-file step” parse
>   hard-abort quirk is registered as WBS 4.10.1—**and has also been fixed** (immediately after
>   4.2.2; the Check path was downgraded to per-file collection. This audit method examines the
>   “stage coverage and field consumption” dimension; this item is a difference in compilation-unit
>   membership and therefore belongs to an overlooked dimension).
>
> - **Embedded-std registration-surface coverage (found during 4.2.5 implementation, already
>   fixed)**: the Registry arm repeatedly harvests registrations for the embedded-std unit through
>   `extract_module_info`, overwriting the native half registered through `with_std()` (the native
>   half, such as `result.is_err`, was lost → false E1043 from std.test). This is the third
>   overlooked dimension of the audit: the merge semantics for “two registration sources under the
>   same module key.” The single-file path's registry is formed exactly once through `with_std()`,
>   whereas the Registry arm for multi-file/Check inserts unit by unit, producing broader coverage.

**Two points require precise wording; otherwise the document would be wrong:**

- **Rows 4/5 have been fixed (WBS 3.4.6)**: the W-code sets of the multi-file `run`, single-file
  `run`, single-file `check`, and multi-file `check` paths have been normalized, with the single
  criterion source residing in the dead-code analyzer. Rows 4/5 of this table are a snapshot from
  the time of the audit.
- **The entry-point `main` criterion has been normalized**: `check_project` and `compile_project`
  share the `Stage::RoleClassification` arm—this arm simultaneously holds the two signals
  `ExplicitSurfaces.bins` (the manifest-declared surface) and `is_bin_role` (whether a manifest
  exists), rather than each applying a separate criterion.

### Correctness gap: proof obligations are silently discarded (complete evidence chain)

**This is the core of this document. All eight steps below are independently verifiable.**

**Step 1 — There is exactly one producer of obligations.**
`src/frontend/core/sema/layers/predicate.rs:232-239` is the **only** location in the repository that
constructs a non-empty `proof_calls`:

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

The semantics are: “The predicate arguments of this refinement constraint are compile-time literals,
so the proof function must actually be executed before the constraint can be decided.”

**Step 2 — The consumer is inside the checker, but it emits without consuming.**
`src/frontend/core/sema/checker.rs` has **three isomorphic branches** that handle
`ProofResult::Unproven`:

| Branch                                                                                   | Location                                                                                                                     | Behavior                |
| ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Parameter-refinement validation (`revalidate_refined`, formerly `checker.rs:5164`)       | `if calls.is_empty()` → infer a hard error (formerly `5170-5177`); `ctx.proof_calls.extend(calls.clone())` (formerly `5179`) | **Emits no diagnostic** |
| Call-site argument validation (`check_call_arg_refinements`, formerly `checker.rs:5306`) | Infer a hard error (formerly `5308-5316`); `ctx.proof_calls.extend(calls)` (formerly `5318`)                                 | **Emits no diagnostic** |
| Return-position obligation (`check_return_refinement`, formerly `checker.rs:5420`)       | Infer a hard error (formerly `5442-5446`); `ctx.proof_calls.extend(calls)` (formerly `5448`)                                 | **Emits no diagnostic** |

The original comment inside `revalidate_refined` in `checker/refinement.rs` (formerly
`checker.rs:5165-5169`) states:

> `RFC-027 §4/§9: Unproven → compile-time error, no fallback, no silent pass.` ……
> `This branch therefore becomes a genuine line of defense rather than a speculative fallback: silent pass must not be allowed to return.`

In other words, the author knew that “not producing a diagnostic” was a defect and explicitly
classified it as a **known intermediate state with nowhere to go**, on the design assumption that
“someone will eventually come to read `proof_calls`.”

**Step 3 — The field is indeed populated in the result.** Inside `check_module_impl`, a local
`proof_calls` is declared and collected (formerly `checker.rs:1234-1235`), then written into
`TypeCheckResult` as `proof_calls, // Phase 2.5 pre-registration of proof-function obligations`
(formerly `:1439`). The field is defined in `types.rs:29`.

**Step 4 — There is only one read site in the entire repository.** In production code,
`TypeCheckResult.proof_calls` (`types.rs:29`) is read in exactly one place:
`src/frontend/pipeline.rs:187` (passed as an argument at `189`):

```rust
// pipeline.rs:187-203
if !typecheck_result.type_result.proof_calls.is_empty() {
    let proof_result = self.run_proof_execution(
        &typecheck_result.type_result.proof_calls, ... );
    ...
}
```

(The other occurrences of the `proof_calls` identifier fall into three categories, none of which
consumes this field: the three producer-side collections in `checker.rs` and `checker/refinement.rs`
(formerly `:1234/4564/5494`); `verdict.rs:61`, which is a same-named field of `ProofResult`; and
`tests/rfc027_*.rs`, which reads `ProofResult`.)

**Step 5 — None of the orchestrator's four entry points pass through that layer.** The
`compile_project` (`99`), `check_project` (`273`), `check_source_in_project` (`450`), and
`compile_embedded_module` (`1374`) functions in `src/frontend/module/orchestrator.rs` **all bypass
`pipeline.rs`** and call `TypeChecker::check_module` directly (`124` / `493` / `1386`).
Consequently, they cannot even reach the sole read site at `pipeline.rs:187`.

**Step 6 — Consequence: refinement obligations in the standard library itself also follow the
discard path.** `compile_embedded_module` (`1374`, with the `check_module` call at `1386`) is
responsible for compiling the embedded std. This means that **the embedded-std module's own proof
obligations are likewise never executed**.

**Step 7 — Consequence: constraints silently pass.** `y: Sorted(3) = 5`
(`Sorted: (x: Int) -> Type = { ... }`) **compiles successfully, runs successfully, and produces no
diagnostic at all** on the multi-file, check, and LSP paths. The proof function is never invoked.

**Step 8 (supplementary verification) — There is a second silent-discard point within the layer.**
When `check_module_impl` handles the ownership-layer result (formerly `checker.rs:1303-1314`), it
contains:

```rust
// Former checker.rs:1313 (now inside check_module_impl)
ProofResult::Unproven { .. } => {}
```

**The ownership layer's `Unproven` is swallowed by an empty match arm, with no diagnostic and no
accounting.** This directly contradicts the promise at the `5164` branch that “silent pass must not
be allowed to return,” and is **independent of the orchestrator problem**—even if the entry-point
layer is completely fixed, this point will still remain silent. (Timing: it should be handled in the
same batch as the obligation ledger because it belongs to the same class of problem.)

### Why the tests did not catch it

**`tests/integration/multifile.rs` (726 lines / 27 `#[test]` functions) has zero hits for the three
keywords `Sorted` / `proof` / `refin`.** Proof obligations on the multi-file path have zero
coverage.

RFC-027's three unit tests (`src/frontend/core/sema/tests/rfc027_phase25_proof_fn.rs`,
`rfc027_refined_transparency.rs`, and `rfc027_return_refinement.rs`) do assert that `proof_calls` is
non-empty—for example, `rfc027_return_refinement.rs:350-359` asserts that a `SumUpTo` call exists in
`result.proof_calls`. However, they **all go through `check_source` →
`checker.check_module(&module)`** (`rfc027_return_refinement.rs:45/75`,
`rfc027_refined_transparency.rs:27/57`), and therefore **stop exactly before `pipeline.rs`**.

The test file's own documentation comment already states this.
`rfc027_refined_transparency.rs:13-15`:

> `This file asserts only what check_module can see. Proof calls (E4018) are executed by pipeline.rs after check_module, so refinement-violation cases are at the .yx layer.`

**This is exactly the shape of the problem: the tests verify that “the obligation has been
populated,” while the bug is that “the consumer never reads it.”** A test that covers only the
producer and not the consumer is inherently immune to this class of defect.

### Stronger finding: the main corpus for the equivalence criteria uses the single-file path

The [equivalence-criteria document](07-equivalence-oracle.md) defines an end-to-end differential
over the 293 `.yx` fixtures in `tests/yaoxiang/` as the **third criterion layer** and as the
principal acceptance mechanism for C2-stage changes. In practice:

- There is **no `yaoxiang.toml` anywhere under `tests/`** (zero matches for the directory-wide
  glob).
- Consequently, `check_files_with_diagnostics` (`diagnostic/mod.rs:565`) takes the `standalone`
  branch for every corpus file (`614-616`) → `check_single_file` (`623-661`) →
  `Compiler::compile_with_source` (`635`) → `Pipeline::run` → **proof execution**.
- In other words, **all 293 corpus files take the single-file path, all cover proof execution, and
  none cover the multi-file path.**

`tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx` is direct
evidence of this fact. The file is annotated with `// expect: compile-error E4018` (line 15), and
its header comment on line 7 says “Status: ❌ Should be rejected at compile time”—**it passes
precisely because it takes the only path that executes the proof function**.

**Conclusion: the third criterion layer needs an additional multi-file corpus layer; otherwise, it
cannot serve as this document's acceptance tool.** See implementation point S1.

### Obligation fields: 16 “produced means contract” fields with no mechanical guarantee

There are **16 fields** in `TypeCheckResult` (`src/frontend/core/sema/types.rs`) whose documentation
comments explicitly state “produced by stage X → consumed by stage Y”; in other words, they are
inherently **cross-stage obligations**:

| Field                        | Producer → consumer                                                                                                                                                                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `proof_calls`                | typecheck → **proof execution**                                                                                                                                                                                                                 |
| `release_plan`               | ownership → IR generation (**`PlanId`-keyed**: read at `ir_gen.rs:360` (`type_result.release_plan.clone()`), used at `:3103` (`ReleasePlan::consume`); completion marker at `:1095`)                                                            |
| `escaped_refs`               | ownership → IR generation                                                                                                                                                                                                                       |
| `instantiation_requests`     | typecheck → monomorphization (`pipeline.rs:381`)                                                                                                                                                                                                |
| `existential_coercions`      | typecheck → IR generation                                                                                                                                                                                                                       |
| `implementation_proofs`      | typecheck → IR generation                                                                                                                                                                                                                       |
| `sum_types`                  | typecheck → IR generation                                                                                                                                                                                                                       |
| `sum_type_param_names`       | typecheck → IR generation                                                                                                                                                                                                                       |
| `type_identity_by_local_key` | typecheck → lowering (write name → **type identity**; lowering's write-name boundary implementation and guard tests read it; D64 §2.5, “identity must not be inferred backward from a name string”)                                             |
| `operator_dispatches`        | typecheck → IR generation (span-keyed)                                                                                                                                                                                                          |
| `overload_resolutions`       | typecheck → IR generation (**`PlanId`-keyed**—call-site identity: produced at `inference/expressions.rs:4550`, consumed at `ir_gen.rs:7697` / `:7772` (`OverloadResolutions::get`); completion marker at `:1097`)                               |
| `try_expr_impls`             | typecheck → IR generation (span-keyed: implementation **type identity** + success payload + residual payload; all three are settled together by a single `query_try_impl`; IR uses this to name four methods and assign their result types)     |
| `match_scrutinee_types`      | typecheck → IR generation (span-keyed)                                                                                                                                                                                                          |
| `module_namespaces`          | typecheck → IR generation                                                                                                                                                                                                                       |
| `record_models`              | typecheck (one declaration pass) → IR generation (quantifier propagation; from B.2 onward, both the `TypeDeclField.quantity` of witness fields and constructor-parameter/default-value population are read from this table)                     |
| `expr_result_types`          | typecheck → IR generation (**`PlanId`-keyed**—call-site identity: produced by the Call arm of `inference/expressions/expr.rs`, consumed by `lower/query.rs::expr_value_type`; export points converge, and unconverged entries are not exported) |

> **Line-anchor convention**: this table records only field names and the “producer → consumer”
> relationship; it does not anchor line numbers—line numbers inevitably drift after a correct
> implementation changes (by inserting comments or fields), and under
> [coding-rules](../coding-rules.md) 7.1 that is an “implementation choice frozen in place.” The
> corresponding F4/F5 anchor gates were retired on 2026-12-01.

**Reclassification record (3.4.9, user ruling A on 2026-10-13)**: the original row 14,
`interface_impl_registry` (`types.rs:49`), has been **reclassified as an in-tree fact**—by design,
it is consumed within a phase by typecheck and has zero cross-stage reads, so it is not an
obligation:

- **In-phase consumption sites (live)**: `operator_interfaces.rs:623` (operator queries read
  `env.interface_impl_registry`), seven constraint-solving queries in `inference/expressions.rs`
  (`:1514` / `:1646` / `:3151` / `:3876` / `:3899` / `:4400` / `:4408`), the read-only accessor at
  `checker.rs:214-217`, and injection into `body_checker` at `checker.rs:974`.
- **Zero cross-stage reads (direct proof)**: `git grep -n 'interface_impl_registry' -- src/middle` →
  empty; on the `src/driver` side, only the ledger's own registration and documentation remained
  (and were removed in this round).
- **Disposition**: delete the doc comment's claim that the table is “mirrored for consumption by the
  middle side/LSP”; retain the field and its in-phase consumption. The field is registered in
  `NON_OBLIGATION_FIELDS` in `src/driver/obligations.rs` (with a rationale). If LSP genuinely needs
  the table in the future, it must be newly registered under 4.6.x; **this round must not
  manufacture a consumer**.

**These fields cross layers keyed by `PlanId` (statement/call-site structural identity), `Span`, or
name tables.** The equivalence-criteria document already points out that a mismatch in a span-keyed
contract can “fail silently, without any error” (`ReleasePlan` is a typical example: any discrepancy
in how the two sides compute spans → the `Drop` instruction silently disappears).

Why did `release_plan` survive while `proof_calls` died? The difference is **structural, not
accidental**:

- The consumer of `release_plan`, `ir_gen.rs:360`
  (`release_plan: type_result.release_plan.clone()`), is inside `generate_ir_with_context`, while
  `compile_project:154-156` **happens to pass the complete `&TypeCheckResult` to it**—the consumer
  is in a downstream module, and that downstream module is on the mandatory path for every entry
  point.
- The consumer of `proof_calls` is at the **top level** of `pipeline.rs`, which belongs to **a
  different entry-point implementation**. The orchestrator's four entry points never pass through
  the `pipeline.rs` layer.

**Verified fact**: the repository currently has **no mechanism whatsoever** that guarantees that
these 16 fields are consumed. The only “protection” is that `ReleasePlan` happens to ride along with
IR generation.

### Non-obligation field registry: channel / in-phase / in-tree-fact fields in `TypeCheckResult`

**`NON_OBLIGATION_FIELDS` (9 entries)**: every field in `TypeCheckResult` that is not a cross-stage
obligation is registered individually (field name + rationale), complementing the “§Obligation
fields” table above:

| Field                     | Why it is not a cross-stage obligation (key point)                                                                                                                                                                                                                                                                                                                                           |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `module_name`             | Compilation-unit identity metadata (zero hits in `src/middle`)                                                                                                                                                                                                                                                                                                                               |
| `diagnostics`             | Error-diagnostic channel (an existing channel, not “produced means contract”)                                                                                                                                                                                                                                                                                                                |
| `bindings`                | Has cross-stage reads (`ir_gen.rs:735/:5034`), but the documentation comment does not declare a cross-stage contract ⇒ not brought into scope                                                                                                                                                                                                                                                |
| `local_var_types`         | Used for diagnostic rendering (`ir_gen.rs:852/:4543/:4794`), same as `bindings`—no declared contract                                                                                                                                                                                                                                                                                         |
| `semantic_db`             | Consumer is LSP (from 4.6.1, externally surfaced through the `DriverOutcome.semantic_db` channel, `src/lsp/server.rs:482`); not a compilation-stage obligation                                                                                                                                                                                                                               |
| `trait_table`             | Cross-stage reads at `ir_gen.rs:4336/:6867`; no cross-stage contract is declared in the documentation comment                                                                                                                                                                                                                                                                                |
| `warnings`                | Warning-diagnostic channel (same category as `diagnostics`)                                                                                                                                                                                                                                                                                                                                  |
| `interface_impl_registry` | In-tree fact (3.4.9 user ruling A; see the “§Obligation fields” reclassification record for in-phase consumption sites)                                                                                                                                                                                                                                                                      |
| `method_def_ir_names`     | Cross-stage mapping (typecheck produces mixed-compilation names from method-declaration `PlanId`s → IR generation reads only names, WBS 7c.3); a miss produces a loud E3005 failure with no silent surface; consumption granularity is per declaration rather than per non-empty compilation unit, so the ledger's “a non-empty unit-level production must be delivered” rule does not apply |

**Why not “wire up consumer sides”**: manufacturing downstream consumers for these fields would
introduce fake obligations and disguise fields that “do not require cross-stage consumption by
design” as contract defects. The correct closure mechanism is **reverse containment**—the set of
`TypeCheckResult` fields = the obligation inventory ∪ the non-obligation registry (enforced as hard
criterion 1 by `scripts/ci/check-obligations.py`: adding a field without registering it, deleting a
field without synchronizing the registry, a non-obligation registration without a rationale, or
overlap between the two tables all fail immediately).

### Four additional contract defects in the proof layer

The following all come from an analysis of the proof layer. They are independent of the
entry-point-divergence problem, but all belong to the class “stage contracts are not enforced.”

**(a) Layer ordering is declared only in documentation, with no mechanical enforcement; the
`equivalence` layer is not in the pipeline.**

`src/frontend/core/sema/layers/README.md` describes the actual call order of
`checker.rs::check_module_impl` (locations anchored by function name/driver point, with line numbers
taken from the current tree):

| Actual order | Call site                                                                                                                                                                                                                         | Corresponding layer |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1            | Refinement traversal driver `predicate::check_predicate` (two sites: `revalidate_refined` carries the E2030 criterion; `judge_refined_obligation` is the sole decision unit shared by call-site obligations and return positions) | `predicate.rs`      |
| 2            | `termination::TerminationChecker::check_module`                                                                                                                                                                                   | `termination.rs`    |
| 3            | `ownership::check_ownership`                                                                                                                                                                                                      | `ownership.rs`      |
| 4            | Type-constraint solving `env.solver().solve()` (not under `layers/`)                                                                                                                                                              | —                   |
| —            | `equivalence::check_type_equivalence` — **zero calls in `checker.rs`** (narrowed to `pub(crate)` in P10 S5)                                                                                                                       | `equivalence.rs`    |

The layer-number labels (`equivalence.rs` = 0, `ownership.rs` = 1, `predicate.rs` = 3) exist only in
each module's own header comment and do not correspond to the call order. The README has no “number
→ call timing” mapping.

`equivalence` is used only as an `is_subtype` utility by `inference/assignment.rs:17` and is
unrelated to `ProofResult`. At the same time, **there is no short-circuiting
whatsoever**—`check_module_impl` adds each termination error with `add_error` and then continues; “a
lower layer failing means upper layers do not run” is not a fact.

**(b) The SMT backend has three acquisition strategies and two failure philosophies.**

> **Review note (2026-10-07)**: the hard-failure panic was eliminated by P3's 3.3.1 (the SOLVER slot
> was made optional, and absence conservatively degrades to `SMTResult::Unknown`); “silent skipping
> (no injection)” was addressed by 3.4.2 with the W1081 signal. Unification of the three forms
> (singletonization) is to be executed under **RFC-039 D58**, at the actual fix location
> `proof/smt/backend.rs` (adding a process-wide shared singleton + a `with_shared_solver`
> closure-based access point). The wording in the 02 change list that `default_solver() → &'static`
> is governed by D58 (a bare `&'static` reference is infeasible: `dyn Solver` is not `Sync`).

| Consumer                                                                                 | Acquisition strategy                                     | When the solver is unavailable                               |
| ---------------------------------------------------------------------------------------- | -------------------------------------------------------- | ------------------------------------------------------------ |
| `predicate.rs:34-36`                                                                     | Global `static SOLVER: LazyLock<Mutex<Box<dyn Solver>>>` | **`.expect("Z3 solver initialization failed…")` → panic**    |
| `termination.rs` (injected through `check_module_impl`, formerly `checker.rs:1265-1268`) | Injected at construction through `with_solver_owned`     | `None` → **silently skipped** (not injected)                 |
| `ownership.rs:627` (back-edge-cut decision)                                              | Calls `default_solver()` **on every invocation**         | `None => return false` (`629`) → conservatively does not cut |

The comment at `predicate.rs:31-32` explicitly chooses hard failure: “Initialization failure must
remain a **hard failure**: softening it would misdiagnose ‘Z3 is not installed’ as ‘the constraint
exceeds the solver's capabilities’.” By contrast, the contract documentation at `backend.rs:60`
says: “`None`: the backend is unavailable… **callers should degrade conservatively**.” **Two failure
philosophies coexist in the same codebase, and the hard-failure path panics rather than returning an
error.**

**(c) Every back-edge decision creates a new Z3 context, making the cache effectively useless.**
`ownership.rs:627` calls `default_solver()` on the hot path of the back-edge-cut decision.
Meanwhile, `src/frontend/core/sema/proof/smt/backend.rs:67-72` contains:

```rust
pub fn default_solver() -> Option<Box<dyn Solver>> {
    match super::z3_backend::Z3Backend::new() {
        Ok(b) => Some(Box::new(b)),
        Err(_) => None,
    }
}
```

**This is a factory function, not a singleton**—every call performs `Z3Backend::new()`, creating a
new Z3 context. The cache field of `Z3Backend` (`proof/smt/z3_backend.rs:26`,
`cache: RefCell<HashMap<u64, SMTResult>>`) is **instance-local**, while the documentation comment at
`z3_backend.rs:17` claims that “SMT query results are cached in `cache`.” Because it is not shared
across calls ⇒ **the cache can never be hit in this calling mode**.

(For comparison: the `LazyLock` in `predicate.rs:34-36` really is a singleton. The same backend, two
lifetime strategies.)

**(d) The checker silently degrades, and the comments do not match actual behavior.** The two
`body_checker` fallbacks in `check_module_impl` (formerly `checker.rs:1283-1287` and `1289-1293`):

```rust
let ledger = self.body_checker.as_ref()
    .map(|bc| bc.var_type_ledger().clone())
    .unwrap_or_default();          // body_checker is None → empty type ledger
let call_ownership = self.body_checker.as_ref()
    .map(|bc| bc.call_ownership.clone())
    .unwrap_or_default();          // body_checker is None → empty call ownership table
```

When `body_checker` is `None`, ownership checking receives an **empty type ledger and empty call
table** and proceeds normally—ownership analysis degrades to “nothing conflicts,” **with no warning
whatsoever**. (Recommended handling: record a warning-level diagnostic, or at least leave a trace in
the obligation ledger.)

The comment in `check_module_impl` says that termination checking runs “after type checking and
before constraint solving.” In reality, `self.env.solver().solve()` runs after it (formerly
`checker.rs:1320`; termination formerly `:1256`, ownership formerly `:1296`)—the “before” in the
comment is actually **two layers later**.

### Current wasm state: hosted by a shim crate; the branches across 29 files are live

The wasm target **has been built and is built in CI**; the `cdylib` is not in the main crate but in
a separate shim crate.

| Fact                                                                                          | Evidence                                                                                                                                                                                                                                                                                                          |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The main crate is `rlib` only                                                                 | `Cargo.toml:29-31`                                                                                                                                                                                                                                                                                                |
| **The shim crate provides the `cdylib` + `wasm-bindgen`**                                     | `wasm/Cargo.toml:10-11` (`crate-type = ["cdylib"]`), `wasm/Cargo.toml:18` (`wasm-bindgen = "0.2"`)                                                                                                                                                                                                                |
| The shim depends on the main crate (rlib) as a library                                        | `wasm/Cargo.toml:17` `yaoxiang = { path = "..", default-features = false }`                                                                                                                                                                                                                                       |
| The main crate has a wasm-target dependency section                                           | `Cargo.toml:139-140` `[target.'cfg(target_arch = "wasm32")'.dependencies]` / `web-time = "1"` (`Cargo.toml:131-137` is the corresponding non-wasm section: tokio/ureq/tempfile)                                                                                                                                   |
| The shim directory is excluded from the main workspace                                        | `Cargo.toml:3` `exclude = ["wasm", ...]`                                                                                                                                                                                                                                                                          |
| **CI has four wasm builds**                                                                   | `_build-wasm.yml` (reusable workflow, `:77` `wasm-pack build --target web --out-name yaoxiang`); callers `dist-release.yml:267-273` (artifact `yaoxiang-wasm`), `docs-deploy.yml:23-56` (unpacked into `docs/src/.vitepress/public/wasm`, i.e. the playground), and `nightly.yml:110-114`                         |
| The Z3 wasm static library is prebuilt with Emscripten and published in the `z3-wasm` Release | `_build-z3-wasm.yml` (build and publish; `:12` onward explains the reason for pinning the Release); consumer `_build-wasm.yml:43` fetches `z3-wasm-4.16.0.tar.gz` from a pinned URL; **download failure is a hard error** (`:50` reports `::error::` and aborts, see #435), no longer a warning-level degradation |
| **29 files** contain the literal `wasm32`                                                     | **22** have actual `#[cfg(...)]` attributes, while the other 7 mention it only in documentation (the list and per-item decisions are in the “F2 decision” section of `06-cleanup-inventory.md`)                                                                                                                   |
| `orchestrator.rs`: 16 occurrences                                                             | 10 attributes (4 positive + 6 negative) + 6 comments                                                                                                                                                                                                                                                              |
| `src/lib.rs`: 11 occurrences                                                                  | All attributes (`28/31/33/47/145/147/151/170/187/196/269`)                                                                                                                                                                                                                                                        |

**Conclusion: the `#[cfg(target_arch = "wasm32")]` branches across these 29 files are
load-bearing.** They determine which main-crate APIs `wasm/src/lib.rs` (152 lines) can call under
the wasm target—`src/lib.rs:151/170/187` gate `run_file` / `run_project` / `build_bytecode` as a
whole (all three require `std::fs`), while the shim takes a different route.

**However, this brings one fact directly relevant to this document:** the playground entry point
`compile_playground` (`wasm/src/lib.rs:84`) constructs `Program { kind: WasmPlayground }` and passes
it to `Driver::run` (the JS-side entry point `run_code`, `:122`)—**the single-file path**.
Therefore:

| Path consuming `proof_calls`                              | Executes proof functions? |
| --------------------------------------------------------- | ------------------------- |
| Single-file CLI (`run_file` in `src/lib.rs`, `:152`)      | **Yes**                   |
| wasm playground (`run_code` in `wasm/src/lib.rs`, `:122`) | **Yes**                   |
| `build_bytecode` (`src/lib.rs`, `:188`)                   | **Yes**                   |
| Multi-file `run` (`compile_project`)                      | **No**                    |
| `check` (`check_project`)                                 | **No**                    |
| LSP within a project (`analyze_source_in_project`)        | **No**                    |

In other words, **the existence of `wasm/` changes “proof execution has only one consumer” into “it
has three,” but all three are on the single-file side of the tree.** When the Driver is unified,
this path is already covered by `ProgramKind::WasmPlayground` (`src/driver/program.rs:31`, sharing
the same single-file stage table as `SingleFile`, `:135`); the implementation record is the
**4.2.8** row in `09-execution-wbs.md` (`wasm` now goes through `ProgramKind::WasmPlayground`,
`:274`).

(Cleanup scope—which of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative) are
unreachable in the playground scenario—is assigned to the “F2 decision” section of
`06-cleanup-inventory.md`: four wasm arms are unreachable at playground runtime but load-bearing at
compile time, while six `not(wasm32)` arms are load-bearing across the three native stage tables;
there are no low-risk items that can be deleted outright. The RFC-039 open question “build a wasm
target, or delete these branches?” is **now obsolete**: the target has been built.)

---

## Target Design

### 1. Stage model: the `Stage` enum (exhaustively enumerable, not registered at runtime)

**Core constraint: `Stage` is a compile-time exhaustively enumerable enum; runtime registration is
forbidden.** The reason is that Rust's exhaustive `match` can enforce at compile time that “a new
stage must be handled by the orchestration layer”—exactly the mechanism already proven effective by
the opcode table (RFC-039 routing table B).

```rust
// src/driver/stage.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    VendorConsistency,  // Vendor consistency verification          Project
    Discovery,          // File discovery                  Project
    Parsing,            // Lexical + syntactic analysis               PerModule
    Registry,           // Module-registry construction            Project
    RoleClassification, // Role classification (Script/Bin/…)   Project
    Typecheck,          // Type checking (including embedded proof layers)   PerModule
    DeadCodeAnalysis,   // Dead-code-family analysis              Project
    ProofExecution,     // Compile-time execution of proof functions         PerModule
    GlobalSlotAlloc,    // Global-slot allocation              Project
    IrGeneration,       // AST → ModuleIR            PerModule
    Monomorphization,   // Monomorphization                    Project
    Linking,            // Cross-module linking / IR merging       Project
}

impl Stage {
    /// All stages. When a new variant is added, both this array and the exhaustive match in `dispatch` will fail to compile.
    pub const ALL: &'static [Stage] = &[ /* All 12, in topological order */ ];

    pub fn scope(self) -> StageScope {
        match self { /* PerModule / Project */ }
    }
}

pub enum StageScope { PerModule, Project }
```

**Purpose of `StageScope`**: `PerModule` (run once per compilation unit) and `Project` (run once per
project) turn “which stages must run per module and which must run once per project” into a fact
represented by the type system. Stages with `Project` scope are structurally guaranteed by
`dispatch` to run only once—this eliminates questions such as “should `allocate_global_slots` be
called for every file?” that currently require human reasoning in `orchestrator.rs`.

**The stage table is ordered topologically rather than alphabetically**, because failure propagation
depends on the order.

#### Correction of stage ordering (according to the data flow)

**The order is determined by the data flow**:

1. **`Parsing` precedes `Registry` / `RoleClassification`**: signature collection
   (`extract_module_info`) and `ast_has_main` both consume AST products. Hiding parsing inside the
   Registry arm would make the stage table misrepresent the data flow, and multi-file parsing would
   change from one pass to two. Parse failures follow Rust-style collection semantics: the Check
   path degrades to per-file diagnostic collection, with the defective file exiting the compilation
   unit (not entering the registry, causing importers to report E5001); the MultiFile path retains
   hard abort (under FailFast, a defective file cannot produce IR, which is correct semantics and
   remains permanently pinned).
2. **`Monomorphization` follows `IrGeneration`**: monomorphization consumes IR products
   (`Monomorphizer::monomorphize(&ir, …)`, pipeline.rs).
3. **The Check form executes in `Stage::ALL` topological order**: dead-code analysis precedes proof
   (there is no data dependency between the two; the diagnostic sets are identical—C2 set semantics,
   with only intra-file diagnostic ordering normalized). The single-file path embeds dead-code
   analysis inside type checking, before proof, and therefore already follows the ALL order.
4. **The Check form has 16 data-dependency edges**: `RoleClassification` consumes Discovery's
   `used_by` edge set, and `DeadCodeAnalysis` consumes Discovery's W1006 shadowing events. E3020
   entry validation resides in the `RoleClassification` arm (Check has no Linking stage, so the arm
   holding surfaces and AST performs the validation). Intra-file diagnostic order = stage
   topological order (E3020 → typecheck → W1006/W1003/dead code → proof); the diagnostic set is
   unchanged (C2).

### 2. Obligation ledger: `Obligations` + `assert_drained()`

**Design goal**: turn “a field was produced but nobody consumed it” from an undetectable condition
into a fact assertable at compile time or test time. RFC-039 already lists this as “the single
highest-value item.”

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
    /// Each unconsumed field produces one W-level diagnostic (by default) or a hard error (in strict mode).
    pub fn assert_drained(&self) -> Vec<Diagnostic>;
}
```

**Settlement semantics (three tiers)**:

| Situation                                       | Criterion                                                             | Disposition                                                                                    |
| ----------------------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| The obligation is read by its declared consumer | The corresponding field in `Obligations` is `take()`n/marked consumed | Pass                                                                                           |
| The obligation is non-empty but has no consumer | Field is non-empty + consumer stage has run + no delivery marker      | Emit `W1090` (**emission severity `E`**; the code remains in the W family, as explained below) |
| The obligation is empty                         | The field is empty                                                    | Pass (no consumption required)                                                                 |

**The emission severity is `E`** (from 4.3.2 onward): fixing obligation discarding **changes the
diagnostic set**, while the C2 criterion requires that “the diagnostic sets across entry points be
identical.” Start with W-level observation, confirm that the criterion is usable, and then raise it
to E, so that `yaoxiang check` does not suddenly produce a large number of previously silent
`Unproven` diagnostics. The code remains in the W family (`src/util/diagnostic/codes/w1xxx.rs`); the
severity is explicitly set to `Severity::Error` at the settlement point. See implementation point
S4.

**`assert_drained()` has exactly one call site**: `Driver::run`, at the end of the stage table and
before producing `CompilationResult`.

**Companion static gate**: RFC-039 has already proposed `scripts/ci/check-obligations.py` (a field
that appears at least twice but is not read from a third file → failure). `assert_drained()` is the
**runtime** gate, and that script is the **static** gate. The two are complementary, and both are
required.

#### Implemented form of the obligation ledger (`Obligations` / `assert_drained`)

The **delivered artifacts, measured figures, and 4.3.2 interface** correspond one-by-one to code
file:line locations (implementation commit `1941cc47a`, verification tree `99079bc52`). This is also
the **third of the three “must not be silent” mechanisms** (the other two being the audit surface
and the static gate).

**1. Delivered artifacts (file:line)**

- Ledger `src/driver/obligations.rs`: 13-entry obligation inventory `INVENTORY` (`:201`, field
  names/consumer stages/red list), **non-obligation field registry `NON_OBLIGATION_FIELDS` (`:175`,
  9 entries with rationales)**, delivery-marker ledger `DeliveryLedger`, pure settlement function
  `settle_obligations` (`:577`), external emission `emit_obligation_diagnostics` (`:654`),
  non-consumer gating `consumer_visible_unit` (`:538`), skip criterion `consumer_stage_skipped`
  (`:549`), IrGeneration delivery set `IR_GENERATION_DELIVERED` (`:285`), and W1090 code-string
  constant `OBLIGATION_UNDRAINED_CODE`.
- **Sole settlement point**: at the end of the stage table in `Driver::run`, before `into_outcome()`
  produces `CompilationResult`—`src/driver/mod.rs:110` (`State::assert_drained`,
  obligations.rs:570). The early-return path for `Aggregation::FailFast` settles as well (the ledger
  must balance).
- **Seven delivery points** (one per arm; removing any one makes runtime W1090 fire): ProofExecution
  `src/driver/arms.rs:554` (`proof_calls()` is the sole outward read path from `TypeCheckResult` for
  this obligation, `types.rs:170`); IrGeneration `arms.rs:672` (Check) / `:726` (Embedded) / `:781`
  (SingleFile·WasmPlayground) / `:842` (MultiFile)—four instances of the same delivery point:
  `AstToIrGenerator::new_with_type_result` / `middle::generate_ir_with_context`; Monomorphization
  `arms.rs:936` (single-file direct request-table read) / `:1221` (MultiFile·Check: aggregation in
  the Linking arm, `driver/helpers.rs:295` reads each unit's `instantiation_requests`).
- Audit surface: `DriverOutcome.obligations` (`src/driver/state.rs:73`) =
  `ObligationSettlement{ findings, pairs, empty, consumer_stage_absent, consumer_stage_skipped, delivered, drained_kinds, emitted }`;
  the conservation equation
  `pairs = empty + consumer_stage_absent + consumer_stage_skipped + delivered + findings.len()` is
  pinned by test cases.
- Diagnostic code: W1090 is registered at `src/util/diagnostic/codes/w1xxx.rs:32`
  (`span_exempt=true`, with the rationale written above the entry at `:26-31`—settlement granularity
  is “unit × obligation,” there is no user-indicatable source location, so no dummy span is
  inserted); text for six languages is in `locales/*.json`. **Emission severity**: from 4.3.2 onward
  it is **error** (the same code is raised to E, as described in section 3)—determined by the
  explicit `.severity(Severity::Error)` in `to_diagnostic` (obligations.rs:444); the code itself
  remains in the W family.
- Static gate: `scripts/ci/check-obligations.py`; new CI job `obligations`
  (`.github/workflows/ci.yml:140-155`, including `--selftest`).

**2. Cell-by-cell implementation of the three-tier table + two additional tiers**

| Situation in the three-tier table above         | Implementation criterion                                                                                                       | Code                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ---------------------- |
| The obligation is read by its declared consumer | **A delivery marker exists** (the correspondence between marker and real read is reconciled by the static gate; see section 5) | obligations.rs:618-623 |
| The obligation is non-empty but has no consumer | Non-empty + consumer stage has run + no marker → W1090 (**error severity**, see section 3)                                     | obligations.rs:624-630 |
| The obligation is empty                         | `Obligation::is_produced` determines emptiness field by field → pass                                                           | obligations.rs:587-591 |

Two **additional tiers** (user ruling on 2026-10-13; not included in the sketch):

1. **S1**: The obligation's consumer stage is absent from this `ProgramKind`'s stage table → **not
   considered outstanding** (obligations.rs:593-597). Evidence: `LSP_STAGES` has no
   IrGeneration/Monomorphization (program.rs:112-119), and `EMBEDDED_STAGES` has no Monomorphization
   (`:121-126`).
2. **Skip exemption**: The consumer stage is skipped due to `SkipReason::UpstreamFailed` /
   `ConfigDisabled` → not considered outstanding (obligations.rs:598-602). `NoObligations` does
   **not** grant an exemption—a non-empty obligation paired with a stage that acknowledges having no
   obligation is precisely an unbalanced ledger and must be reported.

**3. External-emission convention (ruling “C”) and the measured figures behind it**

**4.3.1 (observation period)**: this mechanism externally emits **only W-level** diagnostics
(W1090); **there is no strict switch**. **4.3.2 (final state, user ruling A on 2026-10-13)**: **the
same code is raised to E**—the `W1090` code remains unchanged, while the emission severity is raised
to `error` (explicit `.severity(Severity::Error)`, `to_diagnostic` obligations.rs:444); **no new E
code is added** (two codes for the same fact would constitute parallel representations). **The
upgrade changes only the emission severity, not the emission conditions**. **This is a D-class
breaking item under D59 (changes externally observable behavior), registered faithfully**: healthy
programs emit nothing (no diagnostic is emitted when all obligations have delivery markers), so
existing corpora and user programs are unaffected (342/342 “difference: empty”); however, when a run
actually encounters an undelivered obligation, that diagnostic **counts toward `error_count`,
renders as `error[W1090]`, and produces a nonzero exit code**—unlike the previous behavior in which
“W level does not block compilation.” The convention that code family and emission severity are
decoupled has been registered in RFC-013's “Emission channel” section (a code prefix determines only
numerical family membership; severity is determined by the explicit severity at the construction
point). Mechanical facts (measured): severity uses the explicit `.severity()` if present; otherwise,
“a code beginning with `W` → Warning” (`codes/builder.rs:186-203`); the registry's `ErrorCategory`
does **not** participate in severity determination. Exit code is determined by
`(error_count, warning_count)` (`util/diagnostic/command.rs:87`) and `--deny-warnings`
(`src/main.rs:567-568`); **since 4.3.2, W1090 follows the explicit error severity and therefore
counts toward `error_count`.**

**Red-list fields do not enter the user-visible diagnostic stream** (captain ruling C on 2026-10-13;
the current red list has been reduced to zero, as described in section 4), for a reproducible
reason:

- Ruling A (external emission at W level), measured cost: `interface_impl_registry` is populated
  from the typecheck pre-registration table, is **always non-empty**, and the diagnostic externally
  emitted per compilation unit is therefore a **constant signal** with no discriminating power. Yet
  it would break three existing external contracts—“clean programs emit no diagnostics / LSP emits
  no diagnostics / `warning_count == 0`”: `cargo test --lib --all-features` measured **12 existing
  test cases turning red**, of which **8 were on out-of-scope paths**
  (`orchestrator/tests/namespace_data_access.rs` ×5, `lsp/handlers/tests/diagnostics.rs` ×2,
  `util/diagnostic/tests/mod_tests.rs` ×1; the other 4 were under `src/driver/tests/`). The corpus
  baseline changed in 24/342 fixtures, and the only feasible modification would be “filter W1090 out
  of zero-diagnostic assertions,” i.e. weakening an existing criterion.
- Ruling B (downgrade to Info level) would still break 9/12 of the list-style assertions, and Info
  is not “emitted according to the ruling's severity.”
- Ruling C, measured: **zero changes to existing test cases**, **zero changes to the corpus
  baseline** (342/342 “difference: empty, behaviorally equivalent”), and runtime W1090 became a
  **discriminating regression detector**—it remains silent throughout the healthy tree and fires
  when any delivery marker is removed (all three delivery points underwent marker-removal mutation
  testing; removing the marker in the Check arm produced two `warning [W1090]` diagnostics from the
  CLI `check`).

The red list's “must not be silent” property is carried by three mechanisms: ① the audit surface
`DriverOutcome.obligations.findings` (present on every run, including WBS IDs and evidence
pointers); ② `check-obligations.py`, which prints the red list on every run (currently empty) +
stale detection; ③ this section.

**4. Current state of the red list (cleanup closure) and implementation records for
3.4.4/3.4.5/3.4.9**

The red list has gone from 3 → **0**; all three cleanup tasks were completed on 2026-10-13:

Note: the line anchors below record the file state **as of 2026-10-22**. After P5 (2026-10-26) split
the checker into `checker.rs` + `checker/{semantic_tokens,refinement,annotations}.rs`, line numbers
in `checker.rs` shifted as a whole. The anchors below no longer correspond to the current file and
are retained solely as historical citations.

- **3.4.4 `variant_ctor_calls` → delete the field**. Its declared responsibility (“ir_gen generates
  CreateVariant”) is equivalently fulfilled by in-place shape detection on the IR side:
  `src/middle/core/ir_gen.rs:7448 fn detect_variant_ctor_call` (the same AST shape
  `FieldAccess{Call(Var)/Var}` + declaration order obtained from `sum_type_variants`); the call site
  at `:7496` replaces the entire Call with `CreateVariant`. The function's documentation explicitly
  states that “span keys are unreliable across systems (the two ends interpret Call-node spans
  differently), so detection is performed in place”—**wiring a consumer side would reintroduce the
  already-fixed span-mismatch defect**. Deletion surface: the field in `types.rs`, collection at
  `checker.rs:1489-1493/:1565`, the collection chains in `inference/expressions.rs` and
  `inference/statements.rs`, and the `VariantCtorCall` structure in `environment.rs`;
  `infer_variant_ctor_call`'s type inference and all diagnostics remain **unchanged**.
- **3.4.5 `method_overload_ir_names` → delete the cross-stage mirror** (retain it in the in-phase
  candidate-name table and `overload_resolutions`). All read/write sites: written in phase
  (`environment.rs:205-219`, registered in the same order as `method_overloads` → `checker.rs:972` →
  `inference/statements.rs:2871-2874` → `inference/expressions.rs:498`), read in phase (the decision
  point at `expressions.rs:4490-4550`; on the sole match, `:4550` writes `overload_resolutions`);
  what was deleted is the **zero-reader mirror** at `checker.rs:1558` that was poured into
  `TypeCheckResult`. Naming facts remain expressed at a single point: the candidate-name table (in
  phase) + span-keyed decisions (cross-stage, `ir_gen.rs:380` construction and `:7632/:7705`
  consumption); the definition-side mixed-compilation name is computed independently by
  `method_def_ordinals` (`:1828`).

- **3.4.9 `interface_impl_registry` → reclassified as an in-tree fact** (user ruling A; see the
  reclassification record in §Obligation fields above). What was deleted is the documentation
  comment's **claim** that the table is “mirrored for middle/LSP consumption” (`types.rs:47-48`);
  the field and its in-phase consumption remain (`operator_interfaces.rs:623` operator queries,
  seven constraint-solving queries in `src/frontend/core/sema/inference/expressions.rs`
  (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), and the read-only accessor at
  `src/frontend/core/sema/checker.rs:214` (`:214-217`)); registration
  `src/driver/obligations.rs:150`. **Why not wire up a consumer side**: the table's content is an
  environment mirror populated from the typecheck pre-registration table (always non-empty). If LSP
  genuinely needs it, it must follow a new registration under 4.6.x; manufacturing a consumer for a
  field that “does not require cross-stage consumption by design” would introduce a fake obligation
  into the ledger.

After the cleanup, the **field census is closed by “obligation inventory ∪ non-obligation field
registry (`NON_OBLIGATION_FIELDS`, with rationales)”**—criterion 1 of the gate enforces reverse
containment end to end (adding a field without registration / deleting a field without
synchronization immediately turns the gate red). The red-list **mechanism** is retained: stale
detection under gate criterion 4 and the `--selftest` `stale-red-list` fixture continue to cover its
detection surface; future re-registration requires an explicit ruling.

Along with the cleanup, the convention changed as follows: obligation inventory 16 → **13**
(`INVENTORY` / `Obligation::ALL` / the §Obligation fields table in this document); the gate's
`--selftest` now covers seven fixture categories (adding “unregistered field,” “stale anchor,” and
“empty red list”), as shown in
`tests/baselines/obligations-gate/{stale-manifest,stale-struct,stale-red-list,unregistered-field,stale-anchor}/`.

**5. Actual criteria of the static gate (9.2)** (three hard criteria beyond the sketch's one
sentence)

1. **Three-way reconciliation + reverse containment (F2) + anchor validation (F1)**: `INVENTORY` in
   `obligations.rs` ↔ the `TypeCheckResult` field definitions ↔ the “§Obligation fields” table in
   this document (including the table header's count declaration); any drift turns the gate red;
   furthermore, the set of `TypeCheckResult` fields must be **exactly equal** to the “obligation
   inventory ∪ non-obligation registry (`NON_OBLIGATION_FIELDS`, with rationales)”— adding a field
   without registration, deleting a field without synchronization, a non-obligation registration
   without a rationale, or overlap between the two tables all turn the gate red immediately;
2. **Read evidence**: every non-red-list obligation must have a real read in the **declared consumer
   file** (`.fieldname` member access; comments/tests/strings do not count)—this makes “delivery
   marker ↔ real downstream read” a hard criterion (the primary risk of mechanism A is precisely
   drift between the two);
3. **Delivery markers**: every non-red-list obligation must be marked at a delivery point;
   conversely, red-list entries must not be marked;
4. **Red-list stale detection**: red-list fields must have zero real reads (growing a consumer turns
   the gate red), and every entry must carry a WBS ID and evidence pointer; there is also
   `--selftest`: it includes negative/positive fixtures, with negatives necessarily red and
   positives necessarily green (proving that the detector is not a no-op).

**6. Deviations from the sketch above, point by point**

1. The sketch's `pub struct Obligations { …fields… }` **does not duplicate the fields one by one**:
   the obligation data remains owned by `TypeCheckResult`, and the ledger records only the
   “inventory + delivery markers + settlement conclusion.” The reason is that duplicating the data
   creates two sources of truth (the fields are produced separately by the checker's typecheck and
   ownership layers), which will inevitably drift; the cross-layer data plane should also not be
   copied into the orchestration layer.
2. The sketch's `take()` / “mark consumed” **was not adopted**; it was replaced by an `is_produced`
   emptiness check + `DeliveryLedger` delivery markers. The reason is that an obligation and its
   product are the same data, and `take()` would remove what downstream code needs; moreover, 11
   IrGeneration obligations take the form of “handing the complete `&TypeCheckResult` to ir_gen,” so
   they cannot be taken field by field.
3. The sketch's signature `pub fn assert_drained(&self) -> Vec<Diagnostic>` → the actual
   `State::assert_drained(&mut self)`: conclusions are written to `DriverOutcome.obligations`, while
   diagnostics are routed by `ProgramKind`: Check/Lsp use the per-file collection channel; other
   forms are routed **by severity** (from 4.3.2 onward, W1090 is E-level)—single-file uses
   `PipelineError::TypeCheck` (the obligations.rs:654 emission arm), whereas multi-file/embedded
   record a separate `OrchestratorError` failure (otherwise `result.errors` has no consumer). The
   reason is that returning `Vec<Diagnostic>` would discard form-based routing—Check diagnostics
   must be attributed per file.
4. The first tier's criterion changed from “the obligation is read by its declared consumer” to “a
   delivery marker exists”; “marker ↔ real read” is handled by the static gate (criterion 2 in
   section 5).
5. The second tier's “raise to E level in `strict` mode” **did not use a strict switch**; it was
   replaced by **4.3.2's same-code elevation to E** (raised to E even without a strict switch,
   because zero emission in the healthy state is sufficiently safe, R4).
6. The static-gate criterion was upgraded from “a field appears at least twice but is not read from
   a third file” to the four criteria in section 5.
7. The two additional tiers in the sketch (S1 and the skip exemption) are described in section 2.
8. The single test name `test_obligations_drained` mentioned in the S1/S4 tables was actually
   implemented as **20 test cases** in `src/driver/tests/obligations.rs` (initially an `#[ignore]`
   skeleton → turned green; red-state record: after removing the sole settlement point, `pairs: 0`
   and six failures). The S1/S4 rows have been synchronized with the actual file.

**7. Implementation record for 4.3.2 (severity assignment + gate hardening)**

- **Inputs for the field-by-field review**: `ObligationSettlement.drained_kinds` (the obligation
  kinds actually drained in a given run, available per run) and the five counts (the conservation
  equation in section 2); together with the audit surface `findings`, these provide the fact “has
  this field ever been consumed by any entry point?”
- **Severity: same-code elevation to E has landed** (2026-10-13 user ruling A; see the final-state
  registration in section 3 and the D59 D-class breaking-item declaration). Implementation surface:
  explicit `.severity(Severity::Error)` in `to_diagnostic`; the emission arm routes through the
  error channel by severity. Mutation evidence: removing any delivery marker → that form's
  compilation fails and `check` returns a nonzero exit code (`error [W1090]`); after restoration,
  the healthy state emits nothing (corpus 342/342 with zero changes). Locale text in all six
  languages states that the “W-family code's emission severity is error.”
- **Gate hardening (F1/F2, both landed)**:
  - **F1/R2 anchor validation**: the gate now parses `file:line` anchors in **non-obligation
    registration rationales and red-list evidence**, validating that “the file is locatable
    (uniquely) + the line number is registered + the symbol immediately following the anchor
    actually appears in the anchored file”; an anchor pointing to a nonexistent symbol turns the
    gate red. It includes negative fixtures in `tests/baselines/obligations-gate/stale-anchor/` (one
    each for a nonexistent symbol and an out-of-range line number). Note: the red list is currently
    empty, so the actual landing point for this criterion is the **non-obligation registry** and
    future evidence pointers (the same code path).
  - **F2/R3 reverse containment**: the gate outputs “`TypeCheckResult` field count − obligation
    count − non-obligation registry count = difference”; a nonzero difference turns the gate red; it
    includes a negative fixture in `unregistered-field/` (a new field in the struct without
    registration).
- **Informational item F3**: the `SkipReason::UpstreamFailed` exemption is unreachable from real
  entry points (a unit whose typecheck fails does not retain its `type_result`, so no obligation
  exists in the first place); this tier's semantics are pinned by a synthetic `State` test case,
  while real end-to-end coverage only exercises `ConfigDisabled` (t3 T06).

**8. Closure of 4.3 secondary tasks (red list reduced to zero + final E-level obligation
diagnostic)**

**8.1 Three-round implementation timeline** (each item corresponds to code file:line; this round
only records conclusions and does not change code)

| Round                     | Conclusion                                                                                                                                                                                    | Code anchor                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 4.3.1 ledger goes live    | `State::assert_drained()` sole settlement point; 13-entry obligation inventory + delivery markers + three-tier settlement; audit surface `DriverOutcome.obligations`                          | Call site `src/driver/mod.rs:110`; settlement `src/driver/obligations.rs:577`; emission `:654`; seven delivery markers `src/driver/arms.rs:554/:672/:726/:781/:842/:936/:1221`                                                                                                                                                                                                                                                                                             |
| 3.4.4 cleanup             | `variant_ctor_calls` field deleted—the declared responsibility is equivalently fulfilled by in-place shape detection on the IR side                                                           | `src/middle/core/ir_gen.rs:7448` (`detect_variant_ctor_call`), `:7496` (call site)                                                                                                                                                                                                                                                                                                                                                                                         |
| 3.4.5 cleanup             | `method_overload_ir_names` cross-stage mirror deleted (retained in the in-phase candidate-name table + `overload_resolutions`)                                                                | Decision consumption point `ir_gen.rs:380/:7632/:7705`; definition-side `method_def_ordinals` `:1828`                                                                                                                                                                                                                                                                                                                                                                      |
| 3.4.9 cleanup             | `interface_impl_registry` reclassified as an **in-tree fact**: delete the “mirrored for middle/LSP consumption” declaration, retain in-phase consumption; obligations 14 → 13, red list 1 → 0 | Declaration carrier `src/frontend/core/sema/types.rs:52` (field declaration line; its doc comment is at `:47-51` of the same file, rewritten under ruling A); in-phase consumption `src/frontend/core/sema/operator_interfaces.rs:623`, `src/frontend/core/sema/inference/expressions.rs` seven sites (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), `src/frontend/core/sema/checker.rs:214` (read-only accessor `:214-217`); registration `src/driver/obligations.rs:150` |
| 4.3.2 severity assignment | **Same code raised to E**: explicit `.severity(Severity::Error)`, code remains `W1090`; external emission routes through the error channel by severity (first failure takes priority)         | `src/driver/obligations.rs:450` (severity), `:676-699` (E-level branch); registration of the code-family/severity decoupling convention is in `src/util/diagnostic/codes/w1xxx.rs:26-36`                                                                                                                                                                                                                                                                                   |

**8.2 Closure conclusions**

- **Red list reduced to zero**: the number of entries in `INVENTORY`
  (`src/driver/obligations.rs:201`) whose `red_list` is `Some` = **0**
  (`git grep -c 'red_list: Some' -- src/driver/obligations.rs` → 0). The **mechanism is retained**:
  `RedListEntry` (`:120`), `Obligation::red_list()`, the gate's criterion 4 stale detection, and the
  `stale-red-list` fixture; the gate outputs “red list: 0 entries—cleanup complete.”
- **Final obligation-diagnostic severity: E**: the **code and W-family membership of `W1090` remain
  unchanged**, while the emission severity is `error` (final state under D5, user ruling A on
  2026-10-13). This is a **D59 D-class breaking item** (changes externally observable behavior),
  registered in both section 3 of this document and RFC-013's “Emission channel” section; **zero
  emission in the healthy state ⇒ no impact on existing corpora or user programs** (corpus 342/342
  “difference: empty,” zero IR snapshot drift; t11's independent verification and t12's re-review
  each checked it).
- **Field census closed**: the set of `TypeCheckResult` fields = the obligation inventory ∪ the
  non-obligation registry (8 entries, `src/driver/obligations.rs:150`, each with a measured
  consumption-surface rationale); gate F2 explicitly outputs the difference (currently
  `21 - 13 - 8 = 0`).
- **No unimplemented promises remain**: all hardening items registered in this section have landed
  (F1/F2/F4/F5; see sections 5, 7, and 8); the only two items not closed are the **known boundary**
  in 8.4 and t7 F5, which was converted into an issue; neither is an unimplemented criterion of this
  mechanism.

**8.3 Disposition status of findings from each acceptance/review round** (explicitly identified for
every item)

| Source        | Finding                                                                                                                                                                                           | Status                                                                                                                                                                                                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| t3 F1 / t4 R2 | Red-list evidence consists of plain-text pointers, so a removed replacement consumer would become silently stale                                                                                  | **Landed**: gate F1 anchor validation (file locatable + line registered + symbol anchor, `scripts/ci/check-obligations.py:251`); negative fixtures in `tests/baselines/obligations-gate/stale-anchor/`                                                                                |
| t3 F2 / t4 R3 | Gate criterion 1 lacks reverse containment; adding a new field without registration silently passes                                                                                               | **Landed**: F2 explicitly outputs the difference (`:577`) + F4 definition-line reconciliation (`:455`) + F5 range reconciliation; negative fixture `unregistered-field/`                                                                                                              |
| t4 R4         | The W-only versus elevated-to-E convention was not registered                                                                                                                                     | **Landed**: section 3 and 7 of this document + RFC-013 “Emission channel” + W1090 help text and error_output examples in the six `locales/*.json` files                                                                                                                               |
| t7 F5         | Dead-code analysis miscounts references to overloaded methods (a legal overload is falsely reported as `W1005`)                                                                                   | **Converted into issue `#450`**, assigned to WBS **4.9 Correct implementation of the reference pool** (registration in the 4.9 row of `docs/src/dev/architecture/09-execution-wbs.md`)—not part of this secondary task                                                                |
| t11 F7        | Under the gate's `--root` mode, F1 does not cover anchor promises in prose comments at the top of a module                                                                                        | **Known boundary** (see 8.4)                                                                                                                                                                                                                                                          |
| t11 F8        | Validator-side self-record: mutation-driven validation once wrote to the main repository by mistake (immediately cleared with `git restore`; the affected round's output was discarded and rerun) | **Informational** (not a deliverable defect)                                                                                                                                                                                                                                          |
| t11 F9        | An intermediate main-repository state (unstaged files making this document's table header inconsistent with `INVENTORY`) triggered a red gate                                                     | **Informational / resolved**: the frozen commit is self-consistent and passes; “directly committing an intermediate state turns the gate red” is precisely F2/F4's intended behavior                                                                                                  |
| t12 F12-1     | This document states the struct range as `16-73`, while the actual range is `16-76` (three comment lines were added at t9 without mechanical reconciliation)                                      | **Landed + mechanized**: range corrected to `16-76`, and gate **F5** added (range anchor; an incorrect value turns the gate red); related numbers were aligned by grep (`17 → 20 test cases`, `16 span-keyed fields` → 13)                                                            |
| t12 F12-2     | In the multi-file form, settlement once overwrote the first failure (the type error in `zzz.yx` was covered by W1090)                                                                             | **Fixed** (the captain amended the commit message to document this): the `failure.is_none()` guard at `src/driver/obligations.rs:686`; the regression is caught by an **existing pinned test**, `test_driver_run_multi_file_proof_error_yields_to_typecheck_error`, not by a new test |

**8.4 Known boundaries (registered items, not unimplemented promises)**

- **F1's scanning surface**: anchor validation covers only text in **registered
  entries**—non-obligation registration rationales (`NON_OBLIGATION_FIELDS`) and red-list evidence;
  **`file:line` promises in prose comments at the top of a module are outside the scanning surface**
  (no currently registered entry is affected). If an anchor promise is written in a module header in
  the future, it must either be **covered by human review** or the F1 scanning surface must be
  expanded—either option is acceptable, but leaving it unmanaged by default is not.
- **The gate's static boundary**: set-level validation of delivery markers resides on the static
  side (criterion 3), and removal of a single arm is covered by **runtime settlement**— static +
  runtime is the intended design form, not a gap (t11's M11A/M11B/M11C mutation validation covered
  both directions).

#### Implemented form of cross-layer contract keys (`PlanId`)

The two span-keyed obligations (`release_plan` / `overload_resolutions`) have been changed to
**structural-identity keys** (`PlanId`) under RFC-039 **D20**. The implemented form, criteria,
classification basis, and known boundaries are recorded below; the definition lines are still
reconciled by gate **F4** (the line numbers in the two rows above are current code facts).

**1. Implemented form (carrier choice A: `PlanId`)**

The key is a **structural identity** carried along with the AST node, no longer relying on the
positional coincidence of “both sides computing a span separately”: `PlanId` (`src/util/plan_id.rs`,
a monotonically increasing `u32`, unique within a compilation unit, with `UNPLANNED = u32::MAX`
representing synthesized nodes outside the parser) is issued by the **sole allocator**,
`ParserState::alloc_plan_id`. There are two carriers: `Stmt.plan_id` (statement identity →
release-plan ownership and consumption) and `Expr::Call.plan_id` (call-site identity →
overload-decision production and consumption); `Expr::call` is the repository's sole call-expression
constructor, and all synthesized calls outside the parser are recorded as `UNPLANNED` (**not
consumable**, as described in section 2).

- `release_plan`: `drops` is a `HashMap<PlanId, Vec<String>>` (`layers/ownership.rs`), and the sole
  consumption entry point is `ReleasePlan::consume(stmt)`—**the read and the accounting occur in the
  same invocation**; `ir_gen.rs:360` reads it and `:3103` uses it (statement identity is provided by
  `walk_stmt`'s set/restore operations + the CFG-node→statement-identity table; Drop at scope exit
  belongs to the last statement in that scope).
- `overload_resolutions`: `OverloadResolutions` (table + consumption ledger **in one object**),
  produced at `inference/expressions.rs:4550` (written by call-site `PlanId`, with dispatch
  destructuring and passing through `Expr::Call { plan_id }`), consumed at `ir_gen.rs:7697` (with
  binding) / `:7772` (without binding) through `OverloadResolutions::get` (a hit is recorded).

**2. Consumption-reachability settlement (reuses the 4.3 ledger; no second system is created)**: the
consumption ledger is a **single implementation**, `ConsumptionLedger<K>`
(`src/util/consumption.rs`), with each of the two tables holding one instance; when
`generate_module_ir` returns successfully, both ledgers are marked as having “completed one full
round” at the **same point** (`ir_gen.rs:1095` release plan / `:1097` overload decisions); there is
a single three-state mapping (`src/driver/obligations.rs`'s `consumption_state`), and the sole
settlement point connects one row for each of the two obligations—a nonempty difference produces an
**E-level W1090** (same code elevated to E, under the convention in section 3). The exemption
criterion hangs off the **ledger's own completion marker** (not whether `unit.ir` exists), so the
Check form's removal of the IR product does not constitute an exemption.

**3. D59 classification basis (class C, red before green)**: before the change,
`Type.method(positional argument, name = value)` **silently produced the wrong answer** (measured:
`r: Int = t.pick(1, a = 2)` compiled cleanly and printed `1` instead of `20`—the selected candidate
was discarded, falling back to the last binding in definition order); after the change, the same
program fails at compile time with `error [W1090] ... produced key was not consumed`. The chosen fix
is **loud**, rather than “put the decision's name into the call with the named argument”: the latter
would lose the named argument and merely replace one silent failure with another (final-state
semantics are documented in [09](./09-execution-wbs.md) §3.14 / issue #452). Also: `Drop`
instructions are a no-op in the interpreter (`src/backends/interpreter/executor/ops/control.rs`
wildcard arm only calls `advance()`), so changing release-plan key migration does not alter runtime
behavior—the corpus's 342 zero-difference entries are empirical evidence of this.

**4. Criteria and evidence**: the D41-equivalent criterion `test_release_plan_spans_consumed`
(settled by `PlanId`) and the new `test_overload_resolutions_consumed` (per-file
lex→parse→typecheck→ir_gen over the corpus; **the difference must be empty + an evidence-surface
floor**: the number of files that produced a decision is `≥ 1`, the number of genuinely consumed
entries is `≥ 2`, with no whitelist); the pinned decision-shape cases are in
`src/frontend/core/sema/tests/overload_resolutions.rs` (expected return / positional argument /
type-body binding / `?` operand / pure named / positional + named / ambiguous / variant construction
/ unallocated identity). Mutation-driven validation: shifting a consumption key by one position ⇒
criterion turns red + a real program emits `error [W1090]` + the corpus gate shows a difference;
restoration turns it green again. Gate figures: `check-obligations.py` PASS, corpus 342 entries with
zero difference, `cargo test --lib` 2712 passed / 0 failed (zero IR snapshot drift).

**5. Known boundaries (registered items, not unimplemented promises)**: the **binding-free
consumption point** at `ir_gen.rs:7766-7790` is currently **unreachable** within the corpus and test
surface (method declarations uniformly take the binding-bearing consumption path through
`register_type_bindings`), so the keying correctness of this branch **has no red state with which it
can be falsified**; the reason for retaining it is that it is the symmetric branch of the
binding-bearing path, and deleting it would rewrite the “method call without `type_bindings`” shape
into silence. This is recorded by independent validation (t5 F-1) and re-review (t6 F2); **no new
task is opened**.

### 3. Unified Driver: a single `dispatch`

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

**`stages()` may only be one of the six predefined combinations above (one per `ProgramKind`);
callers may not freely supply an array.** This is the key constraint preventing the `Program`
abstraction from degenerating into “a free parameter that can accept anything,” and is asserted by
`test_program_stage_coverage`.

```rust
// src/driver/mod.rs
pub struct Driver { config: CompileConfig }

impl Driver {
    pub fn run(&mut self, program: Program) -> Result<CompilationResult, DriverError> {
        let mut state = State::new(program);
        for stage in program.stages() {
            // Topology determines whether to skip, not the stage's return value
            if !state.deps_satisfied(stage) {
                state.record_skipped(stage);   // Must produce a diagnostic; see below
                continue;
            }
            match stage {                            // Exhaustive match
                Stage::VendorConsistency => { self.vendor_consistency(&mut state)? }
                Stage::Discovery         => { self.discovery(&mut state)? }
                // … 12 arms; not one may be missing
            }
            if state.should_abort() { break }
        }
        state.obligations.assert_drained();           // Sole settlement point
        Ok(state.into_result())
    }
}
```

#### Implemented form of the `Driver` (equivalent to the sketch, with fields relocated)

Field and channel relocation relative to the sketch (semantically equivalent):

1. The three-state `StageOutcome` from §4 is not returned by the stage arms; it is expressed through
   `State` failure flags + `Aggregation` gating (Continue / Warn / Abort semantics remain unchanged,
   eliminating per-arm boilerplate).
2. `Driver` has no `config` field—the sole source of configuration is `Program.config` (the “avoid
   mutable global state in Driver” determination in §5 covers the sketch's field).
3. `Skipped` diagnostics in 4.1.3 are recorded only in the internal `DriverOutcome.skipped` ledger
   and are not externally emitted—the S2 “deliberately fix no bugs” zero-difference criterion
   requires this; external emission accompanies the 4.3 obligation ledger.
4. The visibility of the `proof_execution` module is relaxed to `pub(crate)`: the driver arm is the
   sole new caller (L1→L2 is an allowed direction); existing orchestrator call sites are restored to
   their proper visibility after their migration in 4.2.
5. In the multi-file form, ProofExecution is an independent stage and runs **after all type
   checking** (A1, user ruling on 2026-10-09): `compile_project` originally interleaved proof
   execution with the per-file typecheck loop (file N's proof ran before file N+1's typecheck). For
   a single failure, both are byte-for-byte identical; in the multiple-failure scenario “file 1
   proof failure + file 2 typecheck failure,” the first reported error changes from the proof error
   to the typecheck error (pinned by a test).
6. `DriverOutcome` carries products through separate channels by `ProgramKind`: `result` (pipeline
   contract) / `module` + `failure` (orchestrator contract, 4.2.1)—the external error contracts of
   the entry points (PipelineError / OrchestratorError) are not types that the Driver can unify.
7. The Check channel has landed (4.2.2): `DriverOutcome.check_diagnostics` carries per-file
   diagnostics (every discovered file has an entry, with an empty Vec for clean files—the existing
   `check_project` contract); the Discovery product is extended to a three-part tuple of “file set +
   used_by edge set + shadowing events” stored in State (the MultiFile form has no downstream
   consumer; it is merely recorded and not externally emitted); per-file parsing on the check path
   is reduced from two passes to one in accordance with the C3 topology.
8. The Lsp form has landed (4.2.3, source-based routing decision, user decision on 2026-10-09):
   parse failures for on-disk files use Check's option B (collect the error and exit the compilation
   unit—both sides degrade consistently); parse failures for edited buffers retain the partial AST
   and continue type checking (the editor philosophy—intermediate typing states should not make
   semantic functionality disappear). The Discovery arm for Lsp preserves buffer source over stale
   on-disk content; Typecheck under Lsp checks only the target file (other units are present only to
   supply the registry with signatures); the principle of normalizing intra-file diagnostic order
   extends to LSP (typecheck diagnostics → W-code warnings → proof errors). The old LSP
   behavior—hard aborting on an unrelated on-disk file's parse error and having the handler silently
   fall back to the single-file path—is fixed in this step.
9. The Embedded form has landed (4.2.4): `Program` gains a `shared_registry` field—the embedded-std
   module is a child compilation, and the registry is an **input**, not a product (EMBEDDED_ STAGES
   has no Registry stage); the #94 SymbolTable-sharing contract is thereby made explicit in the
   program declaration rather than depending on “the caller remembers to pass the same registry.”
   The error-path text is normalized from `<std.test> (embedded std)` to the unit virtual path
   `<std/test>` (compiler-internal error surface only; no test pins it). All four orchestrator entry
   points have now migrated to the Driver.
10. Standalone check is unified (4.2.5, ruling A + IR-stage ruling, 2026-10-09): the Check form
    faithfully carries single-file semantics for programs without a project root—the warning surface
    covers only the entry file (neighboring files receive errors only, to avoid false positives);
    relative `use` paths are resolved relative to the importer's directory, matching rustc's
    single-file mod behavior. The CHECK stage table adds GlobalSlotAlloc + IrGeneration: the old
    standalone path (the full pipeline) already ran IR generation, and errors such as
    E3019/E1014/E1015 are produced only by ir_gen (empirically verified by the runner gate).
    IrGeneration in the Check form is pure checking and does not consume IR; the Script/Bin
    distinction is expressed by module_key's None/Some (the existing E3023 switch, ir_gen.rs:1660).
    Monomorphization is not included in CHECK (it produces only resource-limit/internal errors and
    has no corpus dependency). **〔Withdrawn on 2026-10-10 following empirical verification in
    3.4.8〕**—the claim that there is “zero corpus dependency” is merely evidence from a blind spot
    caused by the corpus having no pathological-recursion fixture; E3005 is the sole compile-time
    defense for this class of program. See note #14. Incidental fix for a latent defect: the
    Registry arm's repeated harvesting of registrations for embedded-std units overwrites the native
    half already merged by with_std() (false E1043)—embedded units now skip duplicate registration.
11. The LSP single-file fallback is unified (4.2.6): the manual lex→parse→check_module_collect_all
    sequence in `run_diagnostics` is deleted and replaced by
    `Program { kind: SingleFile, aggregation: CollectAll }`—LSP and the CLI now use the same Driver.
    In the SingleFile+CollectAll form: Parsing collects all parse errors and retains the partial AST
    to continue type checking (the editor philosophy extends the 4.2.3 ruling; the stage is not
    marked failed, because otherwise topological skipping would mean typecheck never runs);
    Typecheck dispatches to the `check_module_collect_all` free function. The LSP single-file path
    now adds proof (E4018), W-code warnings (W1001–W1005, pinned by tests) and IR-level errors;
    lexical failures now report real diagnostics (the old synthesized “E0001 lexical error” text
    disappears along with the deleted sequence—real diagnostics carry precise spans, with no
    information loss).
12. `check_module` / `check_module_collect_all` verified line by line (4.2.7, mandatory C5 item):
    the two entry points had already converged separately—at the mod.rs layer,
    `check_module_inner(ast, env, collect_all)` uses a single Boolean, and at the checker layer,
    `check_module_impl(module, collect_all)` does likewise; the only divergence was
    `init_body_checker(collect_all)` → `set_collect_all_errors`, with both pass-3 and drain modes
    running and the difference carried by whether `collected_errors` is empty; the five collection
    points in statements.rs (function body/use/for/block/while). Verification also confirmed and
    fixed a duplicate-diagnostic defect: the collection points put the first error into both
    collected_errors and the Err return channel, and pass-3's add_error for Err produced two copies
    of the same code, span, and message (up to ×3 when nested); two additional independent
    mechanisms were found: duplicate visits to annotation-validation signature parameters and whole
    annotations (E1003/E1103), and duplicate emission at the same point in the ownership layer
    (E2014/E2018). The fix is at the module-result boundary: deduplication by (code, span,
    message)—diagnostics are positional facts, and duplicates carry no information; 63 corpus
    entries had duplicate copies removed, with zero drift in the run column and exit code (the
    apparent “duplicate” in borrow_conflict_err is an artifact of the baseline tuple format not
    including the column number—the two E2018 entries are legal diagnostics at different columns).
13. The wasm playground has landed (4.2.8): `run_code`/`test_compile` construct
    `Program { kind: WasmPlayground }` + Driver through `compile_playground`—the `Compiler` wrapper
    no longer participates. Error text aligns byte for byte with the old `CompileError` Display
    prefix (Parse error:/Type error:/Internal error:), with zero visible difference in the
    playground UI. WasmPlayground and SingleFile share SINGLE_FILE_STAGES + FailFast (4.1's existing
    declaration, now with a real producer).
14. Multi-file monomorphization and the CHECK stage table have been corrected (3.4.8, user ruling,
    **partially withdrawing note #10's mono exclusion**). Empirical evidence disproves the claim
    that “mono produces only resource-limit noise”: pathological generic recursion (`f(x)=f([x])`)
    causes the compiler process to overflow the stack on the multi-file path without mono
    (0xc00000fd—the interpreter recurses in Rust, with no graceful runtime error), and the mono
    depth gate is the sole compile-time defense; standalone check before 4.2.5 traversed the full
    pipeline and therefore already had mono, so the exclusion ruling caused a silent coverage
    regression (“zero corpus dependency” only proves that the corpus has no pathological fixture).
    The “type-erasure fallback” assumption was invalidated by the RFC-033 reflection
    ruling—`^^List(Int)` needs a real instantiated identity, and monomorphization is the foundation
    of reflection, not an optional optimization. Four design points: ① typecheck emits
    instantiation_requests for qualified calls (`lib.f(x)`, FieldAccess form), with generic_id using
    the qualified name, in the same namespace as the merged IR (currently only bare Var is
    recognized, expressions.rs:2455); ② `Stage::ALL` topology changes to Linking before
    Monomorphization, and the MULTI_FILE stage table gains Monomorphization at the end— consuming
    merged_ir and aggregating requests from all units (qualifying the deferred bucket's
    containing_fn), elevating mono from a per-module pass to a whole-program pass; the single-file
    stage table remains unchanged (no Linking, and the subsequence property is preserved, with zero
    IR snapshot drift); ③ CHECK gains Linking (pure merging—E3020 entry validation remains in
    RoleClassification to prevent duplicate reports) and Monomorphization (pure checking without
    consumption, like IrGeneration in the Check form) as two stages; ④ resource protection covers
    cross-unit mutual recursion through whole-program BFS. The Monomorphizer itself remains
    unchanged (its contract for consuming ModuleIR + a request set exactly matches the merged IR
    form).
15. 3.4.8 R1 (①) has landed (2026-10-10, a9438007). Qualified-call instantiation collection has been
    implemented according to the #14 design: `ExpressionInferrer` receives a module-qualified key
    table (registered through the three `use` arms—ordinary / alias / item-by-item alias, with only
    SubModule-class exports eligible), and `callee_generic_name` obtains a uniformly qualified name
    from the same source as the merged IR (the concatenation implementation is in
    `frontend::module::symbol`); the qualified-call first path tightens the arity criterion (when
    the parameter table cannot be resolved, it falls back to obtaining arguments by signature,
    avoiding false E3018 matches against same-named functions in other modules). During
    implementation, three asymmetric defects on the **mono side** were empirically found and fixed
    in the same round: (1) The deletion key (the set of generic names) and the rewriting key (the
    containing_fn + name + span triple) have mismatched granularity—a site whose arguments cannot be
    resolved degrades into a symbol request in the deferred bucket, the bucket never drains when the
    containing function is non-generic, and yet the original entry has already been deleted by name
    → dangling calls (empirical E6006 at runtime in `list_ops.yx:53`); the fix is to restore the
    `restore_generics_with_uncovered_call_sites` gate, using `build_call_site_map` as the sole
    source of truth to decide coverage, with uncovered sites retaining their original entries. (2)
    The `HashSet` iteration order in the restoration section made function-table order
    nondeterministic (t2 re-review F1) → changed to `Vec` and sorted by name, making the product
    byte-for-byte reproducible. (3) The non-rewritten forms TailCall / MakeClosure still looked up
    mapping keys (despite the comment claiming conservatism) → introduced the single-point
    `call_form_is_rewritten` decision, with all non-rewritten forms counted as uncovered. Each of
    the three has a pinned test (red-state empirical evidence of discriminating power). The corpus
    differential baseline, regenerated in the same commit, changes by exactly one line (remove_at
    frame gains `(int64)`). **Commit-strategy note**: typecheck collection and the mono fix are
    split into two commits, but the staged tree containing only the former triggers `stdlib_docs`
    reporting an existing HEAD defect in red (`list.is_empty([])` from the same E6006 family)—the
    two halves are each the other's prerequisite for a green tree, so they are combined into one
    atomic commit.
16. Registration of five rulings on 2026-10-10 (after R1 closure): (1) **D2 ruling A**—a user
    module's export carries `Export.type_params` via `generic_fn_type_params_snapshot()`, matching
    the std path (`yx_sources.rs:62/108`): declaration names become the authoritative source for
    qualified-call monomorphization, while signature reverse-inference is demoted to a fallback
    (included in R2's scope). (2) **HKT declaration side is live, call side is broken** (inferring
    type arguments E1002 / explicitly providing type arguments E1010) is registered as WBS 3.5
    (three third-level tasks). (3) **The deferred bucket never drains under a non-generic
    container** is incorporated into acceptance subitem ② of 3.4.8: the bucket must drain or fail
    loudly, and must not silently fail to specialize. (4) **Calling a closure variable by name
    causes runtime E6006** is registered as WBS 3.6; the semantics (i) support indirect calls / (ii)
    reject at compile time) have been decided: **(i) is chosen**—indirect calls are supported: the
    `CallDyn` mechanism already exists (at `ir_gen.rs:7945` in the closure-expression path); what is
    broken is that a `Var` callee is demoted to a named `Call`, even though typecheck currently
    accepts the program. (5) **Trade-off criteria are fixed**—a proposal may be rejected only on
    correctness and readability grounds; “large change surface / introduction of a new mechanism /
    high cost” does not constitute a rejection reason; this is recorded in the second part of
    `coding-rules.md` and the HOWTO self-check table. Trade-offs requiring a user decision must
    follow `AGENTS.md`'s “When requesting a user decision (mandatory)” and provide all four items
    (situation + evidence / per-option pros and cons / explicit recommendation + cost / explicit
    identification of breaking changes).
17. 3.4.8 ② has landed and the F1 root cause was identified (2026-10-11, 375789d2 + d922a551). ② was
    implemented according to the #14 design: `Stage::ALL` was changed to Linking before
    Monomorphization, and Monomorphization was appended to the MULTI_FILE table; the Linking arm
    aggregates whole-program requests **before taking each unit's IR** and qualifies `containing_fn`
    (otherwise deferred-bucket keys would not have the same source as the merged IR, and the bucket
    would never drain). **① closure (D2 ruling A)**: user-module exports carry the declaration-time
    type-parameter snapshot via `Export::type_params`, matching the std path
    (`yx_sources.rs:62/108`). **Existing defects empirically found and fixed during
    implementation**: (a) **F1**—`qualify_names` rewrites only function bodies, and `ir.init` is
    never visited, so under multi-file compilation function definitions are qualified while
    module-level calls remain bare names → runtime E6006 (**reproduces even with non-generic code**,
    and is unrelated to generics); the fix makes init reuse the same `rename`/`aliases` and the same
    `rewrite_call_names`. (b) On the mono side, the “whole-program unique suffix” heuristic and
    unmatched silent `continue` → removal of the heuristic and conversion of unmatched requests into
    a **loud E3018** (ambiguous silent mismatches are worse than failure to resolve). **Independent
    validation found and fixed a regression**: t6 discovered that a bare-name call after
    `use lib.{pick}` was falsely rejected with E3018 (the IR instruction name is the alias-qualified
    name, whereas the request name is the bare name, and the aggregation side only qualified by unit
    key) → fixed by having the aggregation side directly call ir_gen's `import_aliases_from` and
    `resolve_call_target` (extracted as a public single point, with one producer and one consumer),
    and by adding a pinned test matrix covering both forms of named import. **Record**: the blank
    DefId in the init section was empirically shown to be a “consistency blank” rather than a live
    defect (the codegen name fallback can resolve it, and all four forms of init call were
    empirically tested), and is registered as WBS 3.7.4 to close the “function body uses def, init
    relies on names” convention split.
18. Closure of the init-section DefId convention split (3.7.4, 2026-10-11, 38bd4b9e): `assign_defs`
    was extracted into the `resolve_static_targets` single point (Call/TailCall string operands +
    MakeClosure), and function bodies and `ir.init` share the same implementation and the same
    `resolve` closure; after regenerating 208 IR snapshots, only 309 `(def=_)`→`(def=dN)` pairs
    changed (zero other-line changes; zero remaining `(def=_)` entries in the init section across
    the tree). The codegen DefId main path and the name-fallback state produce identical translation
    results and execution values for each item (all four forms of init call empirically tested), and
    the corpus baseline has zero drift; the probe flips under the new convention and is strengthened
    (identity + exact index + execution value; fallback init coverage turns it red). **Correction
    (2026-10-11)**: the commit IDs above were rewritten by `git pull --rebase`—the original
    b554497b/e60dcc87/b7ac7396 correspond, in order, to 375789d2/d922a551/38bd4b9e after the rebase;
    the pushed dev history uses the new IDs (the old IDs were local temporary IDs and never entered
    the remote history).
19. 3.4.8 ③④ has landed and been verified (2026-10-11, 8ecf56f93). (③④'s design basis is in #14; ②'s
    implementation is in #17, which this entry closes.) **Implementation**: the `CHECK_STAGES` tail
    = `…IrGeneration → Linking → Monomorphization`; Check's `Linking` performs only pure merging
    (aggregating requests + `link_module_irs`), with the entire entry-validation block left to
    `RoleClassification`; `ir_generation_check` retains `us.ir` after generation (in memory only);
    mono failures enter the collection channel in Check, while MultiFile retains `fail_with`;
    `into_outcome` first calls `take_check_diagnostics` and only then evaluates the failure
    (structural failures no longer clear already-collected diagnostics). **Verification**: four
    rounds of independent validation (t3/t4/t10 + the t5 cross-form matrix) and one round of
    re-review (t6) all passed; the corpus differential was 340/340 line-for-line IDENTICAL, IR
    snapshots had zero drift, and the test count rose from 2643 to 2656. **Existing gaps found and
    fixed in the same round**: F1 (the request names on the rootless multi-file check path did not
    have the same source as the IR definition keys → silent failure to specialize, as noted in the
    WBS 3.4.8 implementation note)—the fix precisely reverse-looks-up the real definition key on the
    aggregation side (non-heuristic); the first implementation of the bridge precisely
    reverse-looks-up the real definition key on the aggregation side (`flat_defs`); **same-day
    correction**: the bridge was subsequently deleted as part of a regression fix, and the root
    cause was instead resolved by decoupling the dual use of `module_key` (`script_mode`), so that
    all three share the same source `{unit key}.{name}`. The location and fix for this regression
    (CI documentation-example gate: 258 blocks, 10 failures → 0 failures) are documented in the
    implementation note in the WBS 3.4.8 row. **Record (existing, not a regression from this
    round)**: the E3005 help text does not match resource-protection semantics; the span label for
    multi-file E3005 is misplaced (reproducible with the HEAD binary); the position dependency in
    the request-collection surface (same-surface assignment to 3.5).

20. 3.9.1 / 3.10.1 / 3.11.1 have landed and the diagnostic surface has been closed (2026-10-12,
    809b9b936 + 8605a081b + two subsequent commits). **3.9.1 (execution-layer guard is reachable)**:
    interpreted calls were changed to **explicit stack-driven
    execution**—`CallStatic`/`CallVirt`/`CallDyn`/`Spawn`/ `SpawnFromList` push a frame and then
    return control to the outer `step_one`; the frame carries
    `ReturnTarget{Host|CallerSlot|Discard}`, returning writes back to the caller's slot, and
    multiple call instructions in one frame use an internal `pending_calls` continuation. Baseline
    measurement showed each interpreted call level consumed **2544 B** of native stack, with the
    crash threshold at `count_down(394)` (1 MiB main thread on Windows); after the fix, 20,000
    levels of recursion run on a 512 KiB stack thread (approximately 0 B per level). The guard
    (`push_frame`) is thereby reachable from every entry point under every `max_stack_depth` value;
    `ExecutorError::StackOverflow` is changed to carry the real limit (previously
    `util/diagnostic/mod.rs` always passed 0). **Original 3.11.2 (deep-stack echo truncation) was
    merged into this task by user ruling** (same location in the same file; they are inseparable at
    file granularity): the echo now shows the first 16 frames + a count omission + the last 8
    frames, while shallow-stack frames remain byte-for-byte unchanged. **3.10.1 (no compile-time
    guard against native recursion, #447)**: locate before changing—the crash point was recursive
    `MonoType::type_name` (**328 B/level**, SP probe + precise determination of the threshold on
    each path), with sibling recursive paths including a derived `Clone` (~400 B/level),
    `substitute`'s deep copy, `type_name_hash` (164 B/level), and `collect_generic_type_refs`; after
    all four were changed to use a work list and eliminate one deep copy of the entire request per
    level, a pathological generic recursion with `mono.max_depth=5000` produces **E3005 (including
    the real limit)** instead of overflowing the stack. **3.11.1 (task-boundary error-code fidelity,
    #448)**: the task-result error side was changed from a value to a **structured value**
    (`TaskResult = Result<SyncValue, TaskFailure>`, `TaskOutcome::Err(TaskFailure)`), with values
    restored across the boundary (`ExecutorError`); E6001/E6003/ E6004/E6008 within a task are now
    character-for-character identical in Standard mode and in Embedded messages. Two **pub API
    payload-shape changes** are recorded in the commit as `BREAKING CHANGE`. **Commit-strategy
    note**: 3.9.1 and 3.11.1 are **inseparable at file
    granularity**—`interpreter/executor/executor.rs` hosts the production/consumption points for
    both the trampoline and the error channel, while `TaskFailure` is defined in
    `runtime/engine.rs`; splitting them would not compile (pre-commit compiles the staged subset and
    rejected both attempts in practice), so both were committed atomically under the same principle
    as #15. **Known boundaries and follow-up**: deriving Drop (~75 B/level) ⇒
    `mono.max_depth ≳ 13000` may still crash; the E4012 (constant-evaluation) gate currently rests
    on native recursion (each level ~3,696 B, default 256 levels ≈ 924 KiB), with zero current call
    sites and production unreachable; future wiring must close the same family. The Standard-mode
    task interpreter is constructed with the default `ExecutorConfig` ⇒ its E6004 limit is always
    1024 (configuration propagation registered as WBS 3.12, user ruling B: a separate team);
    test-runtime budget is a separate issue #449 (pathological fixture takes 76 s, clippy across
    both targets, and the commit runs the full suite), and is not part of this RFC's implementation
    surface. **Corpus-directory stratification (same round, 8605a081b)**: `02-type-system` (78) and
    `06-compile-errors` (134), 212 fixtures in total, were split into 23 category-based
    subdirectories, and 88 IR snapshots were moved to mirrored paths; the corpus baseline was
    regenerated in the same commit (342 lines, independently recomputed and compared line by line:
    only the `file` field and 2 new changes), and 41 snapshots were regenerated because their
    file-header paths became longer, with a line-by-line review showing **only span-offset changes**
    (zero differences after offset normalization).
21. The LSP semantic-data pipeline is unified (4.6.1, 2026-10-16). Diagnostics and semantic data are
    produced by the **same compilation**, and cross-file references within a project carry
    `resolves_to` pointing to the real definition— the old form triggered **two separate compilation
    passes** on didOpen/didChange: diagnostics used the unified Driver pipeline, while semantic data
    used a manual lex→parse→single-file typecheck in server.rs (no module registry, in-project `use`
    resolution failed, and no reference events were produced, so cross-file
    navigation/rename/find-references silently returned nothing—the silent failure registered as D55
    is closed by this task). **Implementation**: (1) `Export` carries `definition_span` (harvested
    by `extract_module_info` from AST identifier nodes, with the same source and value as the
    typecheck definition event's `def_span`; native std is always None), and `ModuleInfo` carries
    `definition_file` (filled by the Registry arm from DiscoveredFile); (2) when the checker drains
    reference events, it uses `import_def_locations` to redirect cross-file import entries'
    `resolves_to` from the use line to the real location in the definition file (std imports have no
    registration and remain at the use line); (3) the checker's module identity changes from the
    uniform `"<module>"` to the unit file path (this value is consumed only by the semantic-data
    plane, with zero diagnostic consumption—empirically verified across all four `env.module_name`
    consumption points); (4) `DriverOutcome` gains a `semantic_db` channel—the CollectAll forms (Lsp
    target file regardless of diagnostic outcome + SingleFile fallback) feed into it, and the Lsp
    arm's tail injects top-level export definition data for non-target files from the registry
    (`external_definitions`, enabling navigation even for unopened files; type/ submodule exports
    are not injected—typecheck-side type registration does not produce definition events, and both
    sides preserve the same absence); (5) the orchestrator gains `analyze_source_in_project`
    (`analyze_source_in_project` delegates to it and takes only the diagnostic half); (6) the
    LSP-side `analysis.rs` single-compilation entry point replaces the manual pipeline
    (`update_semantic_db` in server.rs is deleted), and World keys are unified as normalized file
    URIs (`uri.rs`: `path_to_uri(uri_to_path(u))` is idempotent normalization; drive-letter case and
    %XX encoding differences normalize to the same key). **Incidental fix (D59 routing, class B—old
    behavior did nothing silently, without changing the external appearance of any previously
    successful program)**: cross-file navigation/rename/find-references within a project no longer
    silently return nothing; they now resolve to the real definition; on lexical errors, the old
    manual pipeline deleted semantic information, whereas the new approach retains a colored partial
    AST (4.2.6 editor philosophy extended); when the target file has type errors, semantic data is
    no longer discarded along with `type_result` (coloring/navigation do not disappear during
    intermediate typing states). **Pinned tests**: six at the driver level (target-file path
    key/cross-file resolves_to + external-definition round trip/std-import fallback to the use
    line/error-file retention/single-file fallback path key + error retention), one LSP e2e test
    (red before green, empirically demonstrating that navigation returned None before the fix), and
    four URI-normalization tests. **How each of the ten entry points is to be refactored**:

| Entry point                                                                 | After refactoring                                                                                                                                                |
| --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Pipeline::run` (`pipeline.rs:154-173`)                                     | Only constructs `Program { kind: SingleFile }` and invokes `Driver::run` (already landed)                                                                        |
| `Compiler::compile` (`compiler.rs:95`)                                      | Unchanged (already a stateless wrapper)                                                                                                                          |
| `compile_project` (`orchestrator.rs:131-167`)                               | Only constructs `Program { kind: MultiFile, aggregation: FailFast }` and invokes Driver (already landed)                                                         |
| `check_project` (`orchestrator.rs:188-213`)                                 | Only constructs `Program { kind: Check, aggregation: CollectAll }` and invokes Driver (already landed)                                                           |
| `analyze_source_in_project` (`orchestrator.rs:239-276`)                     | Only constructs `Program { kind: Lsp }` and invokes Driver; results are filtered to the target file (already landed)                                             |
| `compile_embedded_module` (`orchestrator.rs:999-1034`)                      | Only constructs `Program { kind: Embedded, units: [embedded] }` and invokes Driver (already landed)                                                              |
| `lib::run_file`                                                             | Unchanged (delegates to `run_project` or `SingleFile`)                                                                                                           |
| `lib::run_project`                                                          | Unchanged (delegates to Driver)                                                                                                                                  |
| Project branch of `lsp::handlers::diagnostics` (`diagnostics.rs:11` onward) | Within a project, goes through `analyze_source_in_project` (`Program { kind: Lsp }`); the single-file branch is in the same file (already landed)                |
| `check_files_with_diagnostics` (`diagnostic/mod.rs:795-855`)                | The `standalone` branch is grouped by project root and uniformly routed through `Program { kind: Check }`; `check_single_file` has been deleted (already landed) |

**`check_project` and `compile_project` are approximately 40% shared / 60% divergent.** Shared are:
vendor-consistency verification, file discovery, `build_registry_from` (deleted on 2026-10-26 during
zero-caller cleanup; retained here as historical narrative), `all_method_bindings`, the parsing
loop, per-file checker assembly, and result processing. The divergences are items
2/3/4/5/7/8/9/10/11 in the table above. **This 40% shared skeleton is precisely the Driver's value
range**—the divergent 60% consists entirely of “different stage sets” or “different aggregation
modes,” both of which are fully expressible by the two `Program` fields.

### 4. Failure semantics: `Continue` / `Abort` / `Warn`

```rust
pub enum StageOutcome {
    Continue,  // Stage succeeded; continue
    Abort,     // Stage failed; terminate this compilation
    Warn,      // Stage had a non-blocking problem; continue
}
```

**Key design decision: “an upstream failure causes this stage to be skipped” is not a stage return
value.**

The reason is that skipping is determined by **topology**, not by the stage itself. If every stage
returned `Skipped` itself, the information “why did I not run?” would be scattered across 12 stages
and could not be centrally audited. Instead, `dispatch` decides at the beginning of each loop
iteration based on dependency relationships:

```rust
if !state.deps_satisfied(stage) {
    state.record_skipped(stage);
    continue;
}
```

**`Skipped` must produce a diagnostic.** This rule directly addresses the gap this document seeks to
repair: the current `pipeline.rs:187` check `if !proof_calls.is_empty()` is a silent “skip”; it
produces no diagnostic, merely because the obligation happens to be empty. Once this rule is
established, every case of “Y did not run because X was not done” must be explainable.

The diagnostic text must distinguish three skip reasons:

| Reason                                                      | Text direction                                                                                                                                |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Caused by an upstream `Abort`                               | “Stage Y was not executed because upstream stage X failed”                                                                                    |
| Caused by an empty prerequisite obligation                  | “Stage Y was not executed because there were no pending obligations (normal)”—**this item's severity = Info and is not counted as a warning** |
| Preconditions not met (e.g. `config.mono.enabled == false`) | “Stage Y was not executed because it was not enabled by configuration”                                                                        |

The second category is critical: it distinguishes “normal skipping” from “abnormal skipping” in the
diagnostic stream without polluting `yaoxiang check`'s `warning_count` (the non-blocking contract
depended on by `diagnostic/mod.rs:637-641`).

### 5. Diagnostic aggregation modes: `FailFast` vs `CollectAll`

```rust
pub enum Aggregation {
    FailFast,    // Abort on the first error (compile paths)
    CollectAll,  // Collect all diagnostics (check / LSP paths)
}
```

| Mode         | Users                                                                                                                                                                                 | Current equivalent |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `FailFast`   | `compile_project` (`orchestrator.rs:125-137` returns `OrchestratorError::TypeCheck` on the first error), `Pipeline::run` (`pipeline.rs:150/162/174/193`, four early returns)          | Existing           |
| `CollectAll` | `check_project` (`orchestrator.rs:188-213`, through `Program { kind: Check }`), `analyze_source_in_project` (`239-276`), `lsp::handlers::diagnostics`, `check_files_with_diagnostics` | Existing           |

**`Aggregation` must be a field of `Program`, not a global Driver setting**—LSP serves both
in-project and single-file files within the same process, while the CLI's `run` and `check` are two
independent invocations; placing them on Program avoids mutable global state in Driver.

**Note the semantic difference between the current two typecheck branches**: `check_module`
(`orchestrator.rs:124`) and `check_module_collect_all` (`493`) differ not merely in “whether to
return early”—they are two different checker entry points. After unification, a single
implementation should be driven by the `Aggregation` parameter rather than retaining two functions
(**this is an additional item that must be verified, as noted under “Known Limitations and
Risks”**).

---

## Detailed Design

### Type-System Impact

| Change                                      | Type-layer impact                                                                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New `driver/` module                        | **None**. It introduces no new type representation and does not touch `MonoType` / `PolyType` / `ir::Type`                                                 |
| `TypeCheckResult` → `Obligations` migration | **Field types do not change**; only ownership changes. `release_plan` remains `ownership::ReleasePlan`, and `proof_calls` remains `Vec<ProofFunctionCall>` |
| `Stage` / `Program` / `Obligations`         | **Entirely new types**, unrelated to the language type system                                                                                              |

**This document does not introduce a fourth type representation.** Convergence of the three parallel
type representations (`ast::Type` / `MonoType` / `ir::Type`) is in scope for
`03-type-unification.md` (RFC-039 routing table C).

**Ownership and layering of obligation types**: what migrates into the ledger is **settlement
responsibility**, not ownership of the types. `ReleasePlan` remains defined in
`layers/ownership.rs`, `ProofFunctionCall` remains in `proof/`, and the other field types stay where
they are; `driver/obligations.rs` holds only the aggregate container and `assert_drained()`. L3
consumers (such as `ir_gen` reading `release_plan`) continue to receive concrete field types through
parameters and **must not `use crate::driver`**—this is consistent with the driver
no-reverse-dependency red line below.

**Dependency direction** (RFC-039's four-layer model): `driver` (L1) depends on the interfaces of
`frontend` (L2) / `middle` (L3) / `backends` (L4); **L2/L3/L4 must not depend on `crate::driver` in
reverse**. The appearance of `Driver` in a `TypeChecker` import is considered a violation and is
intercepted by RFC-039's proposed `scripts/ci/check-module-boundary.py`.

### Runtime Behavior

| Scenario                            | Before                                   | After                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------------------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yaoxiang run app.yx` (single-file) | 5 stages                                 | The same 5 stages + `assert_drained()` settlement (**4.10.3 revision, 2026-10-15**: the CLI `run` no longer uses this pipeline for standalone programs—it now uniformly goes through `compile_project` (the MULTI_FILE stage table), with Script semantics driven by the rootless path; this row now describes only the `lib::run_file` / `Compiler::compile` library paths)                                                                                                                                                |
| `yaoxiang run` (multi-file)         | No proof_execution, no W1001/W1002/W1003 | proof_execution was connected as a P3 stopgap; **the dead-code-family warnings and W1003 / W1004 / W1005 / W1006 now enter the MultiFile `run` path through the same criterion**—the multi-file `run` W-code set is normalized with single-file `check` (the `dead_code_analysis` arm dispatches by “non-pipeline channel”; Check / Lsp / MultiFile share the same implementation, with no second criterion; the FailFast branch of `typecheck_orchestrated` temporarily stores `result.warnings` for emission by that arm) |
| `yaoxiang check` (multi-file)       | No proof_execution                       | Connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| LSP (within a project)              | No proof_execution                       | Connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Z3 not installed + single-file      | `predicate.rs:35` **panics**             | Changed to `Abort` + an E-level diagnostic (**this is a behavior change; see Compatibility**)                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Z3 not installed + multi-file       | Silently skipped                         | Unchanged in the same way, now unified                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |

The **only intentional behavior break** is replacing the `.expect()` at `predicate.rs:35` with a
returned diagnostic. This conforms to RFC-027 §8's positioning as “not bound to a specific solver”
and to the contract already declared at `backend.rs:60` (“callers should degrade conservently”)—the
current implementation is contrary to its own contract documentation.

### Compiler Change List

**New files (6)**

| File                        | Contents                                                              |
| --------------------------- | --------------------------------------------------------------------- |
| `src/driver/mod.rs`         | `Driver`, `run()`, exhaustive `dispatch`                              |
| `src/driver/stage.rs`       | `Stage` (12 variants), `Stage::ALL`, `StageScope`                     |
| `src/driver/program.rs`     | `Program`, `ProgramKind`, `Aggregation`                               |
| `src/driver/obligations.rs` | `Obligations`, `assert_drained()`                                     |
| `src/driver/unit.rs`        | `Unit` (1 for a single file / N for multiple files)                   |
| `src/driver/diagnostics.rs` | Cross-stage diagnostic aggregation, `Skipped` diagnostic construction |

**Modified files**

| File                                          | Line range                                     | Change                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/lib.rs`                                  | `24-36` (module declaration block)             | Add `pub mod driver;`                                                                                                                                                                                                                                                                                                                                                                          |
| `src/lib.rs`                                  | `140-147`                                      | Change `run_file` to construct `Program { kind: SingleFile }`                                                                                                                                                                                                                                                                                                                                  |
| `src/lib.rs`                                  | `154-167`                                      | Change `run_project` to construct `Program { kind: MultiFile }`                                                                                                                                                                                                                                                                                                                                |
| `src/frontend/pipeline.rs`                    | `154-173`                                      | Replace the body of `Pipeline::run` with `Program` construction + a Driver invocation                                                                                                                                                                                                                                                                                                          |
| `src/frontend/pipeline.rs`                    | `275-278`                                      | Move dead-code analysis out; use the `Stage::DeadCodeAnalysis` arm                                                                                                                                                                                                                                                                                                                             |
| `src/frontend/pipeline.rs`                    | `306-311`                                      | **Retain** `run_proof_execution`; move it into `driver` as the implementation of `Stage::ProofExecution`                                                                                                                                                                                                                                                                                       |
| `src/frontend/pipeline.rs`                    | `381-389`                                      | Move monomorphization out; use the `Stage::Monomorphization` arm                                                                                                                                                                                                                                                                                                                               |
| `src/frontend/module/orchestrator.rs`         | `131-167`                                      | Slim `compile_project` down to a Program constructor                                                                                                                                                                                                                                                                                                                                           |
| `src/frontend/module/orchestrator.rs`         | `188-213`                                      | Slim `check_project` down to a Program constructor                                                                                                                                                                                                                                                                                                                                             |
| `src/frontend/module/orchestrator.rs`         | `239-276`                                      | Change `analyze_source_in_project` to use Driver                                                                                                                                                                                                                                                                                                                                               |
| `src/frontend/module/orchestrator.rs`         | `1374`                                         | Change `compile_embedded_module` to `Program { kind: Embedded }`                                                                                                                                                                                                                                                                                                                               |
| `src/frontend/module/orchestrator.rs`         | `486-494`                                      | Make `typecheck_with_registry_in` choose between `check_module` / `check_module_collect_all` through the `Aggregation` parameter                                                                                                                                                                                                                                                               |
| `src/lsp/handlers/diagnostics.rs`             | Starting at `11`                               | Change the project branch to use `analyze_source_in_project` (`Program { kind: Lsp }`); delete the manual stage sequence                                                                                                                                                                                                                                                                       |
| `src/util/diagnostic/mod.rs`                  | `565-619`                                      | Make `check_files_with_diagnostics` uniformly use `Program { kind: Check }`                                                                                                                                                                                                                                                                                                                    |
| `src/util/diagnostic/mod.rs`                  | `795-855`                                      | After grouping, uniformly use `Program { kind: Check }`; delete `check_single_file`                                                                                                                                                                                                                                                                                                            |
| `wasm/src/lib.rs`                             | `30-36`, `42-51`                               | Change `test_compile` / `run_code` to construct `Program { kind: WasmPlayground }` (currently reaching path 1 implicitly through `Compiler::compile_with_source`)                                                                                                                                                                                                                              |
| `src/frontend/core/sema/layers/predicate.rs`  | `34-36`                                        | Replace `.expect()` with returning `SMTResult::Unknown` + a diagnostic (**behavior change**)                                                                                                                                                                                                                                                                                                   |
| `src/frontend/core/sema/checker.rs`           | `1303-1314`                                    | Replace the empty `ProofResult::Unproven { .. } => {}` arm with diagnostic production (**fixes the second silent-discard point**)                                                                                                                                                                                                                                                              |
| `src/frontend/core/sema/checker.rs`           | `TypeChecker::ownership_inputs` decision point | Add a warning diagnostic to the `unwrap_or_default()` degradation path                                                                                                                                                                                                                                                                                                                         |
| `src/frontend/core/sema/checker.rs`           | `1244`                                         | Correct the comment that disagrees with `1320`                                                                                                                                                                                                                                                                                                                                                 |
| `src/frontend/core/sema/layers/README.md`     | Entire file                                    | Change the layer-order table to the **actual** execution order; delete “lower-layer failure means upper layers do not run” (there is no short-circuit)                                                                                                                                                                                                                                         |
| `src/frontend/core/sema/proof/smt/backend.rs` | `67-72`                                        | **Under D58**: add a process-wide shared singleton (`LazyLock<Mutex<Option<Box<dyn Solver>>>>`) + a `with_shared_solver` closure-based access point; change the three consumer points in `predicate.rs`/`checker.rs`/`ownership.rs` to use the shared access point. The bare `&'static` reference form is infeasible (`dyn Solver` is not `Sync`), and the original wording is governed by D58 |

**Deleted**: `check_single_file` and the LSP manual lex/parse sequence (both `diagnostic/mod.rs` and
`lsp/handlers/diagnostics.rs` have converged on `Program { kind: Check }` / `Lsp`).

**Unchanged**: the production-side logic of the `Unproven` branches (now split among
`checker/refinement.rs`'s `revalidate_refined` / `check_call_arg_refinements` /
`check_return_refinement` and the ownership-result handling arm in `checker.rs`; formerly
`checker.rs:5164/5179/5306/5318/5420/5448`, moved in P5 5.2.1)—the logic itself is correct; **the
problem is on the consumer side, not the producer side**, and changing the producer side would
conceal the architectural defect; `Cargo.toml`; every `#[cfg(target_arch = "wasm32")]` branch
(wasm-branch reachability decisions belong to `06-cleanup-inventory.md`).

### Backward Compatibility

| Change                                                           | Compatibility                                                              | Disposition                                                                                                                                                           |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Add proof_execution to the multi-file path                       | **Breaking**: constraints that previously passed silently now report E4018 | Write `test_multifile_proof_obligation_not_dropped` **in red first**, then fix; release in batches, with the expected diagnostic-set change recorded in the CHANGELOG |
| Add W1001/W1002/W1003 to the multi-file path                     | **Breaking**: programs that previously compiled now produce warnings       | Warnings are non-blocking (`warning_count` is counted separately, `diagnostic/mod.rs:637-641`) and do not change the exit code                                        |
| The first run of `assert_drained()` produces W-level diagnostics | **Breaking**: the diagnostic set gains entries                             | Move from W to E in two steps, S2/S4                                                                                                                                  |
| Change the `predicate.rs` panic to a diagnostic                  | **Improvement**: no more crash                                             | No break                                                                                                                                                              |
| `build` / `dump_bytecode` subcommands                            | **No impact**                                                              | These two paths do not traverse proof_execution                                                                                                                       |
| Migrate `TypeCheckResult` fields to `Obligations`                | **Internal refactoring**                                                   | If the public API surface has external dependencies, synchronize them; all in-repository consumers are listed in the change list                                      |

---

## Implementation Points

This document corresponds to **P3 (Fix correctness gaps)** and **P4 (Stage contracts and a unified
Driver)** in RFC-039's global stage sequence. The following S1–S5 are this document's internal
implementation order, and **the acceptance criterion for every step references the C2 category of
the [equivalence-criteria document](07-equivalence-oracle.md)** (orchestration changes: identical
**diagnostic sets** across entry points + identical corpus behavior).

### S1: Establish the criteria (red first)

**Prerequisite; cannot be skipped.** The gap criterion must first be written as a failing test.

| Deliverable                                                                                                                                                      | Acceptance                                                                                                      |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `test_multifile_proof_obligation_not_dropped`                                                                                                                    | **Must be red**. If it unexpectedly passes, this document's gap analysis must be reviewed again                 |
| Multi-file corpus layer: create `tests/yaoxiang-multifile/` (decision D48—do not mix it into the single-file corpus tree; project fixtures with `yaoxiang.toml`) | The diagnostic sets of the single-file and multi-file corpus versions can be compared                           |
| `src/driver/tests/obligations.rs` skeleton (initially `#[ignore]`)                                                                                               | Marked `#[ignore]`; turned green in S4 (red-state record: after removing the sole settlement point, `pairs: 0`) |

**Rollback point**: no code changes, only new tests.

### S2: Introduce `Stage` + `Program` without changing behavior

| Deliverable                                              | Acceptance (C2)                                                                                      |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `driver/stage.rs`, `driver/program.rs`, `driver/unit.rs` | `test_program_stage_coverage`: `Program::stages()` ⊆ `Stage::ALL` and equal to the expected array    |
| Change `pipeline.rs:154-173` to invoke Driver            | **The single-file path's diagnostic set and exit code are byte-for-byte identical**                  |
| Differential over the entire corpus (293 `.yx` files)    | Diagnostic list (sorted by `(code, file, line)`), exit code, and stdout/stderr are **all zero-diff** |

**This stage deliberately fixes no bugs**—it only moves existing behavior into the Driver. The
acceptance standard is a C1/C2-level zero difference.

**Rollback point**: `git revert` a single commit; `pipeline.rs` returns to its original state.

### S3: Merge the orchestrator's four entry points + fix the gaps

| Deliverable                                                                                                                    | Acceptance (C2)                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------- |
| Change `compile_project` / `check_project` / `analyze_source_in_project` / `compile_embedded_module` into Program constructors | The diagnostic sets of the four entry points become identical after normalization by `Aggregation` |
| `check_single_file` (already deleted)                                                                                          | `yaoxiang check` behaves consistently inside and outside a project                                 |
| Delete the LSP manual stage sequence                                                                                           | LSP and CLI produce the same diagnostic set for the same file                                      |
| **`test_multifile_proof_obligation_not_dropped` turns green**                                                                  | The gap is fixed                                                                                   |
| Fix the ownership layer's empty `Unproven` match arm (formerly `checker.rs:1313`)                                              | `test_no_silent_pass_on_unproven`: `Unproven` always produces a diagnostic in every mode           |
| Change `predicate.rs:34-36` from `.expect()` to a diagnostic                                                                   | No panic when Z3 is absent                                                                         |

**Rollback point**: the gap fix and the structural merge must be **two separate commits**. If the
structural merge causes problems, only the structural commit can be rolled back while retaining the
gap-fix commit—in that state, `test_multifile_proof_obligation_not_dropped` remains green; the
reverse (retaining the structure while rolling back the fix) turns it red, which is an unacceptable
intermediate state and is forbidden from being merged.

### S4: Enable the obligation ledger

| Deliverable                                   | Acceptance                                                                                                                                                                                |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/obligations.rs` + `assert_drained()`  | The 20 test cases in `src/driver/tests/obligations.rs` turn green (implementation form described in §2 “Implemented Form of the Obligation Ledger”; the count is determined by that file) |
| `scripts/ci/check-obligations.py`             | The static gate takes effect                                                                                                                                                              |
| Upgrade the obligation diagnostic from W to E | After the full corpus differential, manually review every newly added E                                                                                                                   |

**Rollback point**: the severity of `assert_drained()` can be controlled through a configuration
option; switching between W and E does not require changing the code structure.

### S5: Finish the proof layer and wasm

| Deliverable                                                                                                                                                                                                                                              | Acceptance                                                                                                                                                                 |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the layer order in `layers/README.md` to the actual order                                                                                                                                                                                         | The documentation corresponds line by line to the call sites in `checker.rs`                                                                                               |
| Process-wide shared singleton in `backend.rs` (D58; **hard prerequisite: Unknown must not enter the cache**—otherwise one timeout becomes fixed across compilations through the process-wide cache and pollutes shared state between cargo test threads) | Production-path `default_solver()` call sites drop to zero (tests only); cache-hit rates are observable across the three consumer points (the counter landed in 89576fafd) |
| Add a warning to the degradation path at the `TypeChecker::ownership_inputs` decision point in `checker.rs` (the ownership block `:1296-1340`, emission point `:1531`)                                                                                   | A diagnostic is produced when `body_checker` is absent                                                                                                                     |
| Determine the reachability of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative)                                                                                                                                                      | The conclusion is handed to the “F2 decision” section of `06-cleanup-inventory.md`; this document records only the need for a decision                                     |

**Note**: correcting the layer order changes the diagnostic set and may expose a large number of
previously silent `Unproven` results. **This item should proceed independently of S1–S4** and must
not be mixed into the same PR as the entry-point merge.

## Key Decisions and Rationale

| Decision                 | Resolution                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stage model**          | `Stage` is a compile-time exhaustively enumerable enum with 12 variants; **runtime registration is rejected**                                                                                                                                                                                                                                                                                                                                                                                                          | An exhaustive `match` is zero-cost compile-time enforcement: adding a variant causes `dispatch` to fail to compile. This is isomorphic to the mechanism already proven by the opcode table in RFC-039 routing table B. `StageScope` further turns “per module or per project” into a type-level fact, eliminating questions about invocation counts that require human reasoning                                                                                                                                                 |
| **Obligation mechanism** | `Obligations` + `assert_drained()` provide **runtime** settlement, used together with the **static** gate `scripts/ci/check-obligations.py`; the **final severity is E** (user ruling A on 2026-10-13: elevate the same code to E, leave the code unchanged; **implementation form described in §2 “Implemented Form of the Obligation Ledger”**: the ledger does not duplicate the field structure; the red list—0 entries after cleanup—retains its mechanism but does not enter the user-visible diagnostic stream) | The target is an entire class of bugs, not one bug: at least 2 instances of the same hidden hazard have been verified (`proof_calls`, `checker.rs:1313`), and all 13 obligation fields are within scope. Moving from W to E in two steps was intended to make each step's C2 criterion usable—now that the obligation inventory has been cleaned to 13 entries and the red list is zero, healthy-state zero emission makes it safe to choose E directly (see sections 7 and 8 of §2 “Implemented Form of the Obligation Ledger”) |
| **Fix scope**            | Fix the **consumer side** (orchestration layer); **do not change** the production-side logic of the `Unproven` branches (now split among three sites in `checker/refinement.rs` and one in `checker.rs`; formerly `checker.rs:5164/5179/5306/5318/5420/5448`)                                                                                                                                                                                                                                                          | The problem is on the consumer side, not the producer side. Changing the producer side would disguise the architectural defect as “the logic has been fixed,” whereas the logic in these three branches is itself correct                                                                                                                                                                                                                                                                                                        |

This design additionally eliminates two classes of cracks:

- The crack between **“comment promises” and “code behavior.”** The “silent pass must not be allowed
  to return” promise in `checker/refinement.rs` (formerly `checker.rs:5165`) is a **comment-level
  contract**, and is enforced by `assert_drained()`.
- The crack of **“an array entry was forgotten.”** Currently, five functions each hand-write their
  call sequence; after unification, there is one stage table, and omitting a new stage causes a
  compile-time error.

### Rejected Directions

- **Generic stage chain `Stage<A, B>`
  (`pipeline!(Lex -> Parse -> Typecheck<Ast> -> Proof<Ast> -> Ir)`)**—7 of the 11 inconsistencies
  (two dead-code-analysis implementations, W1006, W1003, monomorphization, role context, IR
  generation/linking) **do not involve type handoffs**; they are configuration questions of “should
  this analysis run?”; this approach also cannot express `Aggregation`, and would merely move the
  choice between `check_module` / `check_module_collect_all` from the function layer to the type
  layer.
- **`dyn Stage` + runtime registration (`driver.register(Box::new(...))`)**—this abandons
  compile-time exhaustiveness: adding a stage no longer causes `dispatch` to fail to compile,
  replacing “five functions each hand-writing their calls” with “an array entry was forgotten,”
  which is precisely the cause of the current 11 inconsistencies. This repository already contains a
  counterexample of the same form: `docs/src/dev/design/check/` describes `ModuleDependencyGraph` /
  `affected_modules` / `ModuleCache` / `HotReloader`, all of which have zero implementation.
- **Fix only the bugs without changing the structure**—this can fix the two known bugs, but covers
  only 1 of the obligation fields; `Stage` remains scattered across 5 functions, and the next
  divergence will continue to grow from here. **It must come first** (as part of S1/S3), because the
  structural refactoring needs a known red test to prove that the criterion is effective.
- **Make `proof_calls` public and add `debug_assert`**—`check_module` is a general entry point and
  does not know who its caller is, so `debug_assert!(<caller will handle>)` cannot hold;
  `#[must_use]` warns only when the field is discarded **as a whole**. This searches for the bug at
  the wrong layer: the bug is in the orchestration layer, so detection must also occur in the
  orchestration layer.

## Known Limitations and Risks

- **Slimming `orchestrator.rs` makes it harder to read in the short term**. After a 139-line
  `compile_project` is split into “a Program constructor + several Driver arms,” readers must cross
  two files to understand the flow. This is the common cost of refactorings that “centralize
  wiring.”
- **S3 significantly changes the diagnostic set, in the direction of “exposing previously hidden
  problems.”** After the fix, users may report a batch of “new errors”—they are real bugs that were
  simply never reported before. This must be stated explicitly in the CHANGELOG.
- **Switching the severity of `assert_drained()` requires manual field-by-field judgment**. Some
  obligation fields, such as `module_namespaces`, may have “no consumer” by design and should not
  generate warnings. S4 requires reviewing every field rather than applying a blanket rule.
- **The `Program` abstraction may be premature**. If the stage sets of some entry points remain
  unstable for a long time, `stages()` may degrade into “a free parameter that supplies a different
  array on every call,” and the contract constraint will fail. **Mitigation:
  `test_program_stage_coverage` asserts that `stages()` can only come from the six predefined
  combinations.**
- **Dependency on criteria**: the gap-fix criteria for S1/S3 depend on the gap tests in the
  [equivalence-criteria document](07-equivalence-oracle.md) being established in red first. **If
  that document has not first established the multi-file corpus layer, S1 cannot be
  accepted**—because all 293 existing corpus files take the single-file path and provide zero
  coverage for this class of defect. This document does not cover the IR verifier (`verify_loose`);
  that prerequisite work is outside its scope.
- **Correcting the layer order exposes previously silent `Unproven` results** (`equivalence` is
  absent from the pipeline entirely, and the actual order of `termination` and `ownership` is the
  reverse of their declared order). This is a diagnostic-set change risk and should proceed
  independently.
- **Thread safety after changing the SMT backend to a singleton is not yet settled**.
  `backend.rs:13-19` already states that `Solver` is `Send` but not `Sync`, and `Z3Backend`'s cache
  uses `RefCell`; after changing it to a singleton shared across compilation units, all access paths
  must be confirmed to pass through `Mutex`.
- **Stage parallelization has not been evaluated**. Multi-file type checking is naturally
  parallelizable, but parallelism can **mask order-dependency defects** (such as the actual order
  dependency between termination and ownership). It should be considered only after the equivalence
  criteria are stable.

> **All open questions originally listed in this section have been decided.** See
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for the
> individual decisions. **This document leaves no pending items.**

## See Also

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) —
  Four-layer model, routing tables A/B/C, G1–G10 acceptance gates, P1–P10 execution order
- [01-routing.md](01-routing.md) — Stage tables and dependency-direction rules,
  `scripts/ci/check-module-boundary.py`
- [03-type-unification.md](03-type-unification.md) — Convergence of the three parallel type
  representations (this document does not introduce a fourth)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — wasm-branch reachability cleanup;
  `checker/semantic_tokens.rs`'s `include!` refactoring (implementation steps assigned to
  [09](09-execution-wbs.md) §P5 5.1)
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C1–C6 tiers, three criterion layers, the
  `test_multifile_proof_obligation_not_dropped` gap criterion
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — Design source for Phase 2.5 proof-function execution
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — Reference
  code table for the `build.rs:19-55` gate
- `src/frontend/core/sema/checker/refinement.rs` — Explicit declaration that “silent pass must not
  be allowed to return” (formerly `checker.rs:5165-5169`)
- `src/frontend/core/sema/layers/README.md` — Layer-order call table and the true identity of
  `equivalence` (no short-circuit)
- `src/frontend/core/sema/layers/predicate.rs:31-32` — Explicit rationale for hard failure during
  SMT initialization
- `src/frontend/core/sema/proof/smt/backend.rs:60` — Contract declaration that “callers should
  degrade conservently” (contradicts `predicate.rs`)
- `src/frontend/core/sema/types.rs:16-107` — 16 obligation fields that downstream code must consume
  (after the 3.4.4/3.4.5/3.4.9 cleanup)
- `src/frontend/core/sema/tests/rfc027_refined_transparency.rs:13-15` — The unit test's own
  acknowledgment that it “stops before pipeline”
- `tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx:12-13` —
  The corpus's own acknowledgment that it is “executed by pipeline.rs after check_module”
- `compile_playground` in `wasm/src/lib.rs` (used by `run_code` for compilation)—the playground's
  fourth compilation caller (the single-file path, and therefore executes proof_execution)
- `wasm/Cargo.toml:10-18` — cdylib + wasm-bindgen are in the shim crate, not the main crate
- `build.rs:19-55` — Compile-time error-code gate, a model for this project's enforcement mechanisms

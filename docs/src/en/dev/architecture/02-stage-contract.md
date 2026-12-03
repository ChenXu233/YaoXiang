# Compilation-Stage Contract and Obligation Ledger

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). See
> the main text of RFC-039 for the four-layer model, acceptance-criteria grading, and
> execution-stage order; see [the index for this directory](index.md) for the role of each companion
> document.

## Purpose and Scope

This document is the construction plan for RFC-039's **L1 orchestration layer**. It addresses one
problem: **the question of “which compilation stages ran, which did not run, and why” is currently
distributed across six paths and ten entry points, each of which wires stages manually, with no
single place able to answer it.**

The current state can be summarized in one sentence:

> **Invariants declared by the code itself are being violated by the architecture rather than by the
> logic.**

The comment inside `revalidate_refined` in `checker/refinement.rs` originally stated (formerly
`checker.rs:5165`, relocated by P5 5.2.1): “Unproven → compile error, no degradation, no silent
pass… silent pass must not be resurrected.” However, this invariant holds only on the **single-file
path**: refinement proof-function constraints such as `x: Sorted(3)` silently pass on the multi-file
`yaoxiang run`, `yaoxiang check`, and LSP paths; the proof function is never executed, and no
diagnostic is produced.

### Covered

- The `Stage` enum, which is exhaustively enumerable and not registered at runtime, plus
  `StageScope`;
- The `Obligations` obligation ledger and `assert_drained()` settlement;
- A unified `Driver` with a single `dispatch`, and the individual changes required for each of the
  ten entry-point functions;
- Stage-failure semantics (`Continue` / `Abort` / `Warn`) and diagnostic-aggregation modes
  (`FailFast` / `CollectAll`);
- Every file and line number touched by these changes, compatibility impact, and implementation
  order.

### Not Covered

- The four-layer model, dependency-direction rules, and anti-bounceback gates → `01-routing.md`
- Equivalence criteria, including the C1–C6 grading and three criterion layers →
  `07-equivalence-oracle.md`
- Convergence of the three parallel type representations → `03-type-unification.md`; SSA conversion
  → `04-ssa.md`; frontend paradigm → `05-frontend-paradigm.md`
- Dead-code and wasm branch-reachability cleanup → `06-cleanup-inventory.md`
- The global execution order for P1–P10 and the G1–G10 acceptance gates → the main text of RFC-039

### Division of Responsibility with RFC-039

RFC-039 explains **why** the refactoring is needed and **in what order** it should be performed.
This document defines L1's **concrete shape**, a **file-by-file change list**, and the
**implementation stages within this document** (corresponding to P3 “Fix Correctness Gaps” and P4
“Stage Contracts and Unified Driver” in RFC-039's global sequence). If this document conflicts with
RFC-039, RFC-039 takes precedence.

The equivalence criteria are implemented under category **C2 (orchestration changes)** from the
[equivalence-criteria document](07-equivalence-oracle.md): the diagnostic sets of all entry points
must be identical, and corpus behavior must be identical.

## Current State

> Every item in this section is a **verified fact**, with a file path and line number. Line numbers
> are based on `9e02e4db`.

### Stage boundaries are the sole structural defect in which one mistake can silently affect the entire repository

This differs in nature from the other two classes of defects—module boundaries and test wiring:

| Defect                    | Typical manifestation               | Signal                   |
| ------------------------- | ----------------------------------- | ------------------------ |
| Lexical/syntax error      | Source code is wrong                | Diagnostic produced      |
| Type mismatch             | Type is wrong                       | Diagnostic produced      |
| Stage omitted from wiring | A stage is never invoked            | **No signal whatsoever** |
| Obligation not consumed   | A field is populated but never read | **No signal whatsoever** |

The latter two share a common characteristic: **failure does not produce an error**. They therefore
cannot be solved by “writing the code more carefully” or “reviewing it more strictly”—code review
can show what was written, but not **what was omitted**. This is precisely the root cause identified
by RFC-039: “This project treats ‘design’ as a documentation convention rather than as an
enforceable constraint.”

### The repository already has mature enforcement mechanisms

The same repository already contains mature enforcement mechanisms; they simply have not been
extended to the stage layer:

- The **145 error codes** in `src/util/diagnostic/codes/` (137 E codes and 8 W codes) are subject to
  a **build-time hard gate** implemented by `build.rs:19-55` through `tools/code-tables`. Every
  entry is compared against the RFC-013 code table, and any mismatch causes a direct `panic!` that
  rejects the build.
- `src/package/` has a high testing density (**76 files / 13,012 lines**, of which 6,227 lines, or
  47.9%, are under `tests/`). Each module's test subtree is explicitly wired in. This is the most
  complete test wiring in the repository and can serve as a formal reference for stage-layer gates.

**The design capability is sufficient. What is missing is “a gate of the same level in the
orchestration layer as well.”**

(Line-count convention: `(Get-Content).Count`; see the “Line-count convention” section of
`06-cleanup-inventory.md`.)

### Six compilation paths and ten entry-point functions

| #   | Path                       | Entry-point function                                  | Location                                         | Compilation path used                                                                                                     |
| --- | -------------------------- | ----------------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| 1   | **Single-file pipeline**   | `Pipeline::run`                                       | `src/frontend/pipeline.rs:154-173`               | Constructs `Program { kind: SingleFile }` and calls the Driver                                                            |
| 2   | **Single-file wrapper**    | `Compiler::compile` / `Compiler::compile_with_source` | `src/frontend/compiler.rs:95` / `106`            | Wraps `Pipeline`                                                                                                          |
| 3a  | **Multi-file compilation** | `orchestrator::compile_project`                       | `src/frontend/module/orchestrator.rs:131-167`    | Constructs `Program { kind: MultiFile, aggregation: FailFast }` and calls the Driver                                      |
| 3b  | **Multi-file checking**    | `orchestrator::check_project`                         | `src/frontend/module/orchestrator.rs:188-213`    | Constructs `Program { kind: Check, aggregation: CollectAll }` and calls the Driver (12 stages; IR remains in memory only) |
| 3c  | **LSP within a project**   | `orchestrator::analyze_source_in_project`             | `src/frontend/module/orchestrator.rs:239-276`    | `Program { kind: Lsp }`; one compilation produces both diagnostics and the semantic-data plane                            |
| 3d  | **Embedded std**           | `orchestrator::compile_embedded_module`               | `src/frontend/module/orchestrator.rs:999-1034`   | `Program { kind: Embedded }` (independent ModuleIR followed by merging)                                                   |
| 4a  | **CLI single-file**        | `lib::run_file`                                       | `lib::run_file` in `src/lib.rs`                  | → `run_with_source_name` → path 1                                                                                         |
| 4b  | **CLI multi-file**         | `lib::run_project`                                    | `lib::run_project` in `src/lib.rs`               | → `compile_project` (path 3a)                                                                                             |
| 5   | **LSP / `yaoxiang check`** | Project branch of `lsp::handlers::diagnostics`        | From `src/lsp/handlers/diagnostics.rs:11`        | Within a project, uses `analyze_source_in_project` (Lsp form); see the same file for the single-file branch               |
|     |                            | `check_files_with_diagnostics`                        | `src/util/diagnostic/mod.rs:795-855`             | Groups files and uniformly uses `check_project` (`check_single_file` has been deleted)                                    |
| 6   | **wasm playground**        | `run_code` / `test_compile`                           | `run_code` / `test_compile` in `wasm/src/lib.rs` | `compile_playground` (`Program { kind: WasmPlayground }` + `Driver::run`) → path 1                                        |

The five stages on the single-file path (`pipeline.rs`) are:

| Stage               | Call site     | Implementation                                                            |
| ------------------- | ------------- | ------------------------------------------------------------------------- |
| lexing              | `149`         | `run_lexing` (`230-239`)                                                  |
| parsing             | `161`         | `run_parsing`                                                             |
| typecheck           | `173`         | `run_typecheck` (`268-285`)                                               |
| **proof_execution** | **`187-203`** | `run_proof_execution` (`306-311`) — RFC-027 Phase 2.5                     |
| ir_generation       | `205`         | `run_ir_generation`, with **monomorphization embedded in it** (`381-389`) |

### 11 stage-coverage inconsistencies

The table below provides evidence cell by cell. **A blank cell does not mean that the entry point
“does not do this thing”; it means that “there is no code in this entry point that does this
thing”**—which is precisely the nature of the defect.

| #   | Stage / behavior                                         | `pipeline` (single-file)                             | `compile_project`                                          | `check_project`                                              | `analyze_source_in_project` (LSP)  | `compile_embedded_module`                      |
| --- | -------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------- | ---------------------------------------------- |
| 1   | **proof_execution**                                      | **Yes**, `187-203`                                   | **No**                                                     | **No**                                                       | **No**                             | **No**                                         |
| 2   | Dead-code analysis                                       | Yes, `275-278` (gated by `config.dead_code.enabled`) | **No**                                                     | Yes, `356-377` (role-aware, no configuration gate)           | **No**                             | **No**                                         |
| 3   | W1006 local-module shadowing                             | **No**                                               | **No**                                                     | Yes, `336-348`                                               | **No**                             | **No**                                         |
| 4   | W1003 unused import                                      | Yes (`277` consumes `type_result.warnings`)          | **Collected but never emitted**                            | Yes, `350`                                                   | **No**                             | **No**                                         |
| 5   | W1001/W1002 dead-code family                             | Yes (same as 2)                                      | **No**                                                     | Yes (same as 2)                                              | **No**                             | **No**                                         |
| 6   | **Monomorphization**                                     | Yes, `381-389` (gated by `config.mono.enabled`)      | **No**                                                     | Not applicable                                               | Not applicable                     | **No**                                         |
| 7   | typecheck branch                                         | `check_module`                                       | `check_module` (`124`), **returns on first error** (`132`) | `check_module_collect_all` (via `315` → `493`), collects all | `check_module_collect_all` (`493`) | `check_module` (`1386`)                        |
| 8   | File discovery                                           | Not applicable                                       | `discover` (`101`, discards `used_by`/`shadow_events`)     | `discover_with_used` (`275`)                                 | `discover` (`454`)                 | Not applicable                                 |
| 9   | Role context (`surfaces`/`test_rules`/`roles::classify`) | **No**                                               | **No**                                                     | Yes (`321-328`)                                              | **No**                             | **No**                                         |
| 10  | Global-slot allocation                                   | Not applicable                                       | Yes, `allocate_global_slots` (`147`)                       | **No**                                                       | **No**                             | **No**                                         |
| 11  | IR generation + qualified-name rewriting + linking       | Yes (`205`)                                          | Yes (`152-236`)                                            | **No**                                                       | **No**                             | Yes (independent ModuleIR followed by merging) |

> **Review note (WBS 3.4.3, cell-by-cell verification on 2026-10-07):** This table is the diagnostic
> snapshot of the `9e02e4db` baseline and is retained unchanged. Differences in the current state
> after P3 lands are as follows:
>
> - **Row 1 has been fixed:** all five entry points share the same implementation in
>   `frontend/proof_execution.rs` (pipeline + four orchestrator entry points); the sole-consumer
>   defect no longer exists.
> - **Rows 2/4/5 have been fixed** (WBS 3.4.6, user decision “do it” on 2026-10-19): multi-file
>   `run` now emits W1003 and the dead-code-family warnings, and the W-code sets of the four
>   paths—single-file run, multi-file run, single-file check, and multi-file check—are normalized.
>   The single source of truth for the criterion is the shared implementation in the
>   `dead_code_analysis` arm.
> - **Row 6** (single-file-only monomorphization) → tracked under WBS 3.4.8 (prerequisite 4.1.3;
>   potential risk not yet proven to be a defect).
> - **Row 7**, the dual `check_module` / `check_module_collect_all` entry points → tracked under
>   4.2.7 (parameter-driven `Aggregation`).
> - The “#434 decision” previously referenced by the code had no registration in the documentation;
>   it has now been registered as RFC-039 **D57**.
> - **Asymmetry in embedded-std inclusion (a new fact outside the table, added on 2026-10-09):** the
>   single-file path unconditionally injects std.list through `merge_embedded_std_ir` (required for
>   for-loop desugaring; #117 hard switch), whereas multi-file `discover` previously recognized only
>   explicit `use` statements—project-local for loops compiled successfully but failed at runtime
>   with E6006, as demonstrated by a probe. This has been fixed and WBS 4.10.2 has been closed. The
>   related “multi-file path lacks the single-file parse hard-abort quirk” is tracked as WBS 4.10.1
>   and **has also been fixed** (it landed immediately after 4.2.2; the Check path was downgraded to
>   per-file collection). From this audit's perspective—stage coverage and field consumption—this is
>   a difference in compilation-unit membership, not a covered dimension.
>
> - **Embedded-std registration-surface coverage (construction finding in 4.2.5, fixed):** the
>   Registry arm repeatedly harvests registrations for embedded std units through
>   `extract_module_info`, which can replace the native half registered by `with_std()` under the
>   “native + yx surface merge” model (the native half such as `result.is_err` is lost → std.test
>   falsely reports E1043). This audit revealed a third missed dimension: merge semantics for **two
>   registration sources under the same module key**. The single-file path forms its registry only
>   once through `with_std()`, whereas the multi-file/Check Registry arm must insert unit by unit to
>   achieve coverage.

**Two points require precise wording, or the description will be incorrect:**

- **Rows 4/5 have been fixed (WBS 3.4.6):** the W-code sets of the multi-file `run`, single-file
  `run`, single-file `check`, and multi-file `check` paths have been normalized, with the single
  source of truth for the criterion in the dead-code analyzer. Rows 4/5 of this table are an
  audit-time snapshot.
- **The `main` entry-point criterion has been normalized:** `check_project` and `compile_project`
  share the `Stage::RoleClassification` arm. That arm holds both signals—`ExplicitSurfaces.bins`
  (the manifest-declared surface) and `is_bin_role` (whether a manifest exists)—instead of each path
  applying a separate criterion.

### Correctness gap: proof obligations are silently discarded (complete evidence chain)

**This is the core of this document. All eight steps below are independently verifiable.**

**Step 1 — There is a unique source of obligation production.**
`src/frontend/core/sema/layers/predicate.rs:232-239` is the only location in the entire repository
that constructs a non-empty `proof_calls`:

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

Its semantics are: “The predicate arguments of this refinement constraint are compile-time literals;
the proof function must actually be executed to determine the result.”

**Step 2 — The consumer is inside the checker, but it only produces and never consumes.**
`src/frontend/core/sema/checker.rs` contains **three isomorphic branches** that handle
`ProofResult::Unproven`:

| Branch                                                                                    | Location                                                                                                                      | Behavior                   |
| ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| Formal-parameter refinement validation (`revalidate_refined`, formerly `checker.rs:5164`) | `if calls.is_empty()` → infers a hard error (formerly `5170-5177`); `ctx.proof_calls.extend(calls.clone())` (formerly `5179`) | **Produces no diagnostic** |
| Call-site argument validation (`check_call_arg_refinements`, formerly `checker.rs:5306`)  | Infers a hard error (formerly `5308-5316`); `ctx.proof_calls.extend(calls)` (formerly `5318`)                                 | **Produces no diagnostic** |
| Return-position obligation (`check_return_refinement`, formerly `checker.rs:5420`)        | Infers a hard error (formerly `5442-5446`); `ctx.proof_calls.extend(calls)` (formerly `5448`)                                 | **Produces no diagnostic** |

The comment inside `revalidate_refined` in `checker/refinement.rs` originally stated (formerly
`checker.rs:5165-5169`):

> `RFC-027 §4/§9: Unproven → compile error, no degradation, no silent pass.` …
> `This branch therefore becomes a real line of defense rather than a forward-looking placeholder: silent pass must not be resurrected.`

In other words, the author knew that “producing no diagnostic” was a defect and explicitly
classified it as a **known intermediate state with nowhere to go**. The design assumed that “someone
would eventually read `proof_calls`.”

**Step 3 — The field is indeed populated in the result.** `check_module_impl` declares a local
`proof_calls`, collects into it (formerly `checker.rs:1234-1235`), and writes it into
`TypeCheckResult` as `proof_calls, // Phase 2.5 pre-registration of proof-function obligations`
(formerly `:1439`). The field is defined at `types.rs:29`.

**Step 4 — There is only one read site in the entire repository.** In production code,
`TypeCheckResult.proof_calls` (`types.rs:29`) is read in **only one place**,
`src/frontend/pipeline.rs:187` (passed at `189`):

```rust
// pipeline.rs:187-203
if !typecheck_result.type_result.proof_calls.is_empty() {
    let proof_result = self.run_proof_execution(
        &typecheck_result.type_result.proof_calls, ... );
    ...
}
```

(The other hits for the `proof_calls` identifier fall into three categories and are not consumers of
this field: three production-side collections in `checker.rs` and `checker/refinement.rs` (formerly
`:1234/4564/5494`); the same-named field on `ProofResult` at `verdict.rs:61`; and
`tests/rfc027_*.rs`, which read `ProofResult`.)

**Step 5 — All four orchestrator entry points bypass that layer.** The four orchestrator entry
points in `src/frontend/module/orchestrator.rs`—`compile_project` (`99`), `check_project` (`273`),
`check_source_in_project` (`450`), and `compile_embedded_module` (`1374`)—**do not call
`pipeline.rs`**. They call `TypeChecker::check_module` directly (`124` / `493` / `1386`).
Consequently, they cannot even reach the sole read site at `pipeline.rs:187`.

**Step 6 — Consequence: refinement obligations in the standard library itself also take the discard
path.** `compile_embedded_module` (`1374`, with the `check_module` call at `1386`) is responsible
for compiling embedded std. This means **the embedded std module's own proof obligations are
likewise not executed**.

**Step 7 — Consequence: constraints silently pass.** `y: Sorted(3) = 5`
(`Sorted: (x: Int) -> Type = { ... }`) **compiles successfully, runs successfully, and produces no
diagnostic** on the multi-file, check, and LSP paths. The proof function is never called.

**Step 8 (supplementary verification) — There is a second silent discard point within the layer.**
When `check_module_impl` handles the ownership-layer result (formerly `checker.rs:1303-1314`):

```rust
// Originally checker.rs:1313 (now inside check_module_impl)
ProofResult::Unproven { .. } => {}
```

**The ownership-checking layer's `Unproven` is swallowed by an empty match arm, with no diagnostic
and no accounting.** This directly contradicts the `5164` branch's promise that “silent pass must
not be resurrected,” and it is **independent of the orchestrator problem**: even if the entry-point
layer is completely fixed, this location will remain silent. It should be processed in the same
batch as the obligation ledger because it is the same class of problem.

### Why the tests did not catch it

**`tests/integration/multifile.rs` (726 lines / 27 `#[test]` functions) has zero hits for the three
keywords `Sorted`, `proof`, and `refin`.** The multi-file path has zero coverage of proof
obligations.

The three RFC-027 unit tests (`src/frontend/core/sema/tests/rfc027_phase25_proof_fn.rs`,
`rfc027_refined_transparency.rs`, and `rfc027_return_refinement.rs`) do assert that `proof_calls` is
non-empty—for example, `rfc027_return_refinement.rs:350-359` asserts that `result.proof_calls`
contains a `SumUpTo` call. However, they **all go through `check_source` →
`checker.check_module(&module)`** (`rfc027_return_refinement.rs:45/75`,
`rfc027_refined_transparency.rs:27/57`), and therefore **stop exactly before `pipeline.rs`**.

The test files' own documentation comments already state this.
`rfc027_refined_transparency.rs:13-15`:

> `This file asserts only what check_module can see. Proof calls (E4018) are executed by pipeline.rs after check_module, so cases that violate refinement belong at the .yx layer.`

**This is the shape of the problem: the tests verify that “the obligation was populated,” while the
bug is that “the consumer did not read it.”** A test that covers only the producer and not the
consumer is inherently immune to this class of defect.

### Stronger finding: the main corpus for the equivalence criteria follows the single-file path

The [equivalence-criteria document](07-equivalence-oracle.md) uses end-to-end differential testing
over the 293 `.yx` corpus files under `tests/yaoxiang/` as its **third criterion layer** and as the
primary acceptance mechanism for C2-stage changes. Measurements show:

- There is **no `yaoxiang.toml` anywhere under `tests/`** (zero glob hits across the entire
  directory).
- Therefore, `check_files_with_diagnostics` (`diagnostic/mod.rs:565`) takes the `standalone` branch
  for every corpus file (`614-616`) → `check_single_file` (`623-661`) →
  `Compiler::compile_with_source` (`635`) → `Pipeline::run` → **proof_execution executes**.
- In other words, **all 293 corpus files follow the single-file path, all cover proof_execution, and
  none cover the multi-file path.**

`tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx`
demonstrates this point directly. The file is annotated with `// expect: compile-error E4018` on
line 15, while its header comment on line 7 says “Status: ❌ should be rejected at compile
time”—**it passes precisely because it follows the only path that executes proof functions**.

**Conclusion: the third criterion layer needs a multi-file corpus layer; otherwise it cannot serve
as the acceptance mechanism for this document.** See Implementation Point S1.

### Obligation fields: 16 fields that are “contracts upon production,” with no mechanical guarantee

`TypeCheckResult` in `src/frontend/core/sema/types.rs` contains **16 fields** whose documentation
comments explicitly state “produced by stage X → consumed by stage Y.” In other words, they are
inherently **cross-stage obligations**:

| Field                        | Producer → consumer                                                                                                                                                                                                                                      |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `proof_calls`                | typecheck → **proof_execution**                                                                                                                                                                                                                          |
| `release_plan`               | ownership → IR generation (**keyed by `PlanId`**: read at `ir_gen.rs:360` (`type_result.release_plan.clone()`), used at `:3103` (`ReleasePlan::consume`); settlement-completion marker at `:1095`)                                                       |
| `escaped_refs`               | ownership → IR generation                                                                                                                                                                                                                                |
| `instantiation_requests`     | typecheck → monomorphization (`pipeline.rs:381`)                                                                                                                                                                                                         |
| `existential_coercions`      | typecheck → IR generation                                                                                                                                                                                                                                |
| `implementation_proofs`      | typecheck → IR generation                                                                                                                                                                                                                                |
| `sum_types`                  | typecheck → IR generation                                                                                                                                                                                                                                |
| `sum_type_param_names`       | typecheck → IR generation                                                                                                                                                                                                                                |
| `type_identity_by_local_key` | typecheck → lowering (writes the name → **type identity**; lower's write-name boundary implementation and guard tests read it; D64 §2.5, “identity must not be inferred backward from the name string”)                                                  |
| `operator_dispatches`        | typecheck → IR generation (span-keyed)                                                                                                                                                                                                                   |
| `overload_resolutions`       | typecheck → IR generation (**keyed by `PlanId`**—call-site identity: produced at `inference/expressions.rs:4550`, consumed at `ir_gen.rs:7697` / `:7772` (`OverloadResolutions::get`); settlement-completion marker at `:1097`)                          |
| `try_expr_impls`             | typecheck → IR generation (span-keyed: implements **type identity** + success payload + residual payload, all three settled in one `query_try_impl` call; IR names four methods accordingly and stores their result types)                               |
| `match_scrutinee_types`      | typecheck → IR generation (span-keyed)                                                                                                                                                                                                                   |
| `module_namespaces`          | typecheck → IR generation                                                                                                                                                                                                                                |
| `record_models`              | typecheck (one declaration-time pass) → IR generation (quantifier propagation; from B.2 onward, both the `TypeDeclField.quantity` witness field and constructor-argument/default-value population read this table)                                       |
| `expr_result_types`          | typecheck → IR generation (**keyed by `PlanId`**—call-site identity: produced by the Call arm of `inference/expressions/expr.rs`, consumed by `lower/query.rs::expr_value_type`; export points are convergent, and unconverged entries are not exported) |

> **Line-number convention:** this table records only field names and the “producer → consumer”
> relationship; it does not anchor line numbers—line numbers inevitably drift once a correct
> implementation changes (by inserting a comment or field). Under [coding-rules](../coding-rules.md)
> §7.1, these are “frozen implementation choices,” and the corresponding F4/F5 anchor gates were
> retired on 2026-12-01.

**Reclassification record (3.4.9, user decision A on 2026-10-13):** the original row 14,
`interface_impl_registry` (`types.rs:49`), has been **reclassified as an in-tree fact**: by design
it is consumed within a phase and is not an obligation because it has zero cross-stage reads:

- **Live in-phase consumption sites:** `operator_interfaces.rs:623` (operator queries read
  `env.interface_impl_registry`), seven constraint-solving queries in `inference/expressions.rs`
  (`:1514` / `:1646` / `:3151` / `:3876` / `:3899` / `:4400` / `:4408`), the read-only accessor at
  `checker.rs:214-217`, and injection of `body_checker` at `checker.rs:974`.
- **Direct proof of zero cross-stage reads:** `git grep -n 'interface_impl_registry' -- src/middle`
  → empty; on the `src/driver` side, only the ledger's own registration and documentation remain
  (removed in this round).
- **Disposition:** delete the documentation comment's claim that it is a “mirror for middle/LSP
  consumers”; retain the field and its in-phase consumption. The field is registered in
  `NON_OBLIGATION_FIELDS` in `src/driver/obligations.rs`, with a reason. If LSP genuinely needs this
  table in the future, register it under 4.6.x; **do not invent a consumer in this round**.

**These fields cross layers using `PlanId` (structural identity for statements/call sites), `Span`,
or name tables as keys.** The equivalence-criteria document already points out that a mismatch in
span-keyed contracts can “silently fail, with no error whatsoever” (`ReleasePlan` is a typical
example: if the two sides compute spans differently in any way, the `Drop` instruction silently
disappears).

Why did `release_plan` survive while `proof_calls` died? The difference is **structural, not
accidental**:

- The consumer of `release_plan`, `ir_gen.rs:360`
  (`release_plan: type_result.release_plan.clone()`), is inside `generate_ir_with_context`, and
  `compile_project:154-156` **happens to pass the complete `&TypeCheckResult` to it**. The consumer
  is in a downstream module, and that downstream module is on the mandatory path of every entry
  point.
- The consumer of `proof_calls` is at the **top level** of `pipeline.rs`, which belongs to **another
  entry-point implementation**. The orchestrator's four entry points never pass through the
  `pipeline.rs` layer.

**Verified fact:** the repository currently has **no mechanism whatsoever** that guarantees these 16
fields are consumed. The only “protection” is that `ReleasePlan` happened to ride along with IR
generation.

### Non-obligation field registry: channel, in-phase, and in-tree-fact fields in `TypeCheckResult`

**`NON_OBLIGATION_FIELDS` (9 entries):** every field in `TypeCheckResult` that is not a cross-stage
obligation is registered individually, with a field name and reason. This registry is
**complementary** to the obligation-field table above:

| Field                     | Why it is not a cross-stage obligation (key point)                                                                                                                                                                                                                                                                                                                               |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `module_name`             | Unit-identity metadata (zero hits in `src/middle`)                                                                                                                                                                                                                                                                                                                               |
| `diagnostics`             | Error-diagnostic channel (an existing channel, not a “contract upon production”)                                                                                                                                                                                                                                                                                                 |
| `bindings`                | Has cross-stage reads (`ir_gen.rs:735/:5034`), but its documentation comment does not declare a cross-stage contract ⇒ not adopted                                                                                                                                                                                                                                               |
| `local_var_types`         | Used for diagnostic rendering (`ir_gen.rs:852/:4543/:4794`); like `bindings`, no contract was declared ⇒ not adopted                                                                                                                                                                                                                                                             |
| `semantic_db`             | Its consumer is LSP (from 4.6.1, exported through the `DriverOutcome.semantic_db` channel at `src/lsp/server.rs:482`); not a compilation-stage obligation                                                                                                                                                                                                                        |
| `trait_table`             | Cross-stage reads at `ir_gen.rs:4336/:6867`, but its documentation comment declares no contract                                                                                                                                                                                                                                                                                  |
| `warnings`                | Warning-diagnostic channel (same category as `diagnostics`)                                                                                                                                                                                                                                                                                                                      |
| `interface_impl_registry` | In-tree fact (user decision A in 3.4.9; see the reclassification record under “Obligation fields”)                                                                                                                                                                                                                                                                               |
| `method_def_ir_names`     | Cross-stage mapping (typecheck produces mangled names from each method declaration's statement `PlanId` → IR generation reads only the name, WBS 7c.3); a miss fails loudly with E3005 and has no silent surface; consumption granularity is per declaration rather than a non-empty set per unit, so the ledger's “a unit that produces must deliver” convention does not apply |

**Why the answer is not to “wire up a consumer”:** creating downstream consumers for these fields
would invent false obligations and disguise fields that “by design do not require cross-stage
consumption” as contract defects. The correct closure mechanism is **reverse containment**—the
`TypeCheckResult` field set = obligation inventory ∪ non-obligation registry.
`scripts/ci/check-obligations.py` criterion 1 enforces this as a hard gate: adding a field without
registering it, deleting a field without synchronizing it, omitting the reason for a non-obligation
entry, or overlapping the two tables all fail immediately.

### Four additional contract defects in the proof layer

The following all come from analysis of the proof layer. They are independent of the entry-point
divergence, but all belong to the class of “stage contracts are not enforced.”

**(a) Layer order is declared only in documentation and is not mechanically enforced; the
`equivalence` layer is not in the pipeline.**

`src/frontend/core/sema/layers/README.md` describes the actual call order of
`checker.rs::check_module_impl` (anchored by function names/drive points, with line numbers taken
from the current tree):

| Actual order | Call site                                                                                                                                                                                                                         | Corresponding layer |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1            | Refinement traversal driver `predicate::check_predicate` (two sites: `revalidate_refined` contains the E2030 criterion; `judge_refined_obligation` is the sole decision unit shared by call-site and return-position obligations) | `predicate.rs`      |
| 2            | `termination::TerminationChecker::check_module`                                                                                                                                                                                   | `termination.rs`    |
| 3            | `ownership::check_ownership`                                                                                                                                                                                                      | `ownership.rs`      |
| 4            | Type-constraint solving `env.solver().solve()` (not under `layers/`)                                                                                                                                                              | —                   |
| —            | `equivalence::check_type_equivalence` — **zero calls in `checker.rs`** (narrowed to `pub(crate)` in P10 S5)                                                                                                                       | `equivalence.rs`    |

The layer-number labels (`equivalence.rs` = 0, `ownership.rs` = 1, `predicate.rs` = 3) exist only in
each module's own header comment and do not correspond to the call order. The README contains no
“number → invocation timing” mapping.

`equivalence` is used only as an `is_subtype` utility in `inference/assignment.rs:17` and has
nothing to do with `ProofResult`. At the same time, **there is no short-circuiting
whatsoever**—`check_module_impl` adds termination errors one by one and then continues downward. “A
lower layer failing means upper layers do not run” is not a fact.

**(b) The SMT backend has three acquisition strategies and two failure philosophies.**

> **Review note (2026-10-07):** the hard-failure panic was removed by P3's 3.3.1 (the SOLVER slot
> was made optional, with absence conservatively degrading to `SMTResult::Unknown`); “silent
> skipping (no injection)” was supplemented with a W1081 signal by 3.4.2. Unification of the three
> forms (singletonization) is to be executed according to **RFC-039 D58**, at the actual fix
> location `proof/smt/backend.rs` (adding a process-wide shared singleton + `with_shared_solver`
> closure interface). The `default_solver() → &'static` formulation in the 02 change list is
> superseded by D58 (a bare `&'static` reference is infeasible: `dyn Solver` is not `Sync`).

| Consumer                                                                                 | Acquisition strategy                                     | When the solver is unavailable                               |
| ---------------------------------------------------------------------------------------- | -------------------------------------------------------- | ------------------------------------------------------------ |
| `predicate.rs:34-36`                                                                     | Global `static SOLVER: LazyLock<Mutex<Box<dyn Solver>>>` | **`.expect("Z3 solver initialization failed…")` → panic**    |
| `termination.rs` (injected through `check_module_impl`, formerly `checker.rs:1265-1268`) | Injected at construction time via `with_solver_owned`    | `None` → **silently skipped** (not injected)                 |
| `ownership.rs:627` (back-edge-cut decision)                                              | Calls `default_solver()` **on every invocation**         | `None => return false` (`629`) → conservatively does not cut |

The comment at `predicate.rs:31-32` explicitly chooses hard failure: “Initialization failure remains
a **hard failure**: softening it would misdiagnose ‘Z3 is not installed’ as ‘the constraint exceeds
the solver's capabilities’.” By contrast, the contract documentation at `backend.rs:60` states:
“`None`: backend unavailable… **the caller should degrade conservatively**.” **Two philosophies
coexist in the same codebase, and the hard-failure path panics instead of returning an error.**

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

**This is a factory function, not a singleton**—every call performs `Z3Backend::new()`, creating a
new Z3 context. `Z3Backend`'s cache field (`proof/smt/z3_backend.rs:26`,
`cache: RefCell<HashMap<u64, SMTResult>>`) is **per instance**, while the documentation comment at
`z3_backend.rs:17` states that “SMT query results are cached in `cache`.” Because it is not shared
across calls, **this cache can never be hit in this calling mode**.

(By contrast, the `LazyLock` at `predicate.rs:34-36` really is a singleton. It is the same backend
under two lifecycle strategies.)

**(d) The checker silently degrades, and the comment does not match actual behavior.** The two
`body_checker` fallbacks in `check_module_impl` (formerly `checker.rs:1283-1287` and `1289-1293`):

```rust
let ledger = self.body_checker.as_ref()
    .map(|bc| bc.var_type_ledger().clone())
    .unwrap_or_default();          // body_checker is None → empty type ledger
let call_ownership = self.body_checker.as_ref()
    .map(|bc| bc.call_ownership.clone())
    .unwrap_or_default();          // body_checker is None → empty call-ownership table
```

When `body_checker` is `None`, ownership checking receives an **empty type ledger and empty call
table** and continues running—ownership analysis degrades to “nothing conflicts,” **with no warning
whatsoever**. Recommended handling: record it as a warning-level diagnostic, or at least leave a
trace in the obligation ledger.

`check_module_impl`'s comment says that termination checking runs “after type checking and before
constraint solving.” In reality, `self.env.solver().solve()` runs after it (formerly
`checker.rs:1320`; termination formerly `:1256`, ownership formerly `:1296`)—**the “before” in the
comment is actually “two layers later.”**

### wasm status: hosted by a shim crate, with branches in 29 files that remain live

The wasm target **has been built and is built in CI**; the `cdylib` is not in the main crate but in
a separate shim crate.

| Fact                                                                                          | Evidence                                                                                                                                                                                                                                                                                                           |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The main crate is `rlib` only                                                                 | `Cargo.toml:29-31`                                                                                                                                                                                                                                                                                                 |
| **The shim crate provides the `cdylib` + `wasm-bindgen`**                                     | `wasm/Cargo.toml:10-11` (`crate-type = ["cdylib"]`), `wasm/Cargo.toml:18` (`wasm-bindgen = "0.2"`)                                                                                                                                                                                                                 |
| The shim depends on the main crate's library (rlib)                                           | `wasm/Cargo.toml:17`, `yaoxiang = { path = "..", default-features = false }`                                                                                                                                                                                                                                       |
| The main crate has a wasm-target dependency section                                           | `Cargo.toml:139-140`, `[target.'cfg(target_arch = "wasm32")'.dependencies]` / `web-time = "1"` (`Cargo.toml:131-137` is the corresponding non-wasm section: tokio/ureq/tempfile)                                                                                                                                   |
| The shim directory is excluded from the main workspace                                        | `Cargo.toml:3`, `exclude = ["wasm", ...]`                                                                                                                                                                                                                                                                          |
| **CI has four wasm builds**                                                                   | `_build-wasm.yml` (reusable workflow, `:77`, `wasm-pack build --target web --out-name yaoxiang`); callers `dist-release.yml:267-273` (artifact `yaoxiang-wasm`), `docs-deploy.yml:23-56` (unpacked into `docs/src/.vitepress/public/wasm`, i.e. the playground), and `nightly.yml:110-114`                         |
| The Z3 wasm static library is prebuilt with Emscripten and published in the `z3-wasm` Release | `_build-z3-wasm.yml` (build and publish; from `:12`, explains the reason for pinning a Release); consumer `_build-wasm.yml:43` downloads `z3-wasm-4.16.0.tar.gz` from a fixed URL; **a download failure is a hard error** (`:50` reports `::error::` and aborts, see #435), and is no longer degraded to a warning |
| **29 files** contain the literal `wasm32`                                                     | Of these, **22** have actual `#[cfg(...)]` attributes, while the other 7 mention it only in documentation (see the “F2 determination” subsection of `06-cleanup-inventory.md` for the list and per-file determinations)                                                                                            |
| `orchestrator.rs` has 16 occurrences                                                          | 10 attributes (4 positive + 6 negative) + 6 comments                                                                                                                                                                                                                                                               |
| `src/lib.rs` has 11 occurrences                                                               | All are attributes (`28/31/33/47/145/147/151/170/187/196/269`)                                                                                                                                                                                                                                                     |

**Conclusion: the `#[cfg(target_arch = "wasm32")]` branches in these 29 files are load-bearing.**
They determine which main-crate APIs `wasm/src/lib.rs` (152 lines) can call for the wasm
target—`src/lib.rs:151/170/187` gate `run_file` / `run_project` / `build_bytecode` as a whole (all
three require `std::fs`), while the shim follows a different path.

**This also yields a fact directly relevant to this document:** the playground entry point
`compile_playground` in `wasm/src/lib.rs` (`:84`) constructs `Program { kind: WasmPlayground }` and
passes it to `Driver::run` (the JS-side entry point is `run_code`, `:122`)—**the single-file path**.
Therefore:

| Path consuming `proof_calls`                              | Executes the proof function |
| --------------------------------------------------------- | --------------------------- |
| Single-file CLI (`run_file` in `src/lib.rs`, `:152`)      | **Yes**                     |
| wasm playground (`run_code` in `wasm/src/lib.rs`, `:122`) | **Yes**                     |
| `build_bytecode` (`src/lib.rs`, `:188`)                   | **Yes**                     |
| Multi-file `run` (`compile_project`)                      | **No**                      |
| `check` (`check_project`)                                 | **No**                      |
| LSP within a project (`analyze_source_in_project`)        | **No**                      |

That is: **the existence of `wasm/` changes “proof_execution has only one consumer” into “it has
three,” but all three are on the single-file side.** When the unified Driver was implemented, this
path was already covered by `ProgramKind::WasmPlayground` (`src/driver/program.rs:31`, sharing the
same single-file stage table as `SingleFile`, `:135`); the implementation record appears in row
**4.2.8** of `09-execution-wbs.md` (`wasm` now uses `ProgramKind::WasmPlayground`, `:274`).

(Cleanup scope—which of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative) are
unreachable in playground scenarios—is assigned to the “F2 determination” subsection of
`06-cleanup-inventory.md`: four wasm arms are unreachable at playground runtime but load-bearing at
compile time, while six `not(wasm32)` arms are load-bearing in the native three stage tables; there
is no low-risk item that can be deleted outright. The RFC-039 open question “create a wasm target,
or delete these branches” is **now obsolete**: the target has been built.)

---

## Target Design

### 1. Stage model: the `Stage` enum (exhaustively enumerable, not registered at runtime)

**Core constraint: `Stage` is a compile-time-exhaustively-enumerable enum; runtime registration is
forbidden.** The reason is that Rust's exhaustive `match` can force at compile time that “a new
stage must be handled by the orchestration layer”—exactly the mechanism already proven effective by
the opcode table (RFC-039 routing table B).

```rust
// src/driver/stage.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    VendorConsistency,  // Vendor consistency verification          Project
    Discovery,          // File discovery                  Project
    Parsing,            // Lexical + syntactic               PerModule
    Registry,           // Module-registry construction            Project
    RoleClassification, // Role classification (Script/Bin/…)   Project
    Typecheck,          // Type checking (including the embedded proof layer)   PerModule
    DeadCodeAnalysis,   // Dead-code-family analysis              Project
    ProofExecution,     // Compile-time execution of proof functions         PerModule
    GlobalSlotAlloc,    // Global-slot allocation              Project
    IrGeneration,       // AST → ModuleIR            PerModule
    Monomorphization,   // Monomorphization                    Project
    Linking,            // Cross-module linking / IR merging       Project
}

impl Stage {
    /// All stages. When a variant is added, this array and the exhaustive `match` in `dispatch` will both fail to compile.
    pub const ALL: &'static [Stage] = &[ /* All 12, in topological order */ ];

    pub fn scope(self) -> StageScope {
        match self { /* PerModule / Project */ }
    }
}

pub enum StageScope { PerModule, Project }
```

**Purpose of `StageScope`:** `PerModule` (run once per compilation unit) and `Project` (run once per
project) turn “which stages must run per module and which must run once per project” into a
type-level fact. Stages with `Project` scope are structurally guaranteed by `dispatch` to run only
once. This eliminates questions such as “should `allocate_global_slots` be called once per file?”
that currently require human reasoning in `orchestrator.rs`.

**The stage table is ordered topologically rather than alphabetically**, because failure propagation
depends on order.

#### Correction of stage order based on the data flow

**The order is determined by the data flow:**

1. **`Parsing` precedes `Registry` / `RoleClassification`:** signature collection
   (`extract_module_info`) and `ast_has_main` both consume AST products. Hiding parsing inside the
   Registry arm would make the stage table misrepresent the data flow, and multi-file parsing would
   run twice instead of once. Parse failures follow Rust-style collection semantics: the Check path
   degrades to per-file diagnostic collection, and a broken file exits the compilation unit (does
   not enter the registry, so importers report E5001); the MultiFile path retains hard abort
   semantics (under FailFast, a broken file cannot produce IR, which is correct semantics and
   remains permanently pinned).
2. **`Monomorphization` follows `IrGeneration`:** monomorphization consumes the IR product
   (`Monomorphizer::monomorphize(&ir, …)` in `pipeline.rs`).
3. **The Check form follows the topological order of `Stage::ALL`:** dead-code analysis runs
   **before** proof (there is no data dependency between them, and the diagnostic sets are
   identical—C2 set semantics; only the order of diagnostics within a file is normalized). The
   single-file path embeds dead-code analysis in type checking before proof, which is already within
   the ALL order.
4. **The Check form has 16 data-dependency edges:** `RoleClassification` consumes Discovery's
   `used_by` edge set, and `DeadCodeAnalysis` consumes Discovery's W1006 shadowing events. E3020
   entry validation is in the `RoleClassification` arm (Check has no Linking stage, so the arm
   holding the surfaces and AST performs validation). The order of diagnostics within a file =
   topological stage order (E3020 → typecheck → W1006/W1003/dead code → proof); the diagnostic set
   remains unchanged (C2).

### 2. Obligation ledger: `Obligations` + `assert_drained()`

**Design objective:** turn “a field was produced but nobody consumed it” from an undetectable
condition into a fact that can be asserted at compile time or test time. RFC-039 has already
identified this as “the single highest-value item.”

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
    /// Every unconsumed field produces one W-level diagnostic (by default), or a hard error (in strict mode).
    pub fn assert_drained(&self) -> Vec<Diagnostic>;
}
```

**Settlement semantics are divided into three tiers:**

| Situation                                       | Criterion                                                                | Handling                                                                                              |
| ----------------------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| The obligation is read by its declared consumer | The field in `Obligations` is `take()`n/marked consumed                  | Pass                                                                                                  |
| The obligation is non-empty but has no consumer | The field is non-empty + the consumer stage has run + no delivery marker | Produce `W1090` (**emission level `E`**; the code number remains in the W family, as explained below) |
| The obligation is empty                         | The field is empty                                                       | Pass (no consumption required)                                                                        |

**The emission level is `E`** (from 4.3.2 onward): fixing obligation discarding **changes the
diagnostic set**, and the C2 criterion requires that “the diagnostic sets of all entry points be
identical.” The two-step approach was to observe at W level first, confirm that the criteria are
usable, and then raise it to E, avoiding a one-time flood of previously silent `Unproven`
diagnostics in `yaoxiang check`. The code number remains in the W family
(`src/util/diagnostic/codes/w1xxx.rs`); the level is explicitly set to `Severity::Error` at the
settlement point. See Implementation Point S4.

**There is exactly one call site for `assert_drained()`:** `Driver::run`, at the end of the stage
table and before producing `CompilationResult`.

**Companion static gate:** RFC-039 has already proposed `scripts/ci/check-obligations.py` (a field
appearing at least twice but with no read in a third file → failure). `assert_drained()` is the
**runtime** gate, while the script is the **static** gate. They complement each other, and both are
required.

#### Landed form of the obligation ledger (`Obligations` / `assert_drained`)

The **deliverables, measured results, and 4.3.2 interface** correspond one by one to code file:line
references (landing commit `1941cc47a`, verification tree `99079bc52`). It is also the **third** of
the three mechanisms that ensure the red list is “not silent” (the other two are the audit surface
and the static gate).

**I. Deliverables (file:line)**

- Ledger `src/driver/obligations.rs`: 13-entry obligation inventory `INVENTORY` (`:201`, field
  name/consumer stage/red list), **non-obligation field registry `NON_OBLIGATION_FIELDS` (`:175`, 9
  entries with reasons)**, delivery-marker ledger `DeliveryLedger`, pure settlement
  `settle_obligations` (`:577`), outbound emission `emit_obligation_diagnostics` (`:654`),
  non-consumer gating `consumer_visible_unit` (`:538`), skip criterion `consumer_stage_skipped`
  (`:549`), IrGeneration delivery set `IR_GENERATION_DELIVERED` (`:285`), and W1090 code-string
  constant `OBLIGATION_UNDRAINED_CODE`.
- **Sole settlement point:** at the end of the `Driver::run` stage table, before `into_outcome()`
  produces `CompilationResult`—`src/driver/mod.rs:110` (`State::assert_drained`,
  obligations.rs:570). The early-return path for `Aggregation::FailFast` also settles (the ledger
  must still balance).
- **Seven delivery points** (one per arm; removing any one of them makes runtime W1090 fire):
  ProofExecution at `src/driver/arms.rs:554` (`proof_calls()` is the sole outward read path for this
  obligation from `TypeCheckResult`, `types.rs:170`); IrGeneration at `arms.rs:672` (Check) / `:726`
  (Embedded) / `:781` (SingleFile·WasmPlayground) / `:842` (MultiFile)—four instances of the same
  delivery interface: `AstToIrGenerator::new_with_type_result` / `middle::generate_ir_with_context`;
  Monomorphization at `arms.rs:936` (single-file direct request-table read) / `:1221`
  (MultiFile·Check: aggregation in the Linking arm, with `driver/helpers.rs:295` reading each unit's
  `instantiation_requests`).
- Audit surface: `DriverOutcome.obligations` (`src/driver/state.rs:73`) =
  `ObligationSettlement{ findings, pairs, empty, consumer_stage_absent, consumer_stage_skipped, delivered, drained_kinds, emitted }`;
  the conservation equation
  `pairs = empty + consumer_stage_absent + consumer_stage_skipped + delivered + findings.len()` is
  pinned by test cases.
- Diagnostic code: W1090 is registered at `src/util/diagnostic/codes/w1xxx.rs:32`
  (`span_exempt=true`, with the reason written above the entry at `:26-31`—the settlement
  granularity is “unit × obligation,” which has no user-identifiable source location, so no dummy
  span is inserted); six locale texts are provided under `locales/*.json`. **Emission level:** since
  4.3.2 it is **error** (same-code elevation to E, see section III below), determined by the
  explicit `.severity(Severity::Error)` in `to_diagnostic` (obligations.rs:444); the code number
  remains in the W family.
- Static gate: `scripts/ci/check-obligations.py`; new CI job `obligations`
  (`.github/workflows/ci.yml:140-155`, including `--selftest`).

**II. Cell-by-cell implementation of the three-tier table and the two added tiers**

| Situation in the three-tier table above         | Implementation criterion                                                                                | Code                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ---------------------- |
| The obligation is read by its declared consumer | **A delivery marker exists** (the marker ↔ actual read is reconciled by the static gate; see section V) | obligations.rs:618-623 |
| The obligation is non-empty but has no consumer | Non-empty + the consumer stage has run + no marker → W1090 (**error level**, see section III)           | obligations.rs:624-630 |
| The obligation is empty                         | `Obligation::is_produced` checks each field for emptiness → pass                                        | obligations.rs:587-591 |

Two **added tiers** (user decision on 2026-10-13; not present in the original sketch):

1. **S1**: The obligation's consumer stage is not in the stage table for this `ProgramKind` → **not
   considered outstanding** (obligations.rs:593-597). Evidence: `LSP_STAGES` has no
   IrGeneration/Monomorphization (program.rs:112-119), and `EMBEDDED_STAGES` has no Monomorphization
   (:121-126).
2. **Skip exemption**: The consumer stage was skipped due to `SkipReason::UpstreamFailed` /
   `ConfigDisabled` → not considered outstanding (obligations.rs:598-602). `NoObligations` **does
   not** grant an exemption—if an obligation is non-empty while the stage declares that it has no
   obligations, the ledger is not balanced and must be reported.

**III. Outbound policy (“decision C”) and the measured results behind it**

**4.3.1 (observation period):** this mechanism emits **only at W level** (W1090); there is **no
strict switch**. **4.3.2 (terminal state, user decision A on 2026-10-13):** **the same code is
elevated to E**—the `W1090` code number remains unchanged, while the emission level is raised to
**error** (explicit `.severity(Severity::Error)`, `to_diagnostic` obligations.rs:444); **no new E
code is added** (the same fact with two codes would create parallel representations). **The
elevation changes only the emission level, not the emission conditions.** **This is a D-class
breaking item under D59** (it changes externally observable behavior), and is registered faithfully:
healthy programs emit nothing (when all obligations have delivery markers), so existing corpora and
user programs are unaffected (342/342 “difference: empty”); however, if a run actually encounters an
undelivered obligation, that diagnostic **counts toward `error_count`, renders as `error[W1090]`,
and produces a nonzero exit code**—unlike the previous “W level does not block compilation”
behavior. The convention that code family and emission level are decoupled has been registered in
RFC-013's “Emission channel” section (the code-number prefix determines numbering ownership only;
the level is determined by the explicit severity at the construction site). Mechanism facts
(measured): the severity is taken from an explicit `.severity()`; otherwise, “a code beginning with
`W` → Warning” (`codes/builder.rs:186-203`), and the registry's `ErrorCategory` does **not**
participate in severity determination; the exit code is determined by `(error_count, warning_count)`
(`util/diagnostic/command.rs:87`) and `--deny-warnings` (`src/main.rs:567-568`), so **since 4.3.2,
W1090 follows `error_count` through its explicit error severity**.

**Red-list fields do not enter the user-visible diagnostic stream** (captain's decision C on
2026-10-13; the current red list has been reduced to zero, see section IV). The reasons are
reproducible:

- Decision A (emit red-list fields at W level) has a measured cost: `interface_impl_registry` is
  populated from typecheck's prebuilt table and is **always non-empty**, so emitting it per
  compilation unit produces a **constant signal** with no discriminating power, while breaking three
  existing external contracts—“zero diagnostics for clean programs / zero diagnostics for LSP /
  `warning_count == 0`”: `cargo test --lib --all-features` measured **12 existing test cases turning
  red**, of which **8 were in out-of-scope paths** (`orchestrator/tests/namespace_data_access.rs`
  ×5, `lsp/handlers/tests/diagnostics.rs` ×2, `util/diagnostic/tests/mod_tests.rs` ×1; the other 4
  were under `src/driver/tests/`), and 24/342 corpus fixtures changed. The only viable modification
  would be to “filter W1090 out of zero-diagnostic assertions,” which means weakening an existing
  criterion.
- Decision B (downgrade to Info level) would still break 9/12 of the list-based assertions, and Info
  is not “output according to the decided level.”
- The measured result of Decision C: **zero changes to existing test cases** and **zero changes to
  the corpus baseline** (342/342 “difference: empty, behavior equivalent”). Runtime W1090 becomes a
  **discriminating regression detector**—the healthy tree remains silent throughout, and removing
  any one delivery marker makes it fire (a marker-removal mutation was performed at each of the
  three delivery points; CLI `check` printed two `warning [W1090]` diagnostics when the marker was
  removed from the Check arm).

The red list's “not silent” requirement is borne by three mechanisms: ① the
`DriverOutcome.obligations.findings` audit surface (emitted on every run, including the WBS ID and
evidence pointers); ② `check-obligations.py`, which prints the red list on every run (currently
empty) and performs staleness detection; ③ this section.

**IV. Current state of the red list (ledger closure) and implementation records for
3.4.4/3.4.5/3.4.9**

The red list has gone from 3 → **0**—all three cleanup tasks landed on 2026-10-13:

Note: the line anchors below record the file state **as of 2026-10-22**; after P5 split checker into
`checker.rs` + `checker/{semantic_tokens,refinement,annotations}.rs` on 2026-10-26, line numbers in
`checker.rs` shifted as a whole. The following anchors no longer correspond to the current file and
are retained only as historical citations.

- **3.4.4 `variant_ctor_calls` → delete the field.** Its declared responsibility (“ir_gen generates
  CreateVariant”) is equivalently fulfilled by in-place shape detection on the IR side:
  `src/middle/core/ir_gen.rs:7448`, `fn detect_variant_ctor_call` (the same AST shape
  `FieldAccess{Call(Var)/Var}` + declaration order taken from `sum_type_variants`); the call site at
  `:7496` replaces the entire Call with `CreateVariant`; the function's documentation explicitly
  states that “span keys are unreliable across systems (the two sides have different semantics for
  the span of a Call node), so detection is performed in place”—**wiring up a consumer would
  reintroduce the already-fixed span-mismatch defect**. Removal surface: the `types.rs` field,
  collection at `checker.rs:1489-1493/:1565`, the collection chain in `inference/expressions.rs` and
  `inference/statements.rs`, and the `VariantCtorCall` structure in `environment.rs`; type inference
  by `infer_variant_ctor_call` and all diagnostics remain **unchanged**.
- **3.4.5 `method_overload_ir_names` → delete the cross-stage mirror** (retain it as an in-phase
  candidate-name table and in `overload_resolutions`). All read/write sites: written in phase
  (registered in `environment.rs:205-219` in the same order as `method_overloads` → `checker.rs:972`
  → `inference/statements.rs:2871-2874` → `inference/expressions.rs:498`), read in phase (the
  decision point in `expressions.rs:4490-4550`; the sole match at `:4550` writes
  `overload_resolutions`); what was deleted is the **zero-reader mirror** injected by
  `checker.rs:1558` into `TypeCheckResult`. Naming facts remain singly expressed: the candidate-name
  table (in phase) + span-keyed decisions (cross-stage, constructed at `ir_gen.rs:380`, consumed at
  `:7632/:7705`); mangled definition-side names are computed independently by `method_def_ordinals`
  (`:1828`).

- **3.4.9 `interface_impl_registry` → reclassified as an in-tree fact** (user decision A; see the
  reclassification record in this document's obligation-field table). What was deleted is the
  documentation comment's claim that it is a “mirror for middle/LSP consumers” (`types.rs:47-48`);
  the field and its in-phase consumption are retained (`operator_interfaces.rs:623` for operator
  queries, seven constraint-solving queries in `inference/expressions.rs`, and the read-only
  accessor at `checker.rs:214-217`); direct proof of zero cross-stage reads:
  `git grep -n 'interface_impl_registry' -- src/middle` → empty. **Why not wire up a consumer:** the
  table's contents are an environment mirror populated from typecheck's prebuilt table (always
  non-empty). If LSP genuinely needs it, register it under 4.6.x; creating a consumer for a field
  that “by design does not require cross-stage consumption” would introduce a false obligation into
  the ledger.

After the cleanup, the **field census is closed by “obligation inventory ∪ non-obligation field
registry (`NON_OBLIGATION_FIELDS`, including reasons)”**—the reverse-containment endpoint of gate
criterion 1 protects this end to end (adding a field without registration / deleting a field without
synchronization both fail immediately). The red-list **mechanism** is retained: criterion 4's
staleness detection and the `--selftest` `stale-red-list` fixture continue to cover its detection
surface; future re-registration requires an explicit decision.

In line with the cleanup, the convention changed as follows: obligation inventory 16 → **13**
(`INVENTORY` / `Obligation::ALL` / this document's obligation-field table); the gate's `--selftest`
now covers seven fixture categories (adding “unregistered field,” “stale anchor,” and “empty red
list”), as described in
`tests/baselines/obligations-gate/{stale-manifest,stale-struct,stale-red-list,unregistered-field,stale-anchor}/`.

**V. Actual criteria of the static gate (9.2)** (three more hard criteria beyond the sentence in the
original sketch)

1. **Three-way reconciliation + reverse containment (F2) + anchor validation (F1):** `INVENTORY` in
   `obligations.rs` ↔ the `TypeCheckResult` field definitions ↔ this document's “Obligation fields”
   table (including the table header's count declaration); any drift fails. Furthermore, the
   `TypeCheckResult` field set must be **exactly equal** to “obligation inventory ∪ non-obligation
   registry (`NON_OBLIGATION_FIELDS`, including reasons)”—adding a field without registration,
   deleting a field without synchronization, omitting the reason for a non-obligation entry, or
   overlapping the two tables all fail immediately.
2. **Read evidence:** non-red-list obligations must have a genuine read in the **declared consumer
   file** (`.fieldname` member access; comments/tests/strings do not count). This makes “delivery
   marker ↔ actual downstream read” a hard criterion (the principal risk of mechanism A is drift
   between the two).
3. **Delivery markers:** non-red-list obligations must be marked at a delivery point; red-list
   entries must not be marked.
4. **Red-list staleness detection:** red-list fields must have zero genuine reads (the emergence of
   a consumer fails the gate), and each entry must include a WBS ID and evidence pointer. There is
   also `--selftest`: it includes counterexamples/positive fixtures; counterexamples must fail and
   positive examples must pass, proving that the detector is not idle.

**VI. Point-by-point deviations from the original sketch**

1. The sketch's `pub struct Obligations { …fields… }` **does not copy the fields individually**: the
   obligation data remains owned by `TypeCheckResult`, while the ledger records only the
   “inventory + delivery markers + settlement conclusions.” The reason is that copying the fields
   would create two sources of truth (the fields originate separately from the checker and ownership
   layer in typecheck) and would inevitably drift; the cross-layer data plane should not be
   duplicated into the orchestration layer.
2. The sketch's `take()` / “mark consumed” approach **was not adopted**. It was replaced by
   `is_produced` emptiness checks + `DeliveryLedger` delivery markers. The reason is that an
   obligation and its product are the same data; `take()` would remove what downstream code needs.
   Moreover, 11 IrGeneration obligations have the form “the complete `&TypeCheckResult` is handed to
   ir_gen,” so they cannot be taken field by field.
3. The sketch signature `pub fn assert_drained(&self) -> Vec<Diagnostic>` → actual
   `State::assert_drained(&mut self)`: conclusions are written to `DriverOutcome.obligations`, while
   diagnostics are routed by `ProgramKind`: Check/Lsp use the per-file collection channel; other
   forms are routed **by severity** (since 4.3.2, W1090 is E level)—single-file uses
   `PipelineError::TypeCheck` (the outbound arm at obligations.rs:654), while multi-file/embedded
   record an `OrchestratorError` failure separately (otherwise `result.errors` would have no
   consumer). The reason is that returning `Vec<Diagnostic>` would lose form-based routing—Check
   diagnostics must remain attributable to individual files.
4. The first tier of the three-tier table changes from “the obligation is read by its declared
   consumer” to “a delivery marker exists”; “marker ↔ actual read” is handled by the static gate
   (criterion 2 in section V).
5. The second tier's “`strict` mode elevates to E level” **does not use a strict switch**. It is
   replaced by **4.3.2 elevation of the same code to E** (it is elevated even without a strict
   switch, because zero emission in the healthy state is sufficiently safe; R4).
6. The static-gate criterion was upgraded from “a field appears at least twice but has no read in a
   third file” to the four criteria in section V.
7. The two added tiers not present in the sketch (S1 and skip exemption) appear in section II.
8. The single test name `test_obligations_drained` mentioned in the S1/S4 table actually landed as
   **20 test cases** in `src/driver/tests/obligations.rs` (first an `#[ignore]` skeleton, then
   turned green; red-state record: removing the sole settlement point yields `pairs: 0` and six
   failures). The S1/S4 rows have been synchronized with the actual file.

**VII. Implementation record for 4.3.2 (level assignment + gate hardening)**

- **Inputs for field-by-field review:** `ObligationSettlement.drained_kinds` (the kinds of
  obligation actually drained in this run, available per run) and the five counts (the conservation
  equation in section II); combined with the audit surface `findings`, this provides the fact of
  “whether this field has ever been consumed by any entry point.”
- **Level: elevation of the same code to E has landed** (2026-10-13, user decision A; see the
  terminal-state registration and D59 D-class breaking-item declaration in section III).
  Implementation: explicit `.severity(Severity::Error)`; the outbound arm routes errors through the
  error channel by severity. Mutation evidence: removing any one delivery marker causes that form's
  compilation to fail, and `check` exits nonzero (`error [W1090]`); restoring it returns the healthy
  state to zero emission (342/342 corpus entries have zero differences). Locale texts already state
  “W-family code, emission level is error” in all six languages.
- **Gate hardening items (F1/F2, both landed):**
  - **F1/R2 anchor validation:** the gate now parses `file:line` anchors in **non-obligation
    registry reasons and red-list evidence**, validating that “the file is locatable (uniquely) +
    the line number is registered + the symbol immediately following the anchor really occurs in the
    anchored file”; an anchor pointing to a nonexistent symbol fails. It includes counterexample
    fixtures in `tests/baselines/obligations-gate/stale-anchor/` (one for a nonexistent symbol and
    one for an out-of-range line). Note: the red list is currently empty, so the criterion's actual
    landing points are the **non-obligation registry** and future evidence pointers (the same code
    path).
  - **F2/R3 reverse containment:** the gate outputs “`TypeCheckResult` field count − obligation
    count − non-obligation registry count = difference”; a nonzero difference fails. It includes the
    counterexample fixture `unregistered-field/` (a new struct field with no registration).
- **Informational item F3:** `SkipReason::UpstreamFailed` exemption is unreachable in real entry
  points (a unit whose typecheck failed does not retain `type_result`, so the obligation does not
  exist); the semantics of this tier are pinned by a synthetic `State` test, while real end-to-end
  coverage only includes `ConfigDisabled` (t3 T06).

**VIII. Closure of 4.3 secondary task (red list reduced to zero + terminal E-level obligation
diagnostic)**

**8.1 Three-round implementation timeline** (corresponding one by one to code file:line; this round
only records conclusions and does not change code)

| Round                  | Conclusion                                                                                                                                                                                | Code anchor                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 4.3.1 Ledger goes live | `State::assert_drained()` sole settlement point; 13-entry obligation inventory + delivery markers + three-tier settlement; audit surface `DriverOutcome.obligations`                      | Call site `src/driver/mod.rs:110`; settlement `src/driver/obligations.rs:577`; outbound emission `:654`; seven delivery markers `src/driver/arms.rs:554/:672/:726/:781/:842/:936/:1221`                                                                                                                                                                                                                                                                                       |
| 3.4.4 Cleanup          | `variant_ctor_calls` field deleted—the declared responsibility is equivalently fulfilled by in-place shape detection on the IR side                                                       | `src/middle/core/ir_gen.rs:7448` (`detect_variant_ctor_call`), `:7496` (call site)                                                                                                                                                                                                                                                                                                                                                                                            |
| 3.4.5 Cleanup          | `method_overload_ir_names` cross-stage mirror deleted (retain the in-phase candidate-name table + `overload_resolutions`)                                                                 | Decision consumption point `ir_gen.rs:380/:7632/:7705`; definition-side `method_def_ordinals` `:1828`                                                                                                                                                                                                                                                                                                                                                                         |
| 3.4.9 Cleanup          | `interface_impl_registry` reclassified as an **in-tree fact**: delete the “mirror for middle/LSP consumers” declaration, retain in-phase consumption; obligations 14 → 13, red list 1 → 0 | Declaration carrier `src/frontend/core/sema/types.rs:52` (field declaration line; its doc comment is at `:47-51` in the same file, rewritten per decision A); in-phase consumption `src/frontend/core/sema/operator_interfaces.rs:623`, seven sites in `src/frontend/core/sema/inference/expressions.rs` (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), `src/frontend/core/sema/checker.rs:214` (read-only accessor `:214-217`); registration `src/driver/obligations.rs:150` |
| 4.3.2 Level assignment | **Same-code elevation to E**: explicit `.severity(Severity::Error)`, code remains `W1090`; outbound routing through the error channel by severity (first failure takes priority)          | `src/driver/obligations.rs:450` (severity), `:676-699` (E-level branch); registration of code-family/level decoupling in `src/util/diagnostic/codes/w1xxx.rs:26-36`                                                                                                                                                                                                                                                                                                           |

**8.2 Closure conclusions**

- **The red list is reduced to zero:** the number of entries in `INVENTORY`
  (`src/driver/obligations.rs:201`) whose `red_list` is `Some` = **0**
  (`git grep -c 'red_list: Some' -- src/driver/obligations.rs` → 0). The **mechanism** is retained:
  `RedListEntry` (`:120`), `Obligation::red_list()`, the gate's criterion 4 staleness detection, and
  the `stale-red-list` fixture; the gate outputs “red list: 0 entries—cleared to zero.”
- **The terminal obligation-diagnostic level is E:** the **code number and W-family membership of
  `W1090` remain unchanged**, while the emission level is **error** (terminal state D5, user
  decision A on 2026-10-13). This **is a D-class breaking item under D59** (it changes externally
  observable behavior) and is registered in both section III of this document and the “Emission
  channel” section of RFC-013; **zero emission in the healthy state ⇒ no impact on existing corpora
  or user programs** (342/342 corpus entries with an empty difference, zero IR-snapshot drift; t11
  independently verified and t12's review both reconfirmed it).
- **Field census is closed:** the `TypeCheckResult` field set = obligation inventory ∪
  non-obligation registry (8 entries, `src/driver/obligations.rs:150`, each with a measured
  consumption-surface reason); gate F2 explicitly outputs the difference (currently
  `21 - 13 - 8 = 0`).
- **No unimplemented promises remain:** all hardening items registered in this section have
  **landed** (F1/F2/F4/F5; see sections V, VII, and VIII). The only two items not closed are the
  **known boundary** in 8.4 and t7 F5, which has been converted to an issue; neither is an
  unimplemented criterion of this mechanism.

**8.3 Disposition status found by each acceptance/review round** (explicitly identified)

| Source        | Finding                                                                                                                                                                                          | Status                                                                                                                                                                                                                                                                             |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| t3 F1 / t4 R2 | Red-list evidence is a plain-text pointer and becomes silently stale if the replacement consumer is removed                                                                                      | **Landed:** gate F1 anchor validation (file locatable + registered line + symbol anchor, `scripts/ci/check-obligations.py:251`); counterexample fixtures in `tests/baselines/obligations-gate/stale-anchor/`                                                                       |
| t3 F2 / t4 R3 | Gate criterion 1 lacks reverse containment; a newly added field silently passes when registration is forgotten                                                                                   | **Landed:** F2 explicitly outputs the difference (`:577`) + F4 definition-line reconciliation (`:455`) + F5 scope reconciliation; counterexample fixture `unregistered-field/`                                                                                                     |
| t4 R4         | The W-only versus E-level convention is unregistered                                                                                                                                             | **Landed:** sections III and VII of this document + RFC-013 “Emission channel” + W1090 help text and `error_output` samples in all six `locales/*.json` files                                                                                                                      |
| t7 F5         | Dead-code analysis miscounts references to overloaded methods (a legal overload is falsely reported as `W1005`)                                                                                  | **Converted to issue `#450`**, assigned to WBS **4.9 Correct Implementation of the Reference Pool** (registered in row 4.9 of `docs/src/dev/architecture/09-execution-wbs.md`); outside this secondary task                                                                        |
| t11 F7        | Under the gate's `--root` mode, F1 does not cover anchor promises in module-header prose comments                                                                                                | **Known boundary** (see 8.4)                                                                                                                                                                                                                                                       |
| t11 F8        | Verifier-tool self-record: mutation-driven runs once mistakenly wrote to the main repository (`git restore` immediately removed them, and the affected round's output was invalidated and rerun) | Informational (not a deliverable defect)                                                                                                                                                                                                                                           |
| t11 F9        | A main-repository intermediate state (unstaged files making this document's table header differ from `INVENTORY`) causes the gate to fail                                                        | Informational / resolved: the frozen commit is self-consistent and passes; “an intermediate state fails when committed directly” is precisely the intended behavior of F2/F4                                                                                                       |
| t12 F12-1     | This document gives the struct range as `16-73`, while the actual range is `16-76` (t9 added three comment lines without mechanical reconciliation)                                              | **Landed and mechanized:** the range was corrected to `16-76`, and gate **F5** was added (range anchor; an incorrect value fails); related figures were grep-aligned (`17 → 20 test cases`, `16 span-keyed fields` → 13)                                                           |
| t12 F12-2     | Settlement in the multi-file form once displaced the first failure (the type error in `zzz.yx` was overwritten by W1090)                                                                         | **Fixed** (the captain amended the commit message): the `failure.is_none()` guard at `src/driver/obligations.rs:686`; this regression is caught by the **existing pinned test case** `test_driver_run_multi_file_proof_error_yields_to_typecheck_error`, not by a newly added test |

**8.4 Known boundary (a registered item, not an unimplemented promise)**

- **F1's scan surface:** anchor validation covers only text in **registered entries**—non-obligation
  registry reasons (`NON_OBLIGATION_FIELDS`) and red-list evidence. **`file:line` promises in
  module-header prose comments are outside the scan surface** (no current registered entry is
  affected). If anchor promises are written in module headers in the future, either **manual review
  must assume responsibility**, or F1's scan surface must be expanded; one of the two is required,
  and the item must not be left unowned by default.
- **The gate's static boundary:** set-level validation of delivery markers is handled statically
  (criterion 3), while removal of an individual arm is covered by **runtime settlement**—static +
  runtime is the intended design form, not a gap (t11's M11A/M11B/M11C mutation verification works
  in both directions).

#### Landed form of cross-layer contract keys (`PlanId`)

The two span-keyed obligations (`release_plan` / `overload_resolutions`) have been changed to
**structural-identity keys** (`PlanId`) in accordance with RFC-039 **D20**. The implementation form,
criteria, classification basis, and known boundaries are recorded below; the definition lines are
still reconciled by gate **F4** (the line numbers in the table above are the current code facts).

**I. Implementation form (carrier choice A: `PlanId`)**

The key is a **structural identity** carried along with the AST node, rather than a positional
coincidence calculated independently on both sides: `PlanId` (`src/util/plan_id.rs`, a monotonically
increasing `u32`, unique within a compilation unit, with `UNPLANNED = u32::MAX` marking synthesized
nodes outside the parser) is issued by the **sole allocator**, `ParserState::alloc_plan_id`. There
are two carriers: `Stmt.plan_id` (statement identity → release-plan ownership and consumption) and
`Expr::Call.plan_id` (call-site identity → production and consumption of overload decisions);
`Expr::call` is the repository's sole call-expression constructor, and synthesized calls outside the
parser are always recorded as `UNPLANNED` (**not consumable**, see section II).

- `release_plan`: `drops` is a `HashMap<PlanId, Vec<String>>` (`layers/ownership.rs`), and its sole
  consumption entry point is `ReleasePlan::consume(stmt)`—**the read and the accounting occur in the
  same invocation**; `ir_gen.rs:360` reads it and `:3103` uses it (statement identity is provided by
  `walk_stmt`'s set/restore operations + the CFG-node→statement-identity table; a scope-exit Drop
  belongs to the last statement in that scope).
- `overload_resolutions`: `OverloadResolutions` (table + consumption ledger **in one object**),
  produced at `inference/expressions.rs:4550` (written by call-point `PlanId`; dispatch passes it
  through from destructuring `Expr::Call { plan_id }`), consumed at `ir_gen.rs:7697` (with binding)
  / `:7772` (without binding) through `OverloadResolutions::get` (a hit is accounted for).

**II. Consumption-required settlement (reuse the 4.3 ledger; do not create a second one):** the
consumption ledger has a **single implementation**, `ConsumptionLedger<K>`
(`src/util/consumption.rs`), with one instance held by each of the two tables; when
`generate_module_ir` returns successfully, the same point marks both ledgers as having “completed a
full run” (`ir_gen.rs:1095` release plan / `:1097` overload decisions); the three-state mapping is
unique (`consumption_state` in `src/driver/obligations.rs`), and the sole settlement point connects
one line for each of the two obligations—a nonempty difference produces an **E-level W1090**
(same-code elevation to E, per section III). The exemption criterion is attached to the **ledger's
own completion marker**, not to whether `unit.ir` exists, so the `check` form taking the IR product
does not constitute an exemption.

**III. D59 classification basis (class C, red before green):** before the change, the form
`Type.method(positional argument, name = value)` **silently produced the wrong answer** (measured:
`r: Int = t.pick(1, a = 2)` compiled cleanly and printed `1` rather than `20`—the selected candidate
was discarded, and resolution fell back to the last binding in definition order); after the change,
the same program produces a compile-time `error [W1090] ... produced key was not consumed`. The fix
chosen is **loud failure** rather than “put the resolved name into a call with named arguments”: the
latter would lose the named argument and merely replace one silent failure with another
(terminal-state semantics are described in [09](./09-execution-wbs.md) §3.14 / issue #452). In
addition, `Drop` instructions are a no-op in the interpreter
(`src/backends/interpreter/executor/ops/control.rs`; the wildcard arm only calls `advance()`), so
migrating release-plan keys does not change runtime behavior—the empty differential over 342 corpus
entries is empirical proof of this.

**IV. Criteria and evidence:** the D41-style criterion `test_release_plan_spans_consumed` (settled
by `PlanId`) and the newly added `test_overload_resolutions_consumed` (per corpus file,
lex→parse→typecheck→ir_gen; **the difference set must be empty + the evidence surface must have a
floor**: number of files that produced decisions `≥ 1`, number of genuinely consumed entries `≥ 2`,
with no whitelist) were added. The nine pinned decision forms are covered in
`src/frontend/core/sema/tests/overload_resolutions.rs` (expected return / positional argument /
in-type-body binding / `?` operand / purely named / positional + named / ambiguous / variant
construction / unallocated identity). Mutation-driven verification: shifting a consumption key by
one position ⇒ the criterion fails + a real program produces `error [W1090]` + the corpus gate
differs; restoring it returns the criterion to green. Gate values: `check-obligations.py` PASS,
differential over 342 corpus entries empty, `cargo test --lib` 2712 passed / 0 failed (zero
IR-snapshot drift).

**V. Known boundary (a registered item, not an unimplemented promise):** the **unbound consumption
point** at `ir_gen.rs:7766-7790` is currently **unreachable** under the current corpus and test
surface (method declarations uniformly go through `register_type_bindings` to the bound consumption
point), so the keying correctness of this branch **cannot be falsified in a red state**; the reason
for retaining it is that it is the symmetric branch of the bound path, and deleting it would rewrite
the “method call without `type_bindings`” form into a silent one. This is registered through
independent verification (t5 F-1) and review (t6 F2); **no new task is opened**.

### 3. Unified Driver: a single `dispatch`

```rust
// src/driver/program.rs
pub enum ProgramKind {
    SingleFile,        // Pipeline::run / run_file / build_bytecode
    MultiFile,         // compile_project
    Check,             // check_project / check_files_with_diagnostics
    Lsp,               // analyze_source_in_project (LSP within a project; results filtered to the target file)
    Embedded,          // compile_embedded_module (embedded std)
    WasmPlayground,    // compile_playground in wasm/src/lib.rs — the fourth caller on the single-file path
}

pub enum Aggregation { FailFast, CollectAll }

pub struct Program {
    pub kind: ProgramKind,
    pub units: Vec<Unit>,
    /// May only be one of the six predefined combinations from `ProgramKind::stages()`
    pub stages: &'static [Stage],
    pub aggregation: Aggregation,
    pub config: CompileConfig,
}
```

**`stages()` may only be one of the six predefined combinations above** (one per `ProgramKind`);
callers cannot freely pass an array. This is the key constraint that prevents the `Program`
abstraction from degenerating into a “free-form parameter that can accept anything,” and is asserted
by `test_program_stage_coverage`.

```rust
// src/driver/mod.rs
pub struct Driver { config: CompileConfig }

impl Driver {
    pub fn run(&mut self, program: Program) -> Result<CompilationResult, DriverError> {
        let mut state = State::new(program);
        for stage in program.stages() {
            // Topology determines whether to skip; not the stage's return value
            if !state.deps_satisfied(stage) {
                state.record_skipped(stage);   // Must produce a diagnostic; see below
                continue;
            }
            match stage {                            // Exhaustive match
                Stage::VendorConsistency => { self.vendor_consistency(&mut state)? }
                Stage::Discovery         => { self.discovery(&mut state)? }
                // … all 12 arms; not one may be missing
            }
            if state.should_abort() { break }
        }
        state.obligations.assert_drained();           // Sole settlement point
        Ok(state.into_result())
    }
}
```

#### Landed form of the `Driver` (equivalent to the sketch, with fields relocated)

The field and channel placements relative to the sketch are semantically equivalent:

1. §4's three-state `StageOutcome` is not returned by the stage arms. It is expressed through
   `State` failure flags + `Aggregation` gating (Continue / Warn / Abort semantics are unchanged,
   eliminating per-arm boilerplate returns).
2. `Driver` has no `config` field—the sole source of configuration is `Program.config` (§5, “Avoid
   mutable global state in Driver” covers the sketch's field).
3. `Skipped` diagnostics are, in 4.1.3, recorded only in the internal `DriverOutcome.skipped` ledger
   and are not emitted externally—the zero-diff criterion of S2, “intentionally fix no bugs,”
   requires this; external emission comes with the 4.3 obligation ledger.
4. The visibility of the `proof_execution` module is relaxed to `pub(crate)`: the driver arm is the
   sole new caller (L1→L2 is an allowed direction); the existing orchestrator call sites will be
   repositioned after their migration in 4.2.
5. In the multi-file form, ProofExecution is an independent stage and runs **after all**
   typechecking (A1, user decision on 2026-10-09): `compile_project` originally interleaved proof
   execution within the per-file typecheck loop (file N's proof ran before file N+1's typecheck). A
   single failure is byte-for-byte identical; in the multiple-failure scenario “file 1 proof
   failure + file 2 typecheck failure,” the first reported error changes from the proof error to the
   typecheck error (pinned by a test).
6. `DriverOutcome` carries products through channels determined by ProgramKind: `result` (pipeline
   contract) / `module` + `failure` (orchestrator contract, 4.2.1)—the external error contracts of
   the entry points (`PipelineError` / `OrchestratorError`) are not part of the type surface that
   the Driver can unify.
7. The Check channel has landed (4.2.2): `DriverOutcome.check_diagnostics` carries per-file
   diagnostics (every discovered file has an entry; clean files have an empty Vec—the existing
   `check_project` contract). Discovery's product is expanded into a three-part tuple—file set +
   `used_by` edge set + shadowing events—stored in State (the MultiFile form has no downstream
   consumer, so it is recorded but not emitted externally). The Check path parses each file once
   rather than twice, following the C3 topology.
8. The Lsp form has landed (4.2.3, per-source routing decision, user ruling on 2026-10-09): parse
   failure for a file on disk uses Check's plan B (collect + exit the compilation unit—both sides
   degrade consistently); parse failure in an edited buffer retains a partial AST and continues to
   typecheck (the editor philosophy—an intermediate state while typing should not make semantic
   functionality disappear). The Discovery arm lets Lsp override stale on-disk content with buffer
   source. Typecheck in Lsp checks only the target file (other units exist solely to populate the
   registry with signatures). The within-file diagnostic-order normalization principle extends to
   LSP (typecheck diagnostics → W-code warnings → proof errors). The old behavior in which LSP
   hard-aborted on an unrelated disk file's parse error and the handler silently fell back to the
   single-file path is fixed by this step.
9. The Embedded form has landed (4.2.4): `Program` gains a `shared_registry` field—the embedded std
   module is a child compilation, and the registry is an **input**, not a product (`EMBEDDED_STAGES`
   has no Registry stage). #94's SymbolTable-sharing contract is thereby made explicit in the
   program declaration rather than depending on “the caller remembers to pass the same registry.”
   The error-path text is normalized from `<std.test> (embedded std)` to the unit virtual path
   `<std/test>` (compiler-internal error surface only; no test pins it). At this point, all four
   orchestrator entry points have migrated to the Driver.
10. Standalone Check is unified (4.2.5, decision A + IR-stage decision, 2026-10-09): the Check form
    faithfully carries single-file semantics for programs without a project root—the warning surface
    covers only the entry file (adjacent files receive only errors, preferring omission over false
    positives); relative `use` is resolved relative to the importer's directory (aligned with
    rustc's single-file `mod` behavior). The CHECK stage table gains GlobalSlotAlloc + IrGeneration:
    the old standalone path (the full pipeline) already ran IR generation, and errors such as
    E3019/E1014/E1015 are produced only by ir_gen (verified by the runner gate). IrGeneration in the
    Check form checks without consuming the IR; the Script/Bin distinction is expressed by
    `module_key` being None/Some (the existing E3023 switch, ir_gen.rs:1660). Monomorphization is
    not included in CHECK (it only produces resource-limit/internal errors and has zero corpus
    dependency). **〔Withdrawn on 2026-10-10 after empirical verification in 3.4.8〕**—“zero corpus
    dependency” was actually an evidence blind spot caused by the corpus having no
    pathological-recursion fixture; E3005 is the only compile-time defense for this class of
    program. See note 14. Incidental fix for a latent defect: the Registry arm's repeated harvesting
    of registrations for embedded std units can displace the native half already merged by
    `with_std()` (causing false E1043 reports)—embedded units now skip duplicate registration.
11. The LSP single-file fallback is unified (4.2.6): the manual lex→parse→check_module_collect_all
    sequence in `run_diagnostics` is removed and replaced with
    `Program { kind: SingleFile, aggregation: CollectAll }`—LSP and CLI use the same Driver. In the
    SingleFile+CollectAll form: Parsing collects all parse errors and retains a partial AST to
    continue typechecking (the editor philosophy from the 4.2.3 decision extends here; the stage is
    not marked failed, because otherwise topological skipping would prevent typecheck from ever
    running); Typecheck dispatches the `check_module_collect_all` free function. The LSP single-file
    path now covers proof (E4018), W-code warnings (W1001–W1005, pinned by tests), and IR-level
    errors; lexical failure now reports a genuine diagnostic (the old synthesized “E0001 lexical
    error” text disappears with the sequence—the genuine diagnostic has an exact span and no
    information is lost).
12. `check_module` / `check_module_collect_all` were verified line by line (4.2.7, mandatory C5
    item): the two entry points had already converged—`mod.rs` uses the single boolean
    `check_module_inner(ast, env, collect_all)`, and the checker layer uses
    `check_module_impl(module, collect_all)`; the only divergence is
    `init_body_checker(collect_all)` → `set_collect_all_errors`. Pass 3 and drain both modes run,
    and the difference is carried by whether `collected_errors` is empty; there are five collection
    points in `statements.rs` (function body/use/for/block/while). Verification also exposed and
    fixed a duplicate-diagnostic defect: collection points placed the first error in both
    `collected_errors` and the `Err` return channel, and pass 3's `add_error` for `Err` produced two
    copies of the same code/span/message (up to ×3 when nested); two independent mechanisms were
    also found: duplicate annotation validation of formal parameters and the whole annotation
    (E1003/E1103), and duplicate emission from the ownership layer at the same point (E2014/E2018).
    The fix is at the module-result boundary: deduplicate by `(code, span, message)`—diagnostics are
    positional facts, and duplicates carry no information. Sixty-three corpus entries lost duplicate
    copies, with zero drift in run lists and exit codes (the “duplicates” in `borrow_conflict_err`
    are an artifact of the baseline triple format not containing a column number—the two E2018
    diagnostics are legitimate diagnostics at different columns).
13. The wasm playground has landed (4.2.8): `run_code`/`test_compile` construct
    `Program { kind: WasmPlayground }` + Driver through `compile_playground`—the `Compiler` wrapper
    layer no longer participates. Error text is byte-for-byte aligned with the old `CompileError`
    Display prefix (`Parse error:`/`Type error:`/`Internal error:`), producing zero visible
    difference in the playground UI. WasmPlayground and SingleFile share SINGLE_FILE_STAGES +
    FailFast (the 4.1 declaration, with a real production starting in this step).
14. Multi-file monomorphization and the CHECK stage table were corrected (3.4.8, user decision on
    2026-10-10, **partially withdrawing note 10's mono exclusion**). Measurement disproved the claim
    that “mono only produces resource-limit noise”: with no mono in the multi-file path, a
    pathological generic recursion (`f(x)=f([x])`) overflowed the compiler process stack
    (0xc00000fd—the interpreter recurses in Rust, with no graceful runtime error). The mono depth
    gate is the only compile-time defense; standalone check used the full pipeline before 4.2.5 and
    therefore already had mono, so the exclusion decision caused a silent coverage regression (“zero
    corpus dependency” only proves that the corpus has no pathological fixture). The “type-erasure
    fallback” assumption was invalidated by the RFC-033 reflection decision—`^^List(Int)` requires a
    genuine instantiated identity, and monomorphization is the foundation of reflection rather than
    an optional optimization. Four design points: ① typecheck produces an instantiation_request for
    qualified calls (`lib.f(x)`, FieldAccess form), with `generic_id` using the qualified name, in
    the same namespace as merged IR (currently only bare Var is recognized, expressions.rs:2455); ②
    the `Stage::ALL` topology is changed to place Linking before Monomorphization, and MULTI_FILE
    gains Monomorphization at the end of its stage table—it consumes merged_ir and aggregates
    requests from all units (qualifying the deferred bucket's `containing_fn`), so mono is promoted
    from a per-module pass to a whole-program pass; the single-file stage table remains unchanged
    (no Linking, so the subsequence property is preserved and IR snapshots do not drift); ③ CHECK
    gains Linking (pure merging—the E3020 entry validation remains in RoleClassification to avoid
    duplicate reporting) and Monomorphization (pure checking without consumption, like IrGeneration
    in the Check form); ④ resource protection covers cross-unit mutual recursion through the
    whole-program BFS. The Monomorphizer itself is unchanged (its contract for consuming ModuleIR +
    the request set exactly matches the merged-IR form).
15. 3.4.8 R1 (①) landed (2026-10-10, a9438007). Per the #14 design, qualified-call instantiation
    collection was implemented: `ExpressionInferrer` receives a module-qualified key table (the
    `use` three-arm registration—ordinary / alias / per-item alias and only for SubModule-class
    exports), and `callee_generic_name` uses unified qualified-name concatenation to produce a name
    with the same origin as merged IR (the concatenation implementation is in
    `frontend::module::symbol`); the qualified-call first path tightens the arity criterion (when
    the parameter table cannot be resolved, it falls back to the second path and uses the signature
    to obtain actual arguments, preventing false E3018 reports caused by same-named functions in
    different modules). During implementation, three asymmetric defects on the mono side were
    empirically exposed and fixed in the same round: (1) The deletion key (the set of generic names)
    and the rewriting key (`containing_fn` + name + span triple) had different granularity—a site
    whose actual arguments could not be resolved degraded into a symbolic request in the deferred
    bucket; if the containing function was non-generic, the bucket was never drained, yet the
    original item had already been deleted by name → dangling call (runtime E6006 demonstrated by
    `list_ops.yx:53`); the fix adds the restoration gate
    `restore_generics_with_uncovered_call_sites`, with `build_call_site_map` as the sole source of
    truth for coverage, retaining the original item for uncovered sites. (2) `HashSet` iteration
    order in the restoration section made function-table order nondeterministic (t2 review F1) →
    switched to `Vec` and sorted by name, making the product byte-for-byte reproducible. (3) The
    TailCall / MakeClosure forms, which are not rewritten, still looked up mapping keys as before
    (despite the comment claiming conservative behavior) → introduced the single-point decision
    `call_form_is_rewritten`; non-rewritten forms are always counted as uncovered. Each of the three
    has a pinned test (with red-state measurements before the fix demonstrating discriminating
    power). The corpus differential baseline was regenerated in the same commit with exactly one
    line changed (a `(int64)` added to a `remove_at` frame). **Commit-strategy note:** when
    typecheck collection and the mono fix were split into two commits, the staging tree containing
    only the former triggered a `stdlib_docs` failure on an existing HEAD defect
    (`list.is_empty([])`, the same E6006 family)—the two halves are each other's green-light
    prerequisite, so they were committed atomically.
16. Five decisions registered on 2026-10-10 (after R1 closure): (1) **D2 decision A**—user-module
    exports carry `generic_fn_type_params_snapshot()` through `Export.type_params`, isomorphic to
    the std path (`yx_sources.rs:62/108`): the declared name becomes the authoritative source for
    qualified-call monomorphization, and signature inference is demoted to a fallback (folded into
    the R2 scope). (2) **HKT is live on the declaration side but broken on the call side**
    (inferring type arguments produces E1002 / explicitly supplying type arguments produces E1010)
    is registered as WBS 3.5 (three third-level tasks). (3) **The deferred bucket never drains in a
    non-generic container** is folded into the acceptance subitems of 3.4.8 ②: the bucket must drain
    or fail loudly; it must not silently fail to specialize. (4) **Calling a closure variable by
    name causes runtime E6006** is registered as WBS 3.6; the semantics are (i) support indirect
    calls / (ii) reject at compile time, and **(i) has been decided**: indirect-call support already
    exists (the `CallDyn` mechanism at `ir_gen.rs:7945`, the closure-expression path); what is
    broken is that a `Var` callee is degraded to a name-based `Call`, even though typecheck already
    accepts the program. (5) **Trade-off criteria are fixed**—a rejection rationale may be based
    only on correctness and readability; “large change surface / introduces a new mechanism / high
    cost” do not constitute rejection rationales, and are recorded in the second part of
    `coding-rules.md` and the HOWTO self-check table; trade-offs requiring a user decision must
    present all four items in accordance with `AGENTS.md` “When requesting a user decision
    (mandatory)” (situation + evidence / pros and cons of each option / explicit recommendation +
    cost / explicit identification of breaking changes).
17. 3.4.8 ② landed and the F1 root cause was identified (2026-10-11, 375789d2 + d922a551). ②
    followed the #14 design: `Stage::ALL` was changed to put Linking before Monomorphization, and
    the MULTI_FILE table gained mono at the end. The Linking arm **aggregates whole-program requests
    before taking each unit's IR** and qualifies `containing_fn` (otherwise deferred-bucket keys and
    merged IR would not have the same origin, and the bucket would never drain). **① Closure (D2
    decision A):** user-module exports carry a declaration-time type-parameter snapshot through
    `Export::type_params`, isomorphic to the std path (`yx_sources.rs:62/108`). **Existing defects
    exposed and fixed during the process:** (a) **F1**—`qualify_names` rewrote only function bodies;
    `ir.init` was never visited, so under multi-file compilation function definitions were qualified
    while module-level calls remained bare names → runtime E6006 (**reproduces with non-generic
    code**, unrelated to generics); the fix makes init reuse the same `rename`/`aliases` and the
    same `rewrite_call_names`. (b) The mono side's “whole-program unique suffix” heuristic and
    silent `continue` on a miss → deleted the heuristic and changed a miss to a **loud E3018**
    (silent ambiguity-based mismatching is worse than failing to resolve). **Independent
    verification caught and fixed a regression:** t6 found that after `use lib.{pick}`, a bare-name
    call was falsely rejected with E3018 (the IR instruction name is the alias-qualified name, while
    the request name is bare; the aggregation side qualified only by unit key) → fixed by having the
    aggregation side **directly invoke ir_gen's** `import_aliases_from` and `resolve_call_target`
    (extracted as a public single point, with one producer and one consumer), and by adding a matrix
    of pinned tests covering both named-import forms. **Record:** the blank `DefId` in the init
    section was empirically classified as a “consistency blank” rather than a live defect (codegen's
    name fallback can resolve it, and all four kinds of init call were measured to execute
    successfully); it is registered under WBS 3.7.4 to close the “function bodies use def, init
    relies on names” convention divergence.
18. The init-section DefId convention divergence was closed (3.7.4, 2026-10-11, 38bd4b9e):
    `assign_defs` was extracted into the single point `resolve_static_targets` (Call/TailCall string
    operands + MakeClosure), and function bodies and `ir.init` now share both the implementation and
    the `resolve` closure; regenerating 208 IR snapshots changed only 309 `(def=_)`→`(def=dN)` pairs
    (other-lines 0; zero residual `(def=_)` in the init sections across the tree). Under both
    codegen's DefId primary path and name fallback, translation results and execution values agree
    item by item (all four kinds of init call were measured); the corpus baseline has zero drift;
    the probe flips and strengthens under the new convention (identity + exact index + execution
    value, with init fallback coverage causing red). **Erratum (2026-10-11):** the commit numbers
    above were rewritten by `git pull --rebase`—the original `b554497b/e60dcc87/b7ac7396` correspond
    respectively to post-rebase `375789d2/d922a551/38bd4b9e`; the pushed dev history uses the new
    numbers (the old numbers were local temporary numbers and never entered the remote history).
19. 3.4.8 ③④ landed and were verified (2026-10-11, 8ecf56f93). (③④'s design basis is #14; ②'s
    implementation is #17, and this entry closes it.) **Implementation:** the tail of `CHECK_STAGES`
    = `…IrGeneration → Linking → Monomorphization`; Linking in Check only performs pure merging
    (aggregating requests + `link_module_irs`), and the entire entry-validation block remains in
    `RoleClassification`; after `ir_generation_check` generates the IR, `us.ir` is retained (in
    memory only); mono failure enters the collection channel in Check and remains `fail_with` in
    MultiFile; `into_outcome` calls `take_check_diagnostics` before checking for failure (structural
    failures no longer clear already-collected diagnostics). **Verification:** four rounds of
    independent verification (t3/t4/t10 + a t5 cross-form matrix) and one review (t6) all passed;
    the corpus differential was 340/340 line-for-line IDENTICAL, IR snapshots did not drift, and the
    test count rose from 2643 to 2656. **Existing gaps exposed and fixed in the same round:** F1
    (the request names and IR definition keys in rootless multi-file check did not have the same
    origin → silent failure to specialize; see the implementation note in WBS row 3.4.8)—the fix is
    for the aggregation side to perform an exact reverse lookup using the actual definition key (the
    first implementation used `flat_defs`; **same-day erratum**: this bridge was removed in the
    regression fix, with the root cause instead resolved by decoupling the dual use of `module_key`
    (`script_mode`), so that all three use the same origin, `{unit key}.{name}`. The regression's
    location and fix (the CI documentation-example gate had 10 failures across 258 blocks → 0
    failures) are described in the implementation note in WBS row 3.4.8. **Record (existing, not a
    regression from this round):** E3005's help text does not match the resource-protection
    semantics; the span label for multi-file E3005 is misplaced (reproducible with the HEAD binary);
    the position of type parameters on the request-collection surface depends on the same surface
    and is assigned to 3.5.
20. 3.9.1 / 3.10.1 / 3.11.1 landed and the diagnostic surface was closed (2026-10-12, 809b9b936 +
    8605a081b + two subsequent commits). **3.9.1 (execution-layer guard is reachable):** interpreted
    calls were changed to **explicit stack-driven
    execution**—`CallStatic`/`CallVirt`/`CallDyn`/`Spawn`/`SpawnFromList` push frames and then
    return control to the outer `step_one`; frames carry `ReturnTarget{Host|CallerSlot|Discard}`,
    and return writes the value back to the caller's slot. Multiple call instructions in one frame
    continue through `pending_calls`. Baseline measurement showed that each interpreted-call layer
    consumed **2544 B** of native stack, with the crash threshold at `count_down(394)` (Windows main
    thread, 1 MiB); after the fix, 20,000 recursive layers run successfully on a 512 KiB-stack
    thread (approximately 0 bytes per layer). The guard (`push_frame`) is therefore reachable from
    every entry point and at every `max_stack_depth` setting; `ExecutorError::StackOverflow` now
    carries the real limit (formerly `util/diagnostic/mod.rs` always passed 0). **The original
    3.11.2 (truncating deep-stack backtraces) was merged into this task by user decision** (same
    location in the same file, which cannot be split): the backtrace now shows the first 16 frames +
    an omitted count + the last 8 frames; shallow-stack traces remain unchanged frame by frame.
    **3.10.1 (no compile-time guard for native recursion, #447):** locate first, then change—the
    crash point was recursive `MonoType::type_name` (**328 B/layer**, determined using an SP probe
    and a per-operation critical point); the same path also has a derived `Clone` (~400 B/layer), a
    deep copy in `substitute`, `type_name_hash` (164 B/layer), and `collect_generic_type_refs`.
    After all four were changed to worklists and the full-request deep copy per layer was removed,
    pathological generic recursion at `mono.max_depth=5000` produces **E3005 (with the real limit)**
    and no longer overflows the stack. **3.11.1 (task-boundary error-code fidelity, #448):** the
    task-result error side was changed from a value to a **structured form**
    (`TaskResult = Result<SyncValue, TaskFailure>`, `TaskOutcome::Err(TaskFailure)`), with values
    restored across the boundary as `ExecutorError`; task-internal E6001/E6003/E6004/E6008 have
    byte-for-byte identical messages in Standard and Embedded modes. Two **pub API payload-shape
    changes** are marked `BREAKING CHANGE` in the commit. **Commit-strategy note:** 3.9.1 and 3.11.1
    are **indivisible at file granularity**—`interpreter/executor/executor.rs` simultaneously hosts
    the trampoline and the error-channel producer/consumer points, while `TaskFailure` is defined in
    `runtime/engine.rs`; staging only a subset cannot compile (the pre-commit staged-subset build
    rejected it twice), so both were committed atomically under the same convention as #15. **Known
    boundaries and follow-ups:** the derived Drop implementation (~75 B/layer) means
    `mono.max_depth ≳ 13000` may still crash; the E4012 (constant-evaluation) gate is carried by
    native recursion (approximately 3,696 B/layer, default 256 layers ≈ 924 KiB) and currently has
    zero call sites and is unreachable in production; future wiring must close this family.
    Standard-mode task interpretation inherits the parent executor's `ExecutorConfig`, so its E6004
    limit has the same origin as the host configuration (WBS 3.12, landed on 2026-12-03; 1024 under
    the default configuration); the test-runtime budget is tracked separately by issue #449 (the
    pathological fixture takes 76 s, clippy builds both targets, and commits run the full suite) and
    is outside this RFC's construction scope. **Corpus directory stratification (same round,
    8605a081b):** `02-type-system` (78) and `06-compile-errors` (134), totaling 212 fixtures, were
    moved into 23 category-specific subdirectories, and 88 IR snapshots were relocated to mirror
    those paths; the corpus baseline was regenerated in the same commit (342 lines, independently
    recomputed and compared line by line: only the `file` field and two new changes), and 41
    snapshots were regenerated because their file-header paths became longer; line-by-line
    verification showed **only span-offset changes** (zero differences after offset normalization).
21. The LSP semantic-data pipeline was unified (4.6.1, 2026-10-16). Diagnostics and semantic data
    are produced by the **same compilation**, and cross-file references within a project carry
    `resolves_to` pointing to the real definition. The old form triggered **two** compilation passes
    through didOpen/didChange: diagnostics used the unified Driver pipeline, while semantic data
    used a manual lex→parse→single-file typecheck in server.rs (no module registry, project-level
    `use` resolution failed, no reference events were produced, and cross-file
    navigation/rename/reference lookup silently returned nothing—the silent failure registered as
    D55 was closed by this task). **Implementation:** (1) `Export` carries `definition_span`
    (harvested by `extract_module_info` from AST identifier nodes, with the same origin and value as
    the checker's definition event `def_span`; native std is always None), and `ModuleInfo` carries
    `definition_file` (filled by the Registry arm from `DiscoveredFile`); (2) when the checker
    drains reference events, it redirects the cross-file import item's `resolves_to` from the `use`
    line to the true location in the definition file through `import_def_locations` (std imports
    have no registration and remain on the `use` line); (3) the checker's module identity changed
    from the unified `"<module>"` to the unit file path (that value is consumed only by the
    semantic-data plane and has zero diagnostic consumers—confirmed by all four `env.module_name`
    consumers); (4) `DriverOutcome` gains a `semantic_db` channel—the CollectAll form merges into it
    (the Lsp target file regardless of diagnostic success + the SingleFile fallback), and the Lsp
    arm's tail injects top-level definition surfaces for non-target files from the registry
    (`external_definitions`, enabling navigation into files that have not been opened;
    type/submodule exports are not injected—type registration on the typecheck side produces no
    definition events, so both sides consistently retain the same gap); (5) orchestrator gains
    `analyze_source_in_project` (`analyze_source_in_project` delegates and takes only the diagnostic
    half); (6) the single-compilation entry point `analysis.rs` on the LSP side replaces the manual
    pipeline (`update_semantic_db` is deleted from server.rs), and World keys are unified as
    normalized file URIs (`uri.rs`: `path_to_uri(uri_to_path(u))` is an idempotent normalization,
    with drive-letter case and `%XX` encoding differences normalized to the same key). **Incidental
    fix (D59 routing class B—the old behavior silently did nothing and did not change the externally
    visible behavior of any previously successful program):** cross-file navigation/rename/reference
    lookup for files within a project changed from silently returning nothing to hitting the real
    definition; on lexical errors, the old manual pipeline's removal of semantic information is
    replaced with retaining a partial AST for coloring (an extension of the 4.2.6 editor
    philosophy); when the target file has type errors, semantic data is no longer discarded along
    with `type_result` (coloring/navigation no longer disappears while typing). **Pinned tests:**
    six Driver-level cases (target-file path key / cross-file `resolves_to` +
    external-definition-surface round trip / std-import fallback to the `use` line / retention for
    an erroneous file / single-file fallback path key + error retention), and one LSP end-to-end
    case (red before green empirically—before the fix, navigation returned None), plus four
    URI-normalization cases.

**How to transform each of the ten entry points (specified function by function):**

| Entry point                                                               | After transformation                                                                                                                           |
| ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `Pipeline::run` (`pipeline.rs:154-173`)                                   | Only constructs `Program { kind: SingleFile }` and calls `Driver::run` (landed)                                                                |
| `Compiler::compile` (`compiler.rs:95`)                                    | Unchanged (already a stateless wrapper)                                                                                                        |
| `compile_project` (`orchestrator.rs:131-167`)                             | Only constructs `Program { kind: MultiFile, aggregation: FailFast }` and calls the Driver (landed)                                             |
| `check_project` (`orchestrator.rs:188-213`)                               | Only constructs `Program { kind: Check, aggregation: CollectAll }` and calls the Driver (landed)                                               |
| `analyze_source_in_project` (`orchestrator.rs:239-276`)                   | Only constructs `Program { kind: Lsp }` and calls the Driver; filters results to the target file (landed)                                      |
| `compile_embedded_module` (`orchestrator.rs:999-1034`)                    | Only constructs `Program { kind: Embedded, units: [embedded] }` and calls the Driver (landed)                                                  |
| `lib::run_file`                                                           | Unchanged (delegates to `run_project` or `SingleFile`)                                                                                         |
| `lib::run_project`                                                        | Unchanged (delegates to the Driver)                                                                                                            |
| Project branch of `lsp::handlers::diagnostics` (from `diagnostics.rs:11`) | Within a project, uses `analyze_source_in_project` (`Program { kind: Lsp }`); see the same file for the single-file branch (landed)            |
| `check_files_with_diagnostics` (`diagnostic/mod.rs:795-855`)              | The `standalone` branch is grouped by project root and uniformly uses `Program { kind: Check }`; `check_single_file` has been deleted (landed) |

**`check_project` and `compile_project` have approximately 40% overlap / 60% divergence.** What they
share includes vendor-consistency verification, file discovery, `build_registry_from` (deleted on
2026-10-26 during zero-caller cleanup; retained here as historical narrative),
`all_method_bindings`, the parsing loop, per-file checker assembly, and result handling. What
differs comprises items 2/3/4/5/7/8/9/10/11 in the 11-item table above. **This shared 40% skeleton
is precisely the `Driver`'s value range**—the divergent 60% consists entirely of “a different set of
stages” or “a different aggregation mode,” which is exactly what the two `Program` fields can fully
express.

### 4. Failure semantics: `Continue` / `Abort` / `Warn`

```rust
pub enum StageOutcome {
    Continue,  // Stage succeeded; continue
    Abort,     // Stage failed; terminate this compilation
    Warn,      // Stage had a non-blocking issue; continue
}
```

**Key design decision: “an upstream failure causes this stage to be skipped” is not a stage return
value.**

The reason is that skipping is determined by **topology**, not by the stage itself. If each stage
returned `Skipped` itself, the information about “why did I not run?” would be distributed across
the 12 stages and could not be centrally audited. Instead, `dispatch` determines it at the beginning
of the loop according to dependencies:

```rust
if !state.deps_satisfied(stage) {
    state.record_skipped(stage);
    continue;
}
```

**`Skipped` must produce a diagnostic.** This rule directly addresses the gap targeted by this
document: the current `if !proof_calls.is_empty()` at `pipeline.rs:187` is a silent “skip”—it
produces no diagnostic, merely because the obligation happens to be empty. Once this rule is
established, every instance of “Y did not run because X was not done” must be explainable.

The diagnostic text must distinguish three skip reasons:

| Reason                                                     | Text direction                                                                                                                        |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| Caused by an upstream `Abort`                              | “Stage Y did not run because upstream stage X failed”                                                                                 |
| Caused by an empty prerequisite obligation                 | “Stage Y did not run because there were no pending obligations (normal)”—**severity = Info; does not count toward the warning count** |
| Conditions not met, such as `config.mono.enabled == false` | “Stage Y did not run because it was not enabled by configuration”                                                                     |

The second category is critical: it distinguishes “normal skip” from “abnormal skip” in the
diagnostic stream without polluting `yaoxiang check`'s `warning_count` (the non-blocking contract
depends on that count at `diagnostic/mod.rs:637-641`).

### 5. Diagnostic aggregation modes: `FailFast` vs `CollectAll`

```rust
pub enum Aggregation {
    FailFast,    // Abort on the first error (compile paths)
    CollectAll,  // Collect all diagnostics (check / LSP paths)
}
```

| Mode         | Users                                                                                                                                                                             | Current equivalent |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `FailFast`   | `compile_project` (`orchestrator.rs:125-137`, returns `OrchestratorError::TypeCheck` on the first error), `Pipeline::run` (`pipeline.rs:150/162/174/193`, four early returns)     | Existing           |
| `CollectAll` | `check_project` (`orchestrator.rs:188-213`, via `Program { kind: Check }`), `analyze_source_in_project` (`239-276`), `lsp::handlers::diagnostics`, `check_files_with_diagnostics` | Existing           |

**`Aggregation` must be a field of `Program`, not a global Driver setting**—LSP serves both project
files and single files within the same process, while the CLI's `run` and `check` are separate
invocations. Placing it on Program avoids giving the Driver mutable global state.

**Note the semantic difference between the current two typecheck branches:** `check_module`
(`orchestrator.rs:124`) and `check_module_collect_all` (`493`) differ not merely in “whether to
return early.” They are two different checker entry points. After unification, the same
implementation should be driven by the `Aggregation` parameter rather than retaining two functions
(**this is an additional item requiring verification, as noted under “Known Limitations and
Risks”**).

---

## Detailed Design

### Type-System Impact

| Change                                      | Type-layer impact                                                                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New `driver/` module                        | **None.** It introduces no new type representation and does not touch `MonoType` / `PolyType` / `ir::Type`                                                 |
| `TypeCheckResult` → `Obligations` migration | **Field types do not change**; only ownership changes. `release_plan` remains `ownership::ReleasePlan`, and `proof_calls` remains `Vec<ProofFunctionCall>` |
| `Stage` / `Program` / `Obligations`         | **Entirely new types**, unrelated to the language's type system                                                                                            |

**This document does not introduce a fourth type representation.** Convergence of the three parallel
type representations (`ast::Type` / `MonoType` / `ir::Type`) is in the scope of
`03-type-unification.md` (RFC-039 routing table C).

**Ownership and stratification of obligation types:** what moves into the ledger is **settlement
responsibility**, not ownership of the types. `ReleasePlan` remains defined in
`layers/ownership.rs`, `ProofFunctionCall` remains in `proof/`, and the other field types remain in
their original locations; `driver/obligations.rs` holds only the aggregate container and
`assert_drained()`. L3 consumers, such as `ir_gen` reading `release_plan`, continue to receive the
concrete field types through parameters and **must not `use crate::driver`**—consistent with the
no-reverse-dependency red line for the driver described below.

**Dependency direction** (RFC-039's four-layer model): `driver` (L1) depends on the interfaces of
`frontend` (L2) / `middle` (L3) / `backends` (L4); **L2/L3/L4 must not depend on `crate::driver` in
reverse**. The presence of `Driver` in a `TypeChecker` import is considered a violation and is
intercepted by RFC-039's proposed `scripts/ci/check-module-boundary.py`.

### Runtime Behavior

| Scenario                            | Before                                   | After                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ----------------------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yaoxiang run app.yx` (single-file) | 5 stages                                 | The same 5 stages + `assert_drained()` settlement (**4.10.3 revision, 2026-10-15**: CLI `run` no longer uses this pipeline for standalone input—it now uniformly uses `compile_project` with the MULTI_FILE stage table, and Script semantics are driven by the rootless configuration. This row now describes only the `lib::run_file` / `Compiler::compile` library paths)                                                                                                                                                       |
| `yaoxiang run` (multi-file)         | No proof_execution, no W1001/W1002/W1003 | proof_execution was already connected as a P3 stopgap; **the dead-code-family warnings and W1003 / W1004 / W1005 / W1006 now enter the MultiFile `run` path through the same criterion**—the W-code set of multi-file `run` is normalized with single-file `check` (the `dead_code_analysis` arm dispatches by “non-pipeline channel”; Check / Lsp / MultiFile share the same implementation, with no second criterion; the FailFast branch of `typecheck_orchestrated` temporarily stores `result.warnings` for this arm to emit) |
| `yaoxiang check` (multi-file)       | No proof_execution                       | Already connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| LSP (within a project)              | No proof_execution                       | Already connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Z3 not installed + single-file      | `predicate.rs:35` **panics**             | Changed to `Abort` + E-level diagnostic (**this is a behavior change; see compatibility**)                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Z3 not installed + multi-file       | Silently skipped                         | Unchanged as above; unified                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

**The only intentional breaking behavior** is replacing the `.expect()` at `predicate.rs:35` with a
returned diagnostic. This conforms to RFC-027 §8's positioning as “not bound to a specific solver”
and to the contract already declared by `backend.rs:60` (“the caller should degrade
conservently”)—the current implementation contradicts its own contract documentation.

### Compiler Change List

**New files (6)**

| File                        | Content                                                               |
| --------------------------- | --------------------------------------------------------------------- |
| `src/driver/mod.rs`         | `Driver`, `run()`, exhaustive `dispatch`                              |
| `src/driver/stage.rs`       | `Stage` (12 variants), `Stage::ALL`, `StageScope`                     |
| `src/driver/program.rs`     | `Program`, `ProgramKind`, `Aggregation`                               |
| `src/driver/obligations.rs` | `Obligations`, `assert_drained()`                                     |
| `src/driver/unit.rs`        | `Unit` (1 for a single file / N for multiple files)                   |
| `src/driver/diagnostics.rs` | Cross-stage diagnostic aggregation, `Skipped` diagnostic construction |

**Modified files**

| File                                          | Line range                                      | Change                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------------------------- | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/lib.rs`                                  | `24-36` (module declaration block)              | Add `pub mod driver;`                                                                                                                                                                                                                                                                                                                                                                  |
| `src/lib.rs`                                  | `140-147`                                       | Change `run_file` to construct `Program { kind: SingleFile }`                                                                                                                                                                                                                                                                                                                          |
| `src/lib.rs`                                  | `154-167`                                       | Change `run_project` to construct `Program { kind: MultiFile }`                                                                                                                                                                                                                                                                                                                        |
| `src/frontend/pipeline.rs`                    | `154-173`                                       | Replace the body of `Pipeline::run` with `Program` construction + Driver call                                                                                                                                                                                                                                                                                                          |
| `src/frontend/pipeline.rs`                    | `275-278`                                       | Move dead-code analysis out; make it the `Stage::DeadCodeAnalysis` arm                                                                                                                                                                                                                                                                                                                 |
| `src/frontend/pipeline.rs`                    | `306-311`                                       | **Retain** `run_proof_execution`, move it into `driver`, and use it as the implementation of `Stage::ProofExecution`                                                                                                                                                                                                                                                                   |
| `src/frontend/pipeline.rs`                    | `381-389`                                       | Move monomorphization out; make it the `Stage::Monomorphization` arm                                                                                                                                                                                                                                                                                                                   |
| `src/frontend/module/orchestrator.rs`         | `131-167`                                       | Reduce `compile_project` to a Program constructor                                                                                                                                                                                                                                                                                                                                      |
| `src/frontend/module/orchestrator.rs`         | `188-213`                                       | Reduce `check_project` to a Program constructor                                                                                                                                                                                                                                                                                                                                        |
| `src/frontend/module/orchestrator.rs`         | `239-276`                                       | Change `analyze_source_in_project` to use the Driver                                                                                                                                                                                                                                                                                                                                   |
| `src/frontend/module/orchestrator.rs`         | `1374`                                          | Change `compile_embedded_module` to `Program { kind: Embedded }`                                                                                                                                                                                                                                                                                                                       |
| `src/frontend/module/orchestrator.rs`         | `486-494`                                       | Drive the `check_module` / `check_module_collect_all` choice in `typecheck_with_registry_in` with the `Aggregation` parameter                                                                                                                                                                                                                                                          |
| `src/lsp/handlers/diagnostics.rs`             | From `11`                                       | Change the project branch to use `analyze_source_in_project` (`Program { kind: Lsp }`); delete the manual stage sequence                                                                                                                                                                                                                                                               |
| `src/util/diagnostic/mod.rs`                  | `565-619`                                       | Make `check_files_with_diagnostics` uniformly use `Program { kind: Check }`                                                                                                                                                                                                                                                                                                            |
| `src/util/diagnostic/mod.rs`                  | `795-855`                                       | Group files and uniformly use `Program { kind: Check }`; delete `check_single_file`                                                                                                                                                                                                                                                                                                    |
| `wasm/src/lib.rs`                             | `30-36`, `42-51`                                | Change `test_compile` / `run_code` to construct `Program { kind: WasmPlayground }` (currently through `Compiler::compile_with_source`, implicitly reaching path 1)                                                                                                                                                                                                                     |
| `src/frontend/core/sema/layers/predicate.rs`  | `34-36`                                         | Change `.expect()` to return `SMTResult::Unknown` + a diagnostic (**behavior change**)                                                                                                                                                                                                                                                                                                 |
| `src/frontend/core/sema/checker.rs`           | `1303-1314`                                     | Change the empty `ProofResult::Unproven { .. } => {}` arm to produce a diagnostic (**fixes the second silent discard point**)                                                                                                                                                                                                                                                          |
| `src/frontend/core/sema/checker.rs`           | `TypeChecker::ownership_inputs` criterion point | Add a warning diagnostic to the `unwrap_or_default()` degradation path                                                                                                                                                                                                                                                                                                                 |
| `src/frontend/core/sema/checker.rs`           | `1244`                                          | Correct the comment that disagrees with `1320`                                                                                                                                                                                                                                                                                                                                         |
| `src/frontend/core/sema/layers/README.md`     | Entire file                                     | Change the layer-order table to the **actual** execution order; delete “a lower layer failing means upper layers do not run” (no short-circuit exists)                                                                                                                                                                                                                                 |
| `src/frontend/core/sema/proof/smt/backend.rs` | `67-72`                                         | **Per D58**: add a process-wide shared singleton (`LazyLock<Mutex<Option<Box<dyn Solver>>>>`) + a `with_shared_solver` closure interface; change the three consumer points in `predicate.rs`/`checker.rs`/`ownership.rs` to use the shared interface. The bare `&'static` reference form is infeasible (`dyn Solver` is not `Sync`), and the original formulation is superseded by D58 |

**Deletions:** `check_single_file` and the LSP manual lex/parse sequence (`diagnostic/mod.rs` and
`lsp/handlers/diagnostics.rs` have converged on `Program { kind: Check }` / `Lsp`, respectively).

**No changes:** the production-side logic of the `Unproven` branches (now distributed among
`revalidate_refined` / `check_call_arg_refinements` / `check_return_refinement` in
`checker/refinement.rs` and the ownership-result arm in `checker.rs`; formerly
`checker.rs:5164/5179/5306/5318/5420/5448`, relocated by P5 5.2.1)—the logic itself is correct;
**the problem is in the consumer, not the producer**, and changing the producer would mask the
architectural defect; `Cargo.toml`; any `#[cfg(target_arch = "wasm32")]` branch (wasm
branch-reachability determination belongs to `06-cleanup-inventory.md`).

### Backward Compatibility

| Change                                                           | Compatibility                                                              | Handling                                                                                                                                                       |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Add proof_execution to the multi-file path                       | **Breaking:** constraints that previously passed silently now report E4018 | Write `test_multifile_proof_obligation_not_dropped` **red first**, then fix; release in stages, and record the expected diagnostic-set change in the CHANGELOG |
| Add W1001/W1002/W1003 to the multi-file path                     | **Breaking:** programs that previously compiled now produce warnings       | Warnings are non-blocking (`warning_count` is counted separately, `diagnostic/mod.rs:637-641`) and do not change the exit code                                 |
| The first run of `assert_drained()` produces W-level diagnostics | **Breaking:** the diagnostic set gains entries                             | Proceed in two steps, W then E, under S2/S4                                                                                                                    |
| Change the `predicate.rs` panic to a diagnostic                  | **Improvement:** no more crashes                                           | No break                                                                                                                                                       |
| `build` / `dump_bytecode` subcommands                            | **No impact**                                                              | These two paths do not pass through proof_execution                                                                                                            |
| Migrate `TypeCheckResult` fields to `Obligations`                | **Internal refactoring**                                                   | If the `pub` API surface has external dependencies, synchronize them; all in-repository consumers are listed in the change list                                |

---

## Implementation Points

This document corresponds to **P3 (Fix Correctness Gaps)** and **P4 (Stage Contracts and Unified
Driver)** in RFC-039's global stage sequence. The following S1–S5 are this document's internal
implementation order. **The acceptance criterion for every step refers to category C2 of the
[equivalence-criteria document](07-equivalence-oracle.md)** (orchestration changes: identical
**diagnostic sets** across entry points + identical corpus behavior).

### S1: Establish the criteria (red first)

**A prerequisite that cannot be skipped.** The gap criterion must first be written as a failing
test.

| Deliverable                                                                                                                                                         | Acceptance                                                                                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `test_multifile_proof_obligation_not_dropped`                                                                                                                       | **Must be red.** If it unexpectedly passes, the gap analysis in this document must be reviewed again           |
| Multi-file corpus layer: create `tests/yaoxiang-multifile/` (decision D48—do not mix it into the single-file corpus tree; project fixtures include `yaoxiang.toml`) | The diagnostic sets of the single-file and multi-file corpus versions can be compared                          |
| `src/driver/tests/obligations.rs` skeleton (initially `#[ignore]`)                                                                                                  | Marked `#[ignore]`; S4 turns it green (red-state record: removing the sole settlement point yields `pairs: 0`) |

**Rollback point:** no code changes; purely new tests.

### S2: Introduce `Stage` + `Program` without changing behavior

| Deliverable                                              | Acceptance (C2)                                                                                      |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `driver/stage.rs`, `driver/program.rs`, `driver/unit.rs` | `test_program_stage_coverage`: `Program::stages()` ⊆ `Stage::ALL` and equals the expected array      |
| Change `pipeline.rs:154-173` to use the Driver           | **The single-file path's diagnostic set and exit code are byte-for-byte identical**                  |
| Differential over the full corpus (293 `.yx` files)      | Diagnostic list (sorted by `(code, file, line)`), exit code, and stdout/stderr are **all zero-diff** |

**This stage intentionally fixes no bugs**—it only moves existing behavior into the Driver. The
acceptance standard is a C1/C2-level zero diff.

**Rollback point:** `git revert` a single commit to restore `pipeline.rs`.

### S3: Merge the four orchestrator entry points + fix the gaps

| Deliverable                                                                                                                         | Acceptance (C2)                                                                           |
| ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Change all of `compile_project` / `check_project` / `analyze_source_in_project` / `compile_embedded_module` to Program constructors | The four entry points' diagnostic sets are identical after normalization by `Aggregation` |
| `check_single_file` (deleted)                                                                                                       | `yaoxiang check` behaves consistently inside and outside a project                        |
| Delete the LSP manual stage sequence                                                                                                | LSP and CLI produce the same diagnostic set for the same file                             |
| **`test_multifile_proof_obligation_not_dropped` turns green**                                                                       | The gap is fixed                                                                          |
| Fix the ownership layer's empty `Unproven` match arm (formerly `checker.rs:1313`)                                                   | `test_no_silent_pass_on_unproven`: `Unproven` always produces a diagnostic in every mode  |
| Change `.expect()` at `predicate.rs:34-36` to a diagnostic                                                                          | No longer panics when Z3 is removed                                                       |

**Rollback point:** the gap fix and the structural merge must be **two separate commits**. If the
structural merge causes problems, only the structural commit can be rolled back while retaining the
gap-fix commit—in that state, `test_multifile_proof_obligation_not_dropped` remains green; the
reverse (retaining the structure while rolling back the fix) turns it red, which is an unacceptable
intermediate state and must not be merged.

### S4: Enable the obligation ledger

| Deliverable                                  | Acceptance                                                                                                                                                                                   |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/obligations.rs` + `assert_drained()` | The 20 test cases in `src/driver/tests/obligations.rs` turn green (implementation form described in §2 “Landed form of the obligation ledger”; the test file is authoritative for the count) |
| `scripts/ci/check-obligations.py`            | The static gate takes effect                                                                                                                                                                 |
| Elevate obligation diagnostics from W to E   | After the full-corpus differential, manually review every new E                                                                                                                              |

**Rollback point:** the severity of `assert_drained()` can be controlled by a configuration option;
switching between W and E does not require structural changes.

### S5: Finish the proof layer and wasm

| Deliverable                                                                                                                                                                                                                                         | Acceptance                                                                                                                                                             |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the layer order in `layers/README.md` to the actual order                                                                                                                                                                                    | The documentation corresponds line by line to the call sites in `checker.rs`                                                                                           |
| Process-wide shared singleton in `backend.rs` (D58; **hard prerequisite: Unknown must not enter the cache**—otherwise one timeout becomes fixed across compilations through the process-wide cache and pollutes cross-thread sharing in cargo test) | `default_solver()` call sites in production paths drop to zero (tests only); cache-hit rate is observable across all three consumers (the counter landed in 89576fafd) |
| Add a warning to the degradation path at the `TypeChecker::ownership_inputs` criterion point in `checker.rs` (ownership block `:1296-1340`, emission point `:1531`)                                                                                 | A diagnostic is produced when there is no `body_checker`                                                                                                               |
| Determine the reachability of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative)                                                                                                                                                 | The conclusion is assigned to the “F2 determination” subsection of `06-cleanup-inventory.md`; this document records only the need for a determination                  |

**Note:** correcting the layer order changes the diagnostic set and may expose many previously
silent `Unproven` results. **This item should proceed independently of S1–S4** and must not be mixed
into the same PR as the entry-point merge.

## Key Decisions and Rationale

| Decision                 | Resolution                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stage model**          | `Stage` is a compile-time-exhaustively-enumerable enum with 12 variants; **runtime registration is rejected**                                                                                                                                                                                                                                                                                                                                                                                                          | An exhaustive `match` is zero-cost compile-time enforcement: adding a variant makes `dispatch` fail to compile. This is isomorphic to the opcode-table mechanism already validated in RFC-039 routing table B. `StageScope` further turns “per module or per project” into a type-level fact, eliminating the need to reason about invocation counts                                                                                                                                                    |
| **Obligation mechanism** | `Obligations` + `assert_drained()` perform **runtime** settlement, together with the **static** gate `scripts/ci/check-obligations.py`; the **terminal severity is E** (user decision A on 2026-10-13: elevate the same code to E without changing the code number; **implementation form described in §2 “Landed form of the obligation ledger”**: the ledger does not copy the field structure; the red list—zero entries after cleanup—retains its mechanism and does not enter the user-visible diagnostic stream) | The target is an entire class of bugs, not one bug: at least two verified instances exist (`proof_calls`, `checker.rs:1313`), and all 13 obligation fields are in scope. The two-step W→E approach was intended to keep each step's C2 criterion usable; now that the obligation inventory has been cleaned to 13 entries and the red list reduced to zero, healthy-state zero emission makes E the appropriate terminal state (see sections VII and VIII of §2 “Landed form of the obligation ledger”) |
| **Fix scope**            | Fix the **consumer** (orchestration layer); do not change the production-side logic of the `Unproven` branches (now three sites in `checker/refinement.rs` and one in `checker.rs`; formerly `checker.rs:5164/5179/5306/5318/5420/5448`)                                                                                                                                                                                                                                                                               | The problem is in the consumer, not the producer. Changing the producer would disguise the architectural defect as “the logic has been fixed,” while the logic of these three branches is itself correct                                                                                                                                                                                                                                                                                                |

This design additionally eliminates two classes of cracks:

- **The crack between “comment promises” and “code behavior.”** The “silent pass must not be
  resurrected” statement in `checker/refinement.rs` (formerly `checker.rs:5165`) is a
  **comment-level contract**, now enforced by `assert_drained()`.
- **The crack of “one array that someone forgot to append to.”** Currently, five functions each
  hand-write their call sequence. After unification, there is a single stage table, and a newly
  added stage that is not wired in fails at compile time.

### Rejected Directions

- **A generic stage chain `Stage<A, B>`
  (`pipeline!(Lex -> Parse -> Typecheck<Ast> -> Proof<Ast> -> Ir)`)**—7 of the 11 inconsistencies
  (two dead-code-analysis implementations, W1006, W1003, monomorphization, role context, IR
  generation/linking) **do not involve type continuity**; they are configuration questions of
  “whether to run an analysis.” This approach also cannot express `Aggregation`; it merely moves the
  `check_module` / `check_module_collect_all` choice from the function layer to the type layer.
- **`dyn Stage` + runtime registration (`driver.register(Box::new(...))`)**—this cancels
  compile-time exhaustiveness: when a new stage is added, `dispatch` no longer fails to compile,
  replacing “five functions each hand-writing their calls” with “one array someone forgot to append
  to,” which is precisely the cause of the current 11 inconsistencies. This repository already
  contains an example of the same form: `ModuleDependencyGraph` / `affected_modules` / `ModuleCache`
  / `HotReloader` described under `docs/src/dev/design/check/` are all unimplemented.
- **Fix only the bugs without changing the structure**—this can fix the two known bugs, but covers
  only one of the obligation fields. `Stage` remains scattered across five functions, and the next
  divergence will continue to grow from there. **It must be done first** (as part of S1/S3), because
  the structural refactoring needs a known red test to prove that the criterion is effective.
- **Make `proof_calls` public and add a `debug_assert`**—`check_module` is a general entry point and
  does not know who its caller is, so `debug_assert!(<caller will handle>)` cannot hold;
  `#[must_use]` only warns when the field is discarded **as a whole**. This searches for the bug at
  the wrong layer: the bug is in the orchestration layer, and detection must be in the orchestration
  layer.

## Known Limitations and Risks

- **Slimming `orchestrator.rs` makes it harder to read in the short term.** After the 139-line
  `compile_project` is split into a “Program constructor + several driver arms,” readers must cross
  two files to understand the flow. This is the common cost of every refactor that “centralizes the
  wiring.”
- **S3 significantly changes the diagnostic set, in the direction of “exposing previously silent
  problems.”** After the fix, users may report a batch of “new errors”—these are real bugs that
  simply were never reported. This must be stated explicitly in the CHANGELOG.
- **Switching the severity of `assert_drained()` requires field-by-field human judgment.** In some
  obligation fields, such as `module_namespaces`, the absence of a “consumer” may mean that
  consumption is not needed by design and should not be reported. S4 must review every field
  individually and must not apply a blanket rule.
- **The `Program` abstraction may be premature.** If the stage sets of some entry points remain
  unstable for a long time, `stages()` will degenerate into a “free-form parameter that passes a
  different array on every call,” and the contract constraint will be lost. **Mitigation:**
  `test_program_stage_coverage` asserts that `stages()` can only come from the six predefined
  combinations.
- **Dependency on criteria:** S1/S3's gap-fix criterion depends on the vulnerability tests in the
  [equivalence-criteria document](07-equivalence-oracle.md) being established first. **If that
  document has not yet established the multi-file corpus layer, S1 cannot be accepted**—the existing
  293 corpus entries all follow the single-file path and provide zero coverage for this class of
  defects. This document does not cover the IR validator (`verify_loose`); that prerequisite work is
  outside its scope.
- **Correcting the layer order exposes previously silent `Unproven` results** (`equivalence` is not
  in the pipeline at all, and the order of `termination` and `ownership` is the reverse of the
  declared order). This is a diagnostic-set change risk and should proceed independently.
- **Thread safety after making the SMT backend a singleton is unresolved.** `backend.rs:13-19`
  already states that `Solver` is `Send` but not `Sync`, and `Z3Backend`'s cache is a `RefCell`;
  after changing it to a singleton shared across compilation units, all access paths must be
  confirmed to pass through a `Mutex`.
- **Stage parallelization has not been evaluated.** Multi-file typechecking is naturally
  parallelizable, but parallelism can **mask order-dependency defects**, such as the actual order
  dependency between termination and ownership. It should be considered only after the equivalence
  criteria are stable.

> **All open questions originally listed in this section have been decided.** See the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) for the individual
> decisions (D1–D50). **This document retains no unresolved items.**

## See Also

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) —
  Four-layer model, routing tables A/B/C, G1–G10 acceptance gates, P1–P10 execution order
- [01-routing.md](01-routing.md) — Stage tables and dependency-direction rules,
  `scripts/ci/check-module-boundary.py`
- [03-type-unification.md](03-type-unification.md) — Convergence of the three parallel type
  representations (this document introduces no fourth)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — wasm branch-reachability cleanup;
  `checker/semantic_tokens.rs`'s `include!` refactoring (construction steps assigned to
  [09](09-execution-wbs.md) §P5 5.1)
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C1–C6 grading, three criterion layers, the
  `test_multifile_proof_obligation_not_dropped` vulnerability criterion
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — Design source for Phase 2.5 proof-function execution
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — Reference
  code table for the `build.rs:19-55` gate
- `src/frontend/core/sema/checker/refinement.rs` — Explicit statement that “silent pass must not be
  resurrected” (formerly `checker.rs:5165-5169`)
- `src/frontend/core/sema/layers/README.md` — Layer-order call table and the true identity of
  `equivalence` (no short-circuit)
- `src/frontend/core/sema/layers/predicate.rs:31-32` — Explicit rationale for hard failure during
  SMT initialization
- `src/frontend/core/sema/proof/smt/backend.rs:60` — Contract statement that “the caller should
  degrade conservently” (contradicts `predicate.rs`)
- `src/frontend/core/sema/types.rs:16-107` — 16 obligation fields that downstream code must consume
  (after the 3.4.4/3.4.5/3.4.9 cleanup)
- `src/frontend/core/sema/tests/rfc027_refined_transparency.rs:13-15` — The unit test's own
  admission that it “stops before pipeline”
- `tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx:12-13` —
  The corpus's own admission that it is “executed by pipeline.rs after check_module”
- `compile_playground` in `wasm/src/lib.rs` (used by `run_code` for compilation)—the playground's
  fourth compilation caller (the single-file path, so it executes proof_execution)
- `wasm/Cargo.toml:10-18` — cdylib + wasm-bindgen in the shim crate rather than the main crate
- `build.rs:19-55` — Compile-time error-code gate, an example of this project's enforcement
  mechanisms

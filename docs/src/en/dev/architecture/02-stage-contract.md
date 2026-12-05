# Compilation-Stage Contract and Obligations Ledger

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria tiers, and execution-stage order are covered in the main RFC-039 text;
> see the [directory index](index.md) for the positioning of each companion document.

## Positioning and Scope

This document is the construction blueprint for RFC-039's **L1 orchestration layer**. It addresses
one problem: **“Which stages ran in this compilation, which did not, and why?” is currently wired
manually across six paths and ten entry functions, with no single place able to answer it.**

The current state can be summarized in one sentence:

> **Invariants declared by the code itself are broken by the architecture, rather than by the
> logic.**

The original comment inside `revalidate_refined` in `checker/refinement.rs` states (originally at
`checker.rs:5165`, relocated by P5 5.2.1): “Unproven → compile-time error, no degradation, no silent
pass……must not allow silent pass to return.” However, this invariant holds only on the **single-file
path**: proof-function constraints such as `x: Sorted(3)` silently pass on the multi-file
`yaoxiang run`, `yaoxiang check`, and LSP paths. The proof function is never executed, and no
diagnostic is produced.

### Coverage

- The `Stage` enum (exhaustive, with no runtime registration) and `StageScope`;
- The `Obligations` ledger and `assert_drained()` settlement;
- A unified `Driver` with a single `dispatch`, plus the specific refactoring required for each of
  the ten entry functions;
- Stage-failure semantics (`Continue` / `Abort` / `Warn`) and diagnostic aggregation modes
  (`FailFast` / `CollectAll`);
- Every file and line range affected by these changes, compatibility impact, and implementation
  order.

### Not Covered

- The four-layer model, dependency-direction rules, and anti-bounceback gates → `01-routing.md`
- Equivalence criteria (C1–C6 tiers and three criterion layers) → `07-equivalence-oracle.md`
- Convergence of the three parallel type representations → `03-type-unification.md`; SSA conversion
  → `04-ssa.md`; frontend paradigm → `05-frontend-paradigm.md`
- Dead-code cleanup and wasm branch reachability cleanup → `06-cleanup-inventory.md`
- The four-layer model → the main RFC-039 text

### Division of Responsibility with RFC-039

RFC-039 defines the four-layer architecture and decisions; this document defines the L1
stage-contract shape and a file-by-file change list. If this document conflicts with RFC-039,
RFC-039 takes precedence.

The equivalence criteria are applied according to the **C2 (orchestration changes)** category in the
[Equivalence Criteria Document](07-equivalence-oracle.md): identical diagnostic sets across entry
points + identical corpus behavior.

## Current State

> This entire section consists of **verified facts**, each backed by a file path and line number.
> Line numbers are based on `9e02e4db`.

### Stage Boundaries Are the Only Structural Defect Where “One Mistake Makes the Entire Repository Silent”

This differs in nature from the other two defect classes, module boundaries and test wiring:

| Defect                  | Typical Symptom                     | Is There a Signal?       |
| ----------------------- | ----------------------------------- | ------------------------ |
| Lexical/syntactic error | Incorrect source code               | Yes, a diagnostic        |
| Type mismatch           | Incorrect type                      | Yes, a diagnostic        |
| Missing stage wiring    | A stage is never called at all      | **No signal whatsoever** |
| Unconsumed obligation   | A field is populated but never read | **No signal whatsoever** |

The latter two share a common characteristic: **failure does not produce an error**. They therefore
cannot be solved by “writing the code more carefully” or “performing a more rigorous review”—code
review can reveal what was written, but not **what was omitted**. This is precisely the root cause
identified by RFC-039: “This project treats ‘design’ as a documentation convention rather than as an
executable constraint.”

### Enforcement Mechanisms Already Present in This Repository

The same repository already contains mature enforcement mechanisms; they simply have not been
extended to the stage layer:

- The **145 error codes** in `src/util/diagnostic/codes/` (137 E codes and 8 W codes) are subject to
  a **build-time hard gate** through `build.rs:19-55` and `tools/code-tables`. Every entry is
  compared against the RFC-013 code table, and any mismatch causes `panic!` and rejects the build.
- `src/package/` has a high test density (**76 files / 13,012 lines**, including 6,227 lines under
  `tests/`, or 47.9%). Every module's test subtree is explicitly wired. This is the repository's
  most completely wired test area and can serve as a structural reference for a stage-layer gate.

**The design capability is sufficient. What is missing is “an equivalent gate at the orchestration
layer as well.”**

(Line-count convention: `(Get-Content).Count`; see the “Line-count Convention” section of
`06-cleanup-inventory.md`.)

### Six Compilation Paths and Ten Entry Functions

| #   | Path                       | Entry Function                                        | Location                                         | Compilation Path Taken                                                                                              |
| --- | -------------------------- | ----------------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| 1   | **Single-file pipeline**   | `Pipeline::run`                                       | `src/frontend/pipeline.rs:154-173`               | Construct `Program { kind: SingleFile }` + invoke Driver                                                            |
| 2   | **Single-file wrapper**    | `Compiler::compile` / `Compiler::compile_with_source` | `src/frontend/compiler.rs:95` / `106`            | Wraps `Pipeline`                                                                                                    |
| 3a  | **Multi-file compilation** | `orchestrator::compile_project`                       | `src/frontend/module/orchestrator.rs:131-167`    | Construct `Program { kind: MultiFile, aggregation: FailFast }` + invoke Driver                                      |
| 3b  | **Multi-file checking**    | `orchestrator::check_project`                         | `src/frontend/module/orchestrator.rs:188-213`    | Construct `Program { kind: Check, aggregation: CollectAll }` + invoke Driver (12 stages; IR remains in memory only) |
| 3c  | **In-project LSP**         | `orchestrator::analyze_source_in_project`             | `src/frontend/module/orchestrator.rs:239-276`    | `Program { kind: Lsp }`; one compilation produces both diagnostics and the semantic data plane                      |
| 3d  | **Embedded std**           | `orchestrator::compile_embedded_module`               | `src/frontend/module/orchestrator.rs:999-1034`   | `Program { kind: Embedded }` (merge after producing a separate ModuleIR)                                            |
| 4a  | **CLI single file**        | `lib::run_file`                                       | `run_file` in `src/lib.rs`                       | → `run_with_source_name` → path 1                                                                                   |
| 4b  | **CLI multi-file**         | `lib::run_project`                                    | `run_project` in `src/lib.rs`                    | → `compile_project` (path 3a)                                                                                       |
| 5   | **LSP / `yaoxiang check`** | In-project branch of `lsp::handlers::diagnostics`     | Starting at `src/lsp/handlers/diagnostics.rs:11` | In-project uses `analyze_source_in_project` (Lsp form); see the same file for the single-file branch                |
|     |                            | `check_files_with_diagnostics`                        | `src/util/diagnostic/mod.rs:795-855`             | Grouped and then uniformly routed through `check_project` (`check_single_file` has been removed)                    |
| 6   | **wasm playground**        | `run_code` / `test_compile`                           | `run_code` / `test_compile` in `wasm/src/lib.rs` | `compile_playground` (`Program { kind: WasmPlayground }` + `Driver::run`) → path 1                                  |

The five stages of the single-file path (`pipeline.rs`) are:

| Stage               | Call Site     | Implementation                                                            |
| ------------------- | ------------- | ------------------------------------------------------------------------- |
| lexing              | `149`         | `run_lexing` (`230-239`)                                                  |
| parsing             | `161`         | `run_parsing`                                                             |
| typecheck           | `173`         | `run_typecheck` (`268-285`)                                               |
| **proof_execution** | **`187-203`** | `run_proof_execution` (`306-311`) — RFC-027 Phase 2.5                     |
| ir_generation       | `205`         | `run_ir_generation`, with **monomorphization embedded in it** (`381-389`) |

### 11 Stage-Coverage Inconsistencies

The following table presents the evidence cell by cell. **A blank cell does not mean that the entry
point “does not do this”; it means that no code in that entry point does it**—which is the essence
of the defect.

| #   | Stage / Behavior                                         | `pipeline` (single file)                             | `compile_project`                                              | `check_project`                                              | `analyze_source_in_project` (LSP)  | `compile_embedded_module`                   |
| --- | -------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------- | ------------------------------------------- |
| 1   | **proof_execution**                                      | **Yes**, `187-203`                                   | **No**                                                         | **No**                                                       | **No**                             | **No**                                      |
| 2   | Dead-code analysis                                       | Yes, `275-278` (gated by `config.dead_code.enabled`) | **No**                                                         | Yes, `356-377` (role-aware, no configuration gate)           | **No**                             | **No**                                      |
| 3   | W1006 local module shadowing                             | **No**                                               | **No**                                                         | Yes, `336-348`                                               | **No**                             | **No**                                      |
| 4   | W1003 unused imports                                     | Yes (`277` collects `type_result.warnings`)          | **Collected but never emitted**                                | Yes, `350`                                                   | **No**                             | **No**                                      |
| 5   | W1001/W1002 dead-code family                             | Yes (same as 2)                                      | **No**                                                         | Yes (same as 2)                                              | **No**                             | **No**                                      |
| 6   | **Monomorphization**                                     | Yes, `381-389` (gated by `config.mono.enabled`)      | **No**                                                         | Not applicable                                               | Not applicable                     | **No**                                      |
| 7   | typecheck branch                                         | `check_module`                                       | `check_module` (`124`), **returns on the first error** (`132`) | `check_module_collect_all` (via `315` → `493`), collects all | `check_module_collect_all` (`493`) | `check_module` (`1386`)                     |
| 8   | File discovery                                           | Not applicable                                       | `discover` (`101`, discards `used_by`/`shadow_events`)         | `discover_with_used` (`275`)                                 | `discover` (`454`)                 | Not applicable                              |
| 9   | Role context (`surfaces`/`test_rules`/`roles::classify`) | **No**                                               | **No**                                                         | Yes (`321-328`)                                              | **No**                             | **No**                                      |
| 10  | Global slot allocation                                   | Not applicable                                       | Yes, `allocate_global_slots` (`147`)                           | **No**                                                       | **No**                             | **No**                                      |
| 11  | IR generation + qualified-name rewriting + linking       | Yes (`205`)                                          | Yes (`152-236`)                                                | **No**                                                       | **No**                             | Yes (separate ModuleIR followed by merging) |

> **Review note (cell-by-cell verification on 2026-10-07):** This table is the diagnostic snapshot
> of the `9e02e4db` baseline and is retained unchanged. The state after P3 landed differs as
> follows:
>
> - **Row 1 has been fixed**: the five entry points share the same `frontend/proof_execution.rs`
>   implementation (pipeline + four orchestrator entry points); the sole-consumer defect no longer
>   exists.
> - **Rows 2/4/5 have been fixed** (user ruling “do it” on 2026-10-19): multi-file `run` now emits
>   W1003 and the dead-code-family warnings. The W-code sets of the four paths—single-file run,
>   multi-file run, single-file check, and multi-file check—have been normalized. The single
>   criterion source is the shared implementation on the `dead_code_analysis` arm.
> - **Row 6** (monomorphization is exclusive to the single-file path) → assigned to the preparatory
>   work in 4.1.3; the potential-risk defect has not been substantiated.
> - **Row 7** (the `check_module` / `check_module_collect_all` dual entry points) → assigned to
>   4.2.7 (`Aggregation`-parameter-driven).
> - The code-side reference to “ruling #434” previously had no documentation registration; it has
>   now been registered as an RFC-039 **visibility narrowing**.
> - **Asymmetry in embedded std inclusion (new fact outside the table, registered on 2026-10-09)**:
>   the single-file path unconditionally injects std.list through `merge_embedded_std_ir` (required
>   for desugaring for-loops, the #117 hard switch), whereas multi-file `discover` previously
>   recognized only explicit `use` statements. A for-loop within a project compiled successfully but
>   failed at runtime with E6006, as confirmed by a probe. This has been fixed and closed. A
>   same-family oddity—a multi-file parse hard-abort that the single-file path does not have—has
>   been registered. It landed immediately after 4.2.2, with the Check path degrading to per-file
>   collection. This audit method examines “stage coverage and field consumption”; this case is
>   instead a difference in compilation-unit membership and therefore fell outside that dimension.
>
> - **Embedded std registration-surface coverage (discovered during 4.2.5 implementation; fixed)**:
>   the Registry arm repeatedly harvests registration information for embedded std units through
>   `extract_module_info`, which overrides the native half registered through `with_std()`
>   (`result.is_err` and similar entries are lost, causing std.test to report a false E1043). This
>   exposes a third missed dimension: merge semantics for **two registration sources under the same
>   module key**. The single-file path's registry is formed only once through `with_std()`, whereas
>   the multi-file/Check Registry arm inserts each unit separately and therefore has broader
>   coverage.

**Two points require precise wording; otherwise, the document would be incorrect:**

- **Rows 4/5 have been fixed**: the W-code sets of the four paths—multi-file `run`, single-file
  `run`, single-file `check`, and multi-file `check`—have been normalized. The single criterion
  source is the dead-code analyzer. Rows 4 and 5 of this table are a snapshot from the audit point.
- **The entry-point `main` criterion has been normalized**: `check_project` and `compile_project`
  share the `Stage::RoleClassification` arm. That arm simultaneously holds the two signals
  `ExplicitSurfaces.bins` (the manifest-declared surface) and `is_bin_role` (whether a manifest
  exists), rather than each path applying a separate criterion.

### Correctness Vulnerability: Proof Obligations Are Silently Discarded (Complete Evidence Chain)

**This is the core of the document. All eight steps below are independently verifiable.**

**Step 1 — There is a single point where obligations are produced.**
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

Its semantics are: “The predicate arguments of this refinement constraint are compile-time literals,
so the proof function must actually be executed to determine the result.”

**Step 2 — The consumption point is inside the checker, but it only emits and never consumes.**
`src/frontend/core/sema/checker.rs` contains **three isomorphic branches** that handle
`ProofResult::Unproven`:

| Branch                                                                                     | Location                                                                                                                        | Behavior                |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Parameter refinement validation (`revalidate_refined`, originally `checker.rs:5164`)       | If `calls.is_empty()` → emit a hard error (originally `5170-5177`); `ctx.proof_calls.extend(calls.clone())` (originally `5179`) | **Emits no diagnostic** |
| Call-site argument validation (`check_call_arg_refinements`, originally `checker.rs:5306`) | Emit a hard error (originally `5308-5316`); `ctx.proof_calls.extend(calls)` (originally `5318`)                                 | **Emits no diagnostic** |
| Return-position obligation (`check_return_refinement`, originally `checker.rs:5420`)       | Emit a hard error (originally `5442-5446`); `ctx.proof_calls.extend(calls)` (originally `5448`)                                 | **Emits no diagnostic** |

The original comment inside `revalidate_refined` in `checker/refinement.rs` (originally
`checker.rs:5165-5169`) states:

> `RFC-027 §4/§9: Unproven → compile-time error, no degradation, no silent pass.` ……
> `This branch therefore serves as a real line of defense rather than a forward-looking stopgap: silent pass must not return.`

In other words, the author explicitly classified “no diagnostic is produced” as a defect and a
**known intermediate state with nowhere to go**, assuming by design that “someone would eventually
come to read `proof_calls`.”

**Step 3 — The field is indeed populated in the result.** Inside `check_module_impl`, a local
`proof_calls` variable is declared and collected (originally `checker.rs:1234-1235`), then written
into `TypeCheckResult` as `proof_calls, // Phase 2.5 pre-registered proof-function obligations`
(originally `:1439`). The field is defined at `types.rs:29`.

**Step 4 — There is only one read point in the entire repository.** In production code,
`TypeCheckResult.proof_calls` (`types.rs:29`) is read in **only one place**:
`src/frontend/pipeline.rs:187`, which passes it as an argument at `189`:

```rust
// pipeline.rs:187-203
if !typecheck_result.type_result.proof_calls.is_empty() {
    let proof_result = self.run_proof_execution(
        &typecheck_result.type_result.proof_calls, ... );
    ...
}
```

(The other occurrences of the `proof_calls` identifier fall into three categories, none of which
consumes this field: three production-side collections in `checker.rs` and `checker/refinement.rs`
(originally `:1234/4564/5494`); `verdict.rs:61`, which is a same-named field of `ProofResult`; and
`tests/rfc027_*.rs`, which read `ProofResult`.)

**Step 5 — All four orchestrator entry points bypass that layer.** The four entry points in
`src/frontend/module/orchestrator.rs`—`compile_project` (`99`), `check_project` (`273`),
`check_source_in_project` (`450`), and `compile_embedded_module` (`1374`)—**do not call
`pipeline.rs`**. They call `TypeChecker::check_module` directly (`124` / `493` / `1386`).
Consequently, they cannot even reach the sole read point at `pipeline.rs:187`.

**Step 6 — Consequence: refinement obligations in the standard library itself also follow the
discard path.** `compile_embedded_module` (`1374`, with the `check_module` call at `1386`) is
responsible for compiling embedded std. This means that **the proof obligations of the embedded std
module itself are not executed either**.

**Step 7 — Consequence: constraints silently pass.** `y: Sorted(3) = 5`
(`Sorted: (x: Int) -> Type = { ... }`) **compiles successfully, runs successfully, and produces no
diagnostic** on the multi-file, check, and LSP paths. The proof function is never called.

**Step 8 (supplementary verification) — There is a second silent-discard point inside the layer.**
When `check_module_impl` handles the ownership-layer result (originally `checker.rs:1303-1314`):

```rust
// Original checker.rs:1313 (now inside check_module_impl)
ProofResult::Unproven { .. } => {}
```

**The ownership layer's `Unproven` is swallowed by an empty match arm, with no diagnostic and no
accounting.** This directly contradicts the promise at the `5164` branch that “silent pass must not
return,” and it is **independent of the orchestrator problem**—even after the entry-point layer is
completely fixed, this point will remain silent. It should be handled in the same batch as the
obligations ledger because it belongs to the same class of issue.

### Why Tests Did Not Catch It

**`tests/integration/multifile.rs` (726 lines / 27 `#[test]` functions) has zero hits for the three
keywords `Sorted`, `proof`, and `refin`.** Proof obligations have zero coverage on the multi-file
path.

The three RFC-027 unit tests (`src/frontend/core/sema/tests/rfc027_phase25_proof_fn.rs`,
`rfc027_refined_transparency.rs`, and `rfc027_return_refinement.rs`) do assert that `proof_calls` is
non-empty—for example, `rfc027_return_refinement.rs:350-359` asserts that `result.proof_calls`
contains a `SumUpTo` call. However, they **all go through `check_source` →
`checker.check_module(&module)`** (`rfc027_return_refinement.rs:45/75`,
`rfc027_refined_transparency.rs:27/57`), and therefore **stop exactly before `pipeline.rs`**.

The test file's own documentation comment already states this.
`rfc027_refined_transparency.rs:13-15`:

> `This file asserts only what check_module can see. Proof calls (E4018) are executed by pipeline.rs after check_module, so cases violating refinement are at the .yx layer`

**This is the shape of the problem: the tests verify that “obligations are populated,” whereas the
bug is that “the consumer does not read them.”** A test that covers only the producer, but not the
consumer, is inherently immune to this class of defect.

### Stronger Finding: The Main Corpus for the Equivalence Criteria Uses Only the Single-File Path

The [Equivalence Criteria Document](07-equivalence-oracle.md) uses end-to-end differential testing
over 293 `.yx` files in `tests/yaoxiang/` as the **third criterion layer** and as the principal
acceptance method for C2-stage changes. Measurements show:

- There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (zero glob matches).
- Consequently, `check_files_with_diagnostics` (`diagnostic/mod.rs:565`) takes the `standalone`
  branch for every corpus file (`614-616`) → `check_single_file` (`623-661`) →
  `Compiler::compile_with_source` (`635`) → `Pipeline::run` → **proof_execution is executed**.
- In other words, **all 293 corpus files use the single-file path, all cover proof_execution, and
  none covers the multi-file path.**

`tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx` is direct
evidence of this point. The file is annotated with `// expect: compile-error E4018` (line 15), and
its header comment at line 7 says “Status: ❌ Should be rejected at compile time”—**it can pass
precisely because it follows the only path that executes proof functions**.

**Conclusion: The third criterion layer needs an additional multi-file corpus layer; otherwise, it
cannot serve as the acceptance tool for this document.** See “Implementation Points” S1.

### Obligation Fields: 16 “Produced Means Contractual” Fields with Zero Enforcement Mechanism

The `TypeCheckResult` type in `src/frontend/core/sema/types.rs` contains **16 fields** whose
documentation comments explicitly say “produced by stage X → consumed by stage Y.” In other words,
they are inherently **cross-stage obligations**:

| Field                        | Producer → Consumer                                                                                                                                                                                                                                 |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `proof_calls`                | typecheck → **proof_execution**                                                                                                                                                                                                                     |
| `release_plan`               | ownership → IR generation (**keyed by `PlanId`**: read at `ir_gen.rs:360` (`type_result.release_plan.clone()`), used at `:3103` (`ReleasePlan::consume`); completion marker at `:1095`)                                                             |
| `escaped_refs`               | ownership → IR generation                                                                                                                                                                                                                           |
| `instantiation_requests`     | typecheck → monomorphization (`pipeline.rs:381`)                                                                                                                                                                                                    |
| `existential_coercions`      | typecheck → IR generation                                                                                                                                                                                                                           |
| `implementation_proofs`      | typecheck → IR generation                                                                                                                                                                                                                           |
| `sum_types`                  | typecheck → IR generation                                                                                                                                                                                                                           |
| `sum_type_param_names`       | typecheck → IR generation                                                                                                                                                                                                                           |
| `type_identity_by_local_key` | typecheck → lower (writes name → **type identity**; lower's write-name boundary implementation and guard tests read it; type identity §2.5, “identity must not be reverse-inferred from a name string”)                                             |
| `operator_dispatches`        | typecheck → IR generation (span-keyed)                                                                                                                                                                                                              |
| `overload_resolutions`       | typecheck → IR generation (**keyed by `PlanId`**—call-site identity: produced at `inference/expressions.rs:4550`, consumed at `ir_gen.rs:7697` / `:7772` (`OverloadResolutions::get`); completion marker at `:1097`)                                |
| `try_expr_impls`             | typecheck → IR generation (span-keyed: implementation **type identity** + success payload + residual payload; all three are settled together by one `query_try_impl` call. IR uses these to name four methods and assign their result types)        |
| `match_scrutinee_types`      | typecheck → IR generation (span-keyed)                                                                                                                                                                                                              |
| `module_namespaces`          | typecheck → IR generation                                                                                                                                                                                                                           |
| `record_models`              | typecheck (one declaration-time pass) → IR generation (quantifier propagation; from B.2 onward, the witness field's `TypeDeclField.quantity` and constructor parameter/default-value population both read this table)                               |
| `expr_result_types`          | typecheck → IR generation (**keyed by `PlanId`**—call-site identity: produced by the Call arm of `inference/expressions/expr.rs`, consumed by `lower/query.rs::expr_value_type`; export points converge, and un-converged entries are not exported) |

> **Line-number convention**: this table records only field names and “producer → consumer”; it does
> not anchor line numbers—line numbers necessarily drift after a correct implementation is changed
> by inserting comments or fields. Under [coding-rules](../coding-rules.md) 7.1, these are “frozen
> implementation choices”; the corresponding F4/F5 anchor gates were retired on 2026-12-01.

**Reclassification record (3.4.9, user ruling A on 2026-10-13)**: the original row 14,
`interface_impl_registry` (`types.rs:49`), has been **reclassified as a tree-local fact**. By
design, typecheck consumes it in-phase, and it has zero cross-stage reads:

- **In-phase consumption points (live)**: `operator_interfaces.rs:623` (operator query reads
  `env.interface_impl_registry`), seven constraint-solving queries in `inference/expressions.rs`
  (1514 / :1646 / :3151 / :3876 / :3899 / :4400 / :4408), a read-only accessor at
  `checker.rs:214-217`, and injection into `body_checker` at `checker.rs:974`.
- **Direct proof of zero cross-stage reads**: `git grep -n 'interface_impl_registry' -- src/middle`
  → empty; on the `src/driver` side, only the ledger's own registration and documentation remained
  (removed in this round).
- **Disposition**: delete the documentation claim that the field is “mirrored for consumption by
  middle/LSP”; retain the field and its in-phase consumption. The field is registered in
  `NON_OBLIGATION_FIELDS` in `src/driver/obligations.rs` (with a rationale). If LSP later genuinely
  needs the table, it must follow a new registration under 4.6.x; **this round must not fabricate a
  consumer**.

**These fields cross layers using `PlanId` (statement/call-site structural identity), `Span`, or
name tables as keys.** The Equivalence Criteria Document already points out that a mismatch in a
span-keyed contract can “fail silently, with no error” (`ReleasePlan` is a typical example: if the
two sides compute spans in different ways, the `Drop` instruction silently disappears).

Why did `release_plan` survive while `proof_calls` died? The difference is **structural, not
accidental**:

- The consumer of `release_plan`, `ir_gen.rs:360`
  (`release_plan: type_result.release_plan.clone()`), is inside `generate_ir_with_context`, while
  `compile_project:154-156` **happens to pass the complete `&TypeCheckResult` to it**—the consumer
  is in a downstream module, and that downstream module is on the mandatory path of every entry
  point.
- The consumer of `proof_calls` is at the **top level** of `pipeline.rs`, which belongs to **another
  entry-point implementation**. The four orchestrator entry points do not pass through the
  `pipeline.rs` layer at all.

**Verified fact**: the repository currently has **no mechanism whatsoever** that guarantees these 16
fields are consumed. The sole “protection” is that `ReleasePlan` happens to hitch a ride with IR
generation.

### Non-Obligation Field Registry: Channel, In-Phase, and Tree-Local Fact Fields in `TypeCheckResult`

The **9 entries** in `NON_OBLIGATION_FIELDS` individually register fields in `TypeCheckResult` that
are not cross-stage obligations, with a field name and rationale. They are **complementary** to the
“§Obligation Fields” table above:

| Field                     | Why It Is Not a Cross-Stage Obligation (Key Point)                                                                                                                                                                                                                                                                                                                             |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `module_name`             | Unit-identity metadata (0 hits in `src/middle`)                                                                                                                                                                                                                                                                                                                                |
| `diagnostics`             | Existing error-diagnostic channel; not a “produced means contractual” relationship                                                                                                                                                                                                                                                                                             |
| `bindings`                | Has cross-stage reads (`ir_gen.rs:735/:5034`), but its documentation does not declare a cross-stage contract ⇒ not incorporated                                                                                                                                                                                                                                                |
| `local_var_types`         | Used for diagnostic rendering (`ir_gen.rs:852/:4543/:4794`); like `bindings`, no contract was declared                                                                                                                                                                                                                                                                         |
| `semantic_db`             | Consumer is LSP (from 4.6.1, exposed through the `DriverOutcome.semantic_db` channel at `src/lsp/server.rs:482`); not a compilation-stage obligation                                                                                                                                                                                                                           |
| `trait_table`             | Cross-stage reads at `ir_gen.rs:4336/:6867`; no cross-stage contract declared in its documentation                                                                                                                                                                                                                                                                             |
| `warnings`                | Warning-diagnostic channel (same category as `diagnostics`)                                                                                                                                                                                                                                                                                                                    |
| `interface_impl_registry` | Tree-local fact (user ruling A in 3.4.9; see the in-phase consumption points in “§Obligation Fields”)                                                                                                                                                                                                                                                                          |
| `method_def_ir_names`     | Cross-stage mapping (typecheck produces mangled names keyed by the method-declaration statement's `PlanId` → IR generation reads only the name); a missing match fails loudly with E3005, with no silent surface. Consumption granularity is per declaration rather than non-empty per unit, so the ledger's “a unit produces it, so it must be delivered” rule does not apply |

**Why these are not “wired up with consumers”**: creating downstream consumers for these fields
would fabricate obligations out of thin air and disguise fields that “do not require cross-stage
consumption by design” as contract defects. The correct closure mechanism is **reverse
containment**—the `TypeCheckResult` field set = obligation inventory ∪ non-obligation registry. This
is hard-enforced by criterion 1 of `scripts/ci/check-obligations.py`: adding a field without
registration, deleting a field without synchronization, omitting a rationale from the non-obligation
registry, or overlap between the two tables all fail immediately.

### Four Additional Contract Defects in the Proof Layer

The following findings come from analysis of the proof layer. They are independent of the
entry-point divergence problem, but all belong to the class of “stage contracts are not enforced.”

**(a) Layer order is declared only in documentation; the `equivalence` layer is not in the
pipeline.**

`src/frontend/core/sema/layers/README.md` describes the actual call order of
`checker.rs::check_module_impl` (positioned by function name/driver point, with line numbers taken
from the current tree):

| Actual Order | Call Site                                                                                                                                                                                                                        | Corresponding Layer |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1            | Refinement-walk driver `predicate::check_predicate` (two sites: `revalidate_refined` carries the E2030 interpretation; `judge_refined_obligation` is the sole decision unit shared by call-site and return-position obligations) | `predicate.rs`      |
| 2            | `termination::TerminationChecker::check_module`                                                                                                                                                                                  | `termination.rs`    |
| 3            | `ownership::check_ownership`                                                                                                                                                                                                     | `ownership.rs`      |
| 4            | Type-constraint solving `env.solver().solve()` (not in `layers/`)                                                                                                                                                                | —                   |
| —            | `equivalence::check_type_equivalence` — **zero calls in `checker.rs`** (narrowed to `pub(crate)` in P10 S5)                                                                                                                      | `equivalence.rs`    |

The layer-number labels (`equivalence.rs` = 0, `ownership.rs` = 1, `predicate.rs` = 3) exist only in
each module's own header comments and do not correspond to the call order. The README has no “number
→ invocation point” mapping.

`equivalence` is used only by `inference/assignment.rs:17` as an `is_subtype` utility and has no
relationship to `ProofResult`. At the same time, **there is no short-circuiting
whatsoever**—`check_module_impl` adds termination errors one by one and then continues. “A lower
layer's failure prevents an upper layer from running” is not a fact.

**(b) The SMT backend has three acquisition strategies and two failure philosophies.**

> **Review note (2026-10-07)**: hard-failure panic was eliminated by P3 3.3.1 (the SOLVER slot was
> made optional, and a missing solver conservatively degrades to `SMTResult::Unknown`); “silent
> skipping (no injection)” was supplemented with a W1081 signal by 3.4.2. Unification of the three
> forms is implemented as a **solver singleton**. The actual fix location is `proof/smt/backend.rs`
> (a new process-wide shared singleton + `with_shared_solver` closure API). The wording in the 02
> change list—`default_solver() → &'static`—is superseded by the solver-singleton formulation (a
> bare `&'static` reference is infeasible: `dyn Solver` is not `Sync`).

| Consumer                                                                                   | Acquisition Strategy                                     | When the Solver Is Unavailable                             |
| ------------------------------------------------------------------------------------------ | -------------------------------------------------------- | ---------------------------------------------------------- |
| `predicate.rs:34-36`                                                                       | Global `static SOLVER: LazyLock<Mutex<Box<dyn Solver>>>` | **`.expect("Z3 solver initialization failed…")` → panic**  |
| `termination.rs` (injected through `check_module_impl`, originally `checker.rs:1265-1268`) | Injected during construction through `with_solver_owned` | `None` → **silently skipped** (not injected)               |
| `ownership.rs:627` (back-edge-cut decision)                                                | Calls `default_solver()` **on every invocation**         | `None => return false` (`629`) → conservatively do not cut |

The comment at `predicate.rs:31-32` explicitly chooses hard failure: “Initialization failure remains
a **hard failure**: softening it would misdiagnose ‘Z3 is not installed’ as ‘the constraint exceeds
the solver kernel's capabilities.’” In contrast, the contract documentation at `backend.rs:60` says:
“`None`: the backend is unavailable……**the caller should degrade conservatively**.” **Two
philosophies coexist in the same codebase, and the hard-failure path panics instead of returning an
error.**

**(c) Every back-edge decision creates a new Z3 context, making the cache effectively useless.**
`ownership.rs:627` calls `default_solver()` on the hot path of the back-edge-cut decision.
Meanwhile, `src/frontend/core/sema/proof/smt/backend.rs:67-72`:

```rust
pub fn default_solver() -> Option<Box<dyn Solver>> {
    match super::z3_backend::Z3Backend::new() {
        Ok(b) => Some(Box::new(b)),
        Err(_) => None,
    }
}
```

**This is a factory function, not a singleton**—every call performs `Z3Backend::new()`, creating a
new Z3 context. The `Z3Backend` cache field (`proof/smt/z3_backend.rs:26`,
`cache: RefCell<HashMap<u64, SMTResult>>`) is **instance-local**, while the documentation comment at
`z3_backend.rs:17` claims that “SMT query results are cached in `cache`.” Since it is not shared
across calls ⇒ **the cache never hits in this invocation mode**.

(For comparison, the `LazyLock` at `predicate.rs:34-36` is indeed a singleton. The same backend has
two lifecycle strategies.)

**(d) The checker silently degrades, and the comment does not match actual behavior.** The two
`body_checker` fallbacks in `check_module_impl` (originally `checker.rs:1283-1287` and `1289-1293`):

```rust
let ledger = self.body_checker.as_ref()
    .map(|bc| bc.var_type_ledger().clone())
    .unwrap_or_default();          // body_checker is None → empty type ledger
let call_ownership = self.body_checker.as_ref()
    .map(|bc| bc.call_ownership.clone())
    .unwrap_or_default();          // body_checker is None → empty call ownership table
```

When `body_checker` is `None`, ownership checking receives an **empty type ledger and empty call
table** and proceeds normally—ownership analysis degenerates into “nothing conflicts,” **with no
warning whatsoever.** Recommended handling: record a warning-level diagnostic, or at least leave a
trace in the obligations ledger.

The comment in `check_module_impl` says termination checking runs “after type checking and before
constraint solving.” In reality, `self.env.solver().solve()` runs after it (originally
`checker.rs:1320`; termination originally `:1256`, ownership originally `:1296`)—**the comment's
“before” actually means “after two layers.”**

### Current wasm State: The shim Crate Carries the Target, and the Branches in 29 Files Are Load-Bearing

The wasm target **has been built and is built in CI**. The `cdylib` is not in the main crate but in
a separate shim crate.

| Fact                                                                                        | Evidence                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The main crate provides only `rlib`                                                         | `Cargo.toml:29-31`                                                                                                                                                                                                                                                                                     |
| **The shim crate provides `cdylib` + `wasm-bindgen`**                                       | `wasm/Cargo.toml:10-11` (`crate-type = ["cdylib"]`), `wasm/Cargo.toml:18` (`wasm-bindgen = "0.2"`)                                                                                                                                                                                                     |
| The shim depends on the main crate's rlib as a library                                      | `wasm/Cargo.toml:17`, `yaoxiang = { path = "..", default-features = false }`                                                                                                                                                                                                                           |
| The main crate has a wasm-target dependency section                                         | `Cargo.toml:139-140`, `[target.'cfg(target_arch = "wasm32")'.dependencies]` / `web-time = "1"` (`Cargo.toml:131-137` is the corresponding non-wasm section: tokio/ureq/tempfile)                                                                                                                       |
| The shim directory is excluded from the main workspace                                      | `Cargo.toml:3`, `exclude = ["wasm", ...]`                                                                                                                                                                                                                                                              |
| **CI contains 4 wasm builds**                                                               | `_build-wasm.yml` (reusable workflow, `:77`, `wasm-pack build --target web --out-name yaoxiang`); callers `dist-release.yml:267-273` (artifact `yaoxiang-wasm`), `docs-deploy.yml:23-56` (unpacked into `docs/src/.vitepress/public/wasm`, i.e. the playground), and `nightly.yml:110-114`             |
| The Z3 wasm static library is prebuilt by Emscripten and published in the `z3-wasm` Release | `_build-z3-wasm.yml` (the build and publication rationale is documented starting at `:12`); consumer `_build-wasm.yml:43` downloads the fixed URL `z3-wasm-4.16.0.tar.gz`; **a failed download is a hard error** (`:50` emits `::error::` and aborts, see #435), no longer a warning-level degradation |
| **29 files** contain the literal `wasm32`                                                   | **22** contain actual `#[cfg(...)]` attributes, while the other 7 mention it only in documentation; see the “F2 Assessment” section of `06-cleanup-inventory.md` for the complete list and per-item assessment                                                                                         |
| `orchestrator.rs` contains 16 occurrences                                                   | 10 attributes (4 positive + 6 negative) + 6 comments                                                                                                                                                                                                                                                   |
| `src/lib.rs` contains 11 occurrences                                                        | All are attributes (`28/31/33/47/145/147/151/170/187/196/269`)                                                                                                                                                                                                                                         |

**Conclusion: the `#[cfg(target_arch = "wasm32")]` branches in these 29 files are load-bearing.**
They determine which main-crate APIs `wasm/src/lib.rs` (152 lines) can call under the wasm target.
`src/lib.rs:151/170/187` completely gate off `run_file` / `run_project` / `build_bytecode` (all
three require `std::fs`), while the shim follows a different path.

**This directly introduces a fact relevant to this document**: the playground entry point
`compile_playground` in `wasm/src/lib.rs` (`:84`) constructs `Program { kind: WasmPlayground }` and
passes it to `Driver::run` (the JS-side entry point `run_code`, `:122`)—the **single-file path**.
Therefore:

| Path Consuming `proof_calls`                              | Does It Execute Proof Functions? |
| --------------------------------------------------------- | -------------------------------- |
| Single-file CLI (`run_file` in `src/lib.rs`, `:152`)      | **Yes**                          |
| wasm playground (`run_code` in `wasm/src/lib.rs`, `:122`) | **Yes**                          |
| `build_bytecode` (`src/lib.rs`, `:188`)                   | **Yes**                          |
| Multi-file `run` (`compile_project`)                      | **No**                           |
| `check` (`check_project`)                                 | **No**                           |
| In-project LSP (`analyze_source_in_project`)              | **No**                           |

In other words: **the existence of `wasm/` changes “proof_execution has only one consumer” into “it
has three,” but all three are on the single-file side.** This path is covered by
`ProgramKind::WasmPlayground` (`src/driver/program.rs:31`), which shares the single-file stage table
with `SingleFile` (`:135`).

(Cleanup scope—which of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative) are
unreachable in playground scenarios—is assigned to the “F2 Assessment” section of
`06-cleanup-inventory.md`: four wasm arms are unreachable at playground runtime but load-bearing at
compile time; the six `not(wasm32)` arms are load-bearing across the three native stage tables;
there is no low-risk item that can be deleted directly. The wasm target has been built, so these
branches are not an open question.)

---

## Target Design

### 1. Stage Model: The `Stage` Enum (Exhaustive, with No Runtime Registration)

**Core constraint: `Stage` must be a compile-time-exhaustive enum; runtime registration is
forbidden.** The reason is that Rust's exhaustive `match` can enforce at compile time that “a new
stage must be handled by the orchestration layer”—exactly the mechanism already proven effective by
the opcode table in RFC-039 routing table B.

```rust
// src/driver/stage.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    VendorConsistency,  // Vendor consistency verification          Project
    Discovery,          // File discovery                            Project
    Parsing,            // Lexing + parsing                          PerModule
    Registry,           // Module registry construction              Project
    RoleClassification, // Role classification (Script/Bin/…)        Project
    Typecheck,          // Type checking (including embedded proof layer) PerModule
    DeadCodeAnalysis,   // Dead-code-family analysis                 Project
    ProofExecution,     // Compile-time execution of proof functions  PerModule
    GlobalSlotAlloc,    // Global slot allocation                    Project
    IrGeneration,       // AST → ModuleIR                            PerModule
    Monomorphization,   // Monomorphization                          Project
    Linking,            // Cross-module linking / IR merging         Project
}

impl Stage {
    /// All stages. When a variant is added, this array and dispatch's exhaustive match will fail to compile.
    pub const ALL: &'static [Stage] = &[ /* All 12, in topological order */ ];

    pub fn scope(self) -> StageScope {
        match self { /* PerModule / Project */ }
    }
}

pub enum StageScope { PerModule, Project }
```

**Purpose of `StageScope`**: `PerModule` (“run once per compilation unit”) and `Project` (“run once
per project”) turn “which stages must run per module and which must run once per project” into a
type-level fact. Stages with `Project` scope are structurally guaranteed by `dispatch` to run
exactly once. This eliminates questions such as “should `allocate_global_slots` be called once per
file?” that currently require human reasoning in `orchestrator.rs`.

**The stage table is ordered topologically, not alphabetically**, because failure propagation
depends on that order.

#### Correction of Stage Ordering Based on the Data Flow

**The order is determined by the data flow**:

1. **`Parsing` comes before `Registry` / `RoleClassification`**: signature collection
   (`extract_module_info`) and `ast_has_main` both consume AST products. Hiding parsing inside the
   Registry arm would make the stage table lie about the data flow, and multi-file parsing would
   change from one pass to two. Parse failures follow rust-style collection semantics: the Check
   path degrades to per-file diagnostic collection, and a malformed file exits the compilation unit
   (it does not enter the registry, so importers report E5001); the MultiFile path retains hard
   abort semantics (under FailFast, a malformed file cannot produce IR; this is the correct
   semantics and a long-standing pinned decision).
2. **`Monomorphization` comes after `IrGeneration`**: monomorphization consumes IR products
   (`Monomorphizer::monomorphize(&ir, …)`, pipeline.rs).
3. **The Check form follows the `Stage::ALL` topological order**: dead-code analysis runs **before**
   proof (there is no data dependency between them, and the diagnostic sets are identical—C2 set
   semantics; only intra-file diagnostic ordering is normalized). The single-file path embeds
   dead-code analysis in typecheck and runs it before proof, which is already within the ALL order.
4. **The Check form has 16 data-dependency edges**: `RoleClassification` consumes Discovery's
   `used_by` edge set, and `DeadCodeAnalysis` consumes Discovery's W1006 shadowing events. E3020
   entry validation is in the `RoleClassification` arm (Check has no Linking stage, so the arm
   holding surfaces and the AST performs validation). Intra-file diagnostic order = stage
   topological order (E3020 → typecheck → W1006/W1003/dead code → proof); the diagnostic set is
   unchanged (C2).

### 2. Obligations Ledger: `Obligations` + `assert_drained()`

**Design goal**: turn “a field was produced but nobody consumed it” from an undetectable condition
into a fact that can be asserted at compile time or test time. RFC-039 already identifies this as
“the highest-value item.”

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
    // ... remaining span-keyed fields
}

impl Obligations {
    /// Settlement: called once at the end of the stage table.
    /// Each unconsumed field produces one W-level diagnostic (by default) or a hard error (in strict mode).
    pub fn assert_drained(&self) -> Vec<Diagnostic>;
}
```

**Settlement semantics (three tiers)**:

| Situation                                       | Criterion                                                                         | Disposition                                                                                           |
| ----------------------------------------------- | --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| The obligation is read by its declared consumer | The corresponding field in `Obligations` is `take()`n / marked consumed           | Pass                                                                                                  |
| The obligation is non-empty but has no consumer | The field is non-empty + the consumer stage has run + there is no delivery marker | Emit `W1090` (**emission severity `E`**; the code number remains in the W family, as described below) |
| The obligation is empty                         | The field is empty                                                                | Pass (no consumption required)                                                                        |

**The emission severity is `E`** (from 4.3.2 onward): fixing obligation discard **changes the
diagnostic set**, while the C2 criterion requires that “the diagnostic sets of the entry points be
identical.” The plan was to observe at W level first, verify that the criteria remained usable, and
then raise it to E, avoiding a sudden flood of previously silent `Unproven` diagnostics from
`yaoxiang check`. The code number remains in the W family (`src/util/diagnostic/codes/w1xxx.rs`);
the severity is explicitly set to `Severity::Error` at the settlement point. See “Implementation
Points” S4.

**`assert_drained()` has exactly one call site**: `Driver::run`, at the end of the stage table and
before producing `CompilationResult`.

**Companion static gate**: RFC-039 proposed `scripts/ci/check-obligations.py` (a field appearing at
least twice but with no read in a third file causes failure). `assert_drained()` is a **runtime**
gate, while the script is a **static** gate; the two are complementary, and both are required.

#### Implemented Form of the Obligations Ledger (`Obligations` / `assert_drained`)

**The implementation artifacts, measured figures, and 4.3.2 interface** correspond item by item to
code file:line (implementation commit `1941cc47a`, verification tree `99079bc52`). It is also the
**third** of the three places that enforce “no silence” (the other two are the audit surface and the
static gate).

**I. Implementation artifacts (file:line)**

- Ledger `src/driver/obligations.rs`: 13-entry obligation inventory `INVENTORY` (201; field
  name/consumer stage/red-list status), **non-obligation field registry `NON_OBLIGATION_FIELDS`
  (175; 9 entries with rationales)**, delivery-marker ledger `DeliveryLedger`, pure settlement
  function `settle_obligations` (577), external emission `emit_obligation_diagnostics` (654),
  non-consumer gating `consumer_visible_unit` (538), skip criterion `consumer_stage_skipped` (549),
  IrGeneration delivery set `IR_GENERATION_DELIVERED` (285), and W1090 code-string constant
  `OBLIGATION_UNDRAINED_CODE`.
- **Sole settlement point**: at the end of the `Driver::run` stage table, before `into_outcome()`
  produces `CompilationResult`—`src/driver/mod.rs:110` (`State::assert_drained`,
  obligations.rs:570). The early-return path of `Aggregation::FailFast` is settled as well (the
  ledger must balance).
- **Seven delivery points** (one per arm; removing any one makes runtime W1090 fire): ProofExecution
  `src/driver/arms.rs:554` (`proof_calls()` is the sole externally visible read path for this
  obligation from `TypeCheckResult`, `types.rs:170`); IrGeneration `arms.rs:672` (Check) / `:726`
  (Embedded) / `:781` (SingleFile·WasmPlayground) / `:842` (MultiFile)—four instances of the same
  delivery point: `AstToIrGenerator::new_with_type_result` / `middle::generate_ir_with_context`;
  Monomorphization `arms.rs:936` (single-file direct request-table read) / `:1221` (MultiFile·Check:
  aggregated by the Linking arm, with `driver/helpers.rs:295` reading each unit's
  `instantiation_requests`).
- Audit surface: `DriverOutcome.obligations` (`src/driver/state.rs:73`) =
  `ObligationSettlement{ findings, pairs, empty, consumer_stage_absent, consumer_stage_skipped, delivered, drained_kinds, emitted }`;
  the conservation equation
  `pairs = empty + consumer_stage_absent + consumer_stage_skipped + delivered + findings.len()` is
  pinned by tests.
- Diagnostic code: W1090 is registered at `src/util/diagnostic/codes/w1xxx.rs:32`
  (`span_exempt=true`; the rationale is written above the entry at `:26-31`—settlement granularity
  is “unit × obligation,” with no user-identifiable source location, so no dummy span is inserted);
  six-language message text is in `locales/*.json`. **Emission severity**: from 4.3.2 onward it is
  **error** (same code promoted to E, described in the third section)—determined by the explicit
  `.severity(Severity::Error)` in `to_diagnostic` (obligations.rs:444). The code number remains in
  the W family.
- Static gate: `scripts/ci/check-obligations.py`; the new CI job `obligations`
  (`.github/workflows/ci.yml:140-155`, including `--selftest`).

**II. Cell-by-cell implementation of the three-tier table + two additional tiers**

| Situation in the Three-Tier Table Above         | Implementation Criterion                                                                                                       | Code                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ---------------------- |
| The obligation is read by its declared consumer | **A delivery marker exists** (the correspondence between marker and real read is reconciled by the static gate; see section V) | obligations.rs:618-623 |
| The obligation is non-empty but has no consumer | Non-empty + consumer stage has run + no marker → W1090 (**error level**, see section III)                                      | obligations.rs:624-630 |
| The obligation is empty                         | `Obligation::is_produced` checks each field for emptiness → pass                                                               | obligations.rs:587-591 |

Two **additional tiers** (user ruling on 2026-10-13; absent from the original sketch):

1. **S1**: the consumer stage is absent from this `ProgramKind`'s stage table → **not considered
   owed** (obligations.rs:593-597). Evidence: `LSP_STAGES` has no IrGeneration/Monomorphization
   (program.rs:112-119), and `EMBEDDED_STAGES` has no Monomorphization (121-126).
2. **Skip exemption**: the consumer stage is skipped because of `SkipReason::UpstreamFailed` /
   `ConfigDisabled` → not considered owed (obligations.rs:598-602). `NoObligations` does **not**
   grant an exemption—if an obligation is non-empty while that stage declares that it has no
   obligations, the ledger is unbalanced and must be reported.

**III. External-emission policy (ruling C) and the measured figures behind it**

**4.3.1 (observation period)**: this mechanism emits only **W-level** diagnostics (W1090); there is
**no strict switch**. **4.3.2 (terminal state, user ruling A on 2026-10-13)**: **the same code is
promoted to E**—the W1090 code number remains unchanged, but the emission severity is raised to
**error** (explicit `.severity(Severity::Error)`, `to_diagnostic` obligations.rs:444); **no new E
code is added** (two codes for the same fact would create parallel representations). **The promotion
changes only the emission severity, not the emission conditions.** This is a **D-class breaking item
under semantic-correction triage** (it changes externally observable behavior) and is recorded
faithfully: healthy programs emit nothing (no diagnostic is emitted when all obligations have
delivery markers), so existing corpora and user programs are unaffected (342/342 show “difference:
empty”); however, when a run actually hits an undelivered obligation, the diagnostic **counts toward
`error_count`, renders as `error[W1090]`, and produces a nonzero exit code**, unlike the earlier
“W-level does not block compilation” behavior. The coupling of code family and emission severity has
been registered in RFC-013's “Emission Channel” section (the code prefix determines only numbering
family; severity is explicitly determined by the construction site's severity). Mechanism facts
(measured): explicit `.severity()` determines severity; otherwise “a code beginning with `W` →
Warning” (`codes/builder.rs:186-203`). The registry's `ErrorCategory` does **not** participate in
severity determination. The exit code is determined by `(error_count, warning_count)`
(`util/diagnostic/command.rs:87`) and `--deny-warnings` (`src/main.rs:567-568`); **because of its
explicit error severity, W1090 flows through `error_count` (from 4.3.2 onward)**.

**Red-list fields do not enter the user-visible diagnostic stream** (captain ruling C on 2026-10-13;
the current red list is empty, as described in section IV). The reason is reproducible:

- Ruling A (emit red-list fields at W level) has a measured cost: `interface_impl_registry` is
  populated from typecheck's prebuilt table and is **always non-empty**, so the per-compilation
  output is a **constant signal** with no discriminating power. It would nevertheless break three
  existing external contracts: “zero diagnostics for clean programs / zero LSP diagnostics /
  `warning_count == 0`”. A measured `cargo test --lib --all-features` made **12 existing cases
  fail**, **8 of them in out-of-scope paths** (`orchestrator/tests/namespace_data_access.rs` ×5,
  `lsp/handlers/tests/diagnostics.rs` ×2, `util/diagnostic/tests/mod_tests.rs` ×1; the other 4 are
  under `src/driver/tests/`). The corpus baseline changed in 24/342 fixtures, and the only viable
  modification was “filter W1090 out of zero-diagnostic assertions,” which relaxes an existing
  criterion.
- Ruling B (downgrade to Info level) would still break 9/12 list-style assertions, and Info is not
  emitted according to the ruling's severity level.
- The measured result of ruling C: **zero changes to existing cases** and **zero changes to the
  corpus baseline** (342/342 show “difference: empty, behaviorally equivalent”). Runtime W1090
  becomes a **discriminating regression detector**—the healthy tree remains silent throughout, and
  removing any delivery marker makes it fire (a marker-removal mutation was performed for each of
  the three delivery points; CLI `check` emitted two `warning [W1090]` diagnostics when the
  Check-arm marker was removed).

The red list's “no silence” guarantee is provided by three mechanisms: ① the
`DriverOutcome.obligations.findings` audit surface (emitted on every run and including evidence
pointers); ② `check-obligations.py`, which prints the red list on every run (currently empty) and
performs stale-entry detection; ③ this section.

**IV. Current red-list state (cleanup closure) and implementation record for 3.4.4/3.4.5/3.4.9**

The red list went from 3 → **0**; all three cleanup tasks landed on 2026-10-13:

Note: the line anchors below record the file state as of **2026-10-22**. After P5 (2026-10-26) split
checker into `checker.rs` + `checker/{semantic_tokens,refinement,annotations}.rs`, the line numbers
in `checker.rs` shifted as a whole. The anchors below no longer correspond to the current file and
are retained only as historical citations.

- **3.4.4 `variant_ctor_calls` → delete the field**. Its declared responsibility (“IR generation
  produces CreateVariant”) is equivalently fulfilled by in-place shape detection on the IR side:
  `src/middle/core/ir_gen.rs:7448 fn detect_variant_ctor_call` (the same AST shape
  `FieldAccess{Call(Var)/Var}` + declaration order obtained from `sum_type_variants`), with the call
  site at `:7496` replacing the entire Call with `CreateVariant`. The function's documentation
  explicitly states that “span keys are unreliable across systems (the two ends assign different
  semantics to a Call node's span), so detection is performed in place”—**wiring up a consumer would
  reintroduce the already-fixed span-mismatch defect**. Deletion surface: the `types.rs` field, the
  collection at `checker.rs:1489-1493/:1565`, the collection chains in `inference/expressions.rs`
  and `inference/statements.rs`, and the `VariantCtorCall` structure in `environment.rs`;
  `infer_variant_ctor_call` type inference and all diagnostics remain **unchanged**.
- **3.4.5 `method_overload_ir_names` → delete the cross-stage mirror** (retained in the in-phase
  candidate-name table and `overload_resolutions`). All read/write points: written in-phase
  (`environment.rs:205-219`, registered in the same order as `method_overloads` → `checker.rs:972` →
  `inference/statements.rs:2871-2874` → `inference/expressions.rs:498`) and read in-phase (the
  decision point at `expressions.rs:4490-4550`; a unique match is written to `overload_resolutions`
  at `:4550`). What is deleted is the **zero-reader mirror** populated into `TypeCheckResult` at
  `checker.rs:1558`. Naming facts remain expressed at a single point: the candidate-name table
  (in-phase) + the span-keyed decision (cross-stage, `ir_gen.rs:380` construction, `:7632/:7705`
  consumption); the definition-side mangled name is computed independently by `method_def_ordinals`
  (`:1828`).

- **3.4.9 `interface_impl_registry` → reclassified as a tree-local fact** (user ruling A; see the
  reclassification record in this document's §Obligation Fields table). What is deleted is the
  documentation claim that it is “mirrored for consumption by middle/LSP” (`types.rs:47-48`); the
  field and its in-phase consumption are retained (`operator_interfaces.rs:623` operator query,
  seven constraint-solving queries in `inference/expressions.rs`, and the read-only accessor in
  `checker.rs:214-217`). Direct proof of zero cross-stage reads:
  `git grep -n 'interface_impl_registry' -- src/middle` → empty. **Why not wire up a consumer**: the
  table's contents are an environment mirror populated from typecheck's prebuilt table (always
  non-empty). If LSP genuinely needs it, it must be newly registered under 4.6.x; fabricating a
  consumer for a field that “does not require cross-stage consumption by design” would introduce a
  false obligation into the ledger.

After the red list reaches zero, **the field census is closed by “obligation inventory ∪
non-obligation field registry (`NON_OBLIGATION_FIELDS`, with rationales)”**—the reverse-containment
endpoint of gate criterion 1 protects this end to end (adding a field without registration /
deleting a field without synchronization both fail immediately). The red-list **mechanism** is
retained: gate criterion 4's stale-entry detection and the `--selftest` `stale-red-list` fixture
continue to cover its detection surface. Any future registration must go through an explicit ruling.

The synchronized policy is: obligation inventory 16 → **13** (`INVENTORY` / `Obligation::ALL` / this
document's §Obligation Fields table); the gate's `--selftest` now covers seven fixture classes
(including “unregistered field,” “stale anchor,” and “empty red list”), under
`tests/baselines/obligations-gate/{stale-manifest,stale-struct,stale-red-list,unregistered-field,stale-anchor}/`.

**V. Actual criteria of the static gate (9.2) (three hard criteria beyond the original sketch
sentence)**

1. **Three-way reconciliation + reverse containment (F2) + anchor validation (F1)**: the `INVENTORY`
   in `obligations.rs` ↔ the `TypeCheckResult` field definitions ↔ this document's “§Obligation
   Fields” table (including the table header's count declaration); any drift is a failure. In
   addition, the `TypeCheckResult` field set must be **exactly equal** to “obligation inventory ∪
   non-obligation registry (`NON_OBLIGATION_FIELDS`, with rationales)”—adding a field without
   registration, deleting a field without synchronization, omitting a non-obligation rationale, or
   overlap between the two tables all fail immediately.
2. **Read evidence**: every non-red-list obligation must have a real read in its **declared consumer
   file** (`.field_name` member access; comments/tests/strings do not count). This hard criterion
   makes the correspondence between “delivery marker” and “actual downstream read” enforceable—the
   main risk of mechanism A is precisely that the two drift apart.
3. **Delivery markers**: every non-red-list obligation must be marked at a delivery point;
   conversely, red-list entries must not be marked.
4. **Red-list stale-entry detection**: red-list fields must have zero real reads (growing a consumer
   is a failure), and every entry must carry an evidence pointer. There is also `--selftest`: it
   includes negative/positive fixtures, where negative cases must fail and positive cases must pass,
   proving that the detector is not idle.

**VI. Point-by-point deviations from the sketch above**

1. The sketch's `pub struct Obligations { …fields… }` **does not copy the fields one by one**: the
   obligation data remains owned by `TypeCheckResult`, while the ledger records only the
   “inventory + delivery markers + settlement conclusions.” The reason is that copying creates two
   sources of truth (the individual fields are produced by different places—the typecheck checker
   and the ownership layer—and would inevitably drift); the cross-layer data plane should not be
   duplicated into the orchestration layer either.
2. The sketch's `take()` / “mark consumed” **was not adopted**. It was replaced with `is_produced`
   emptiness checks + `DeliveryLedger` delivery markers. The reason is that an obligation and its
   product are the same data, and `take()` would remove what downstream code needs; moreover, 11
   IrGeneration obligations have the form “the entire `&TypeCheckResult` is handed to ir_gen,” so
   they cannot be taken field by field.
3. The sketch signature `pub fn assert_drained(&self) -> Vec<Diagnostic>` → the actual
   `State::assert_drained(&mut self)`: conclusions are written to `DriverOutcome.obligations`, and
   diagnostics are routed by `ProgramKind`: Check/Lsp use the per-file collection channel; other
   forms are routed by **severity** (from 4.3.2 onward, W1090 is E-level)—the single-file path uses
   `PipelineError::TypeCheck` (the emission arm at obligations.rs:654), while multi-file/embedded
   forms record an `OrchestratorError` failure (otherwise `result.errors` would have no consumer).
   The reason is that returning `Vec<Diagnostic>` would lose form-based routing—Check diagnostics
   must retain per-file attribution.
4. The first tier's criterion changed from “the obligation is read by its declared consumer” to “a
   delivery marker exists”; the “marker ↔ real read” correspondence is delegated to the static gate
   (section V, criterion 2).
5. The second tier's “promote to E level in strict mode” **does not use a strict switch**. It was
   changed to **4.3.2 same-code promotion to E** (it is promoted even without a strict switch
   because zero emission in the healthy state is sufficiently safe, R4).
6. The static-gate criterion was upgraded from “a field appears at least twice but has no read in a
   third file” to the four criteria in section V.
7. The two additional tiers absent from the sketch (S1 and skip exemption) are described in section
   II.
8. The single unit-test name `test_obligations_drained` mentioned in the S1/S4 table was actually
   implemented as **20 cases** in `src/driver/tests/obligations.rs` (first an `#[ignore]` skeleton,
   then turned green; the red state is archived: removing the sole settlement point yields
   `pairs: 0` and 6 failures). The S1/S4 rows have been synchronized with the actual file.

**VII. Implementation record for 4.3.2 (severity assignment + gate hardening)**

- **Inputs for field-by-field review**: `ObligationSettlement.drained_kinds` (the obligation kinds
  actually drained in the run, available per run) and the five counts (the conservation equation in
  section II); together with the audit-surface `findings`, these provide the fact of “whether this
  field has ever been consumed by any entry point.”
- **Severity: same-code promotion to E has landed** (user ruling A on 2026-10-13; see the
  terminal-state registration in section III). Implementation: `to_diagnostic` explicitly calls
  `.severity(Severity::Error)`; the emission arm routes by severity to the error channel. Mutation
  evidence: removing any delivery marker causes that form of compilation to fail, and `check`
  returns a nonzero exit code (`error [W1090]`); after restoration, the healthy state emits nothing
  (corpus 342/342 unchanged). Locale messages now state “W-family code, emission severity is error”
  in all six languages.
- **Gate-hardening items (F1/F2, both landed)**:
  - **F1/R2 anchor validation**: the gate now parses `file:line` anchors in **non-obligation
    registration rationales and red-list evidence**, and validates that “the file can be located
    uniquely + the line number is in range + the symbol immediately following the anchor really
    appears in the anchored file”; an anchor pointing to a nonexistent symbol fails. It includes a
    negative fixture at `tests/baselines/obligations-gate/stale-anchor/` (one nonexistent symbol and
    one out-of-range line number). The red list is currently empty, so the criterion's actual
    landing points are **non-obligation registrations** and future evidence pointers (the same code
    path).
  - **F2/R3 reverse containment**: the gate outputs “`TypeCheckResult` field count − obligation
    count − non-obligation registration count = difference”; a nonzero difference fails. It includes
    a negative fixture at `unregistered-field/` (a new struct field that was not registered).
- **Informational item F3**: the `SkipReason::UpstreamFailed` exemption is unreachable through real
  entry points (a unit whose typecheck failed does not retain a `type_result`, so the obligations do
  not exist in the first place); this tier's semantics are pinned by a synthetic `State` case, while
  real end-to-end coverage only includes `ConfigDisabled` (t3 T06).

**VIII. Closure of 4.3 secondary tasks (red-list cleanup + terminal E-level obligation
diagnostics)**

**8.1 Three-round implementation timeline** (corresponding item by item to code file:line; this
round only records conclusions and does not change code):

| Round                     | Conclusion                                                                                                                                                                              | Code Anchor                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 4.3.1 ledger launch       | `State::assert_drained()` as the sole settlement point; 13-entry obligation inventory + delivery markers + three-tier settlement; audit surface `DriverOutcome.obligations`             | Call site `src/driver/mod.rs:110`; settlement `src/driver/obligations.rs:577`; emission `:654`; seven delivery markers `src/driver/arms.rs:554/:672/:726/:781/:842/:936/:1221`                                                                                                                                                                                                                                                                                               |
| 3.4.4 cleanup             | `variant_ctor_calls` field deleted—its declared responsibility is equivalently fulfilled by in-place shape detection on the IR side                                                     | `src/middle/core/ir_gen.rs:7448` (`detect_variant_ctor_call`), `:7496` (call site)                                                                                                                                                                                                                                                                                                                                                                                           |
| 3.4.5 cleanup             | `method_overload_ir_names` cross-stage mirror deleted (in-phase candidate-name table + `overload_resolutions` retained)                                                                 | Decision consumer `ir_gen.rs:380/:7632/:7705`; definition-side `method_def_ordinals` `:1828`                                                                                                                                                                                                                                                                                                                                                                                 |
| 3.4.9 cleanup             | `interface_impl_registry` reclassified as a **tree-local fact**: delete the “mirror for middle/LSP consumption” claim, retain in-phase consumption; obligations 14 → 13, red list 1 → 0 | Declaration carrier `src/frontend/core/sema/types.rs:52` (field declaration; its doc comment is at `:47-51` in the same file, rewritten under ruling A); in-phase consumption `src/frontend/core/sema/operator_interfaces.rs:623`, seven locations in `src/frontend/core/sema/inference/expressions.rs` (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), `src/frontend/core/sema/checker.rs:214` (read-only accessor `:214-217`); registration `src/driver/obligations.rs:150` |
| 4.3.2 severity assignment | **Same-code promotion to E**: explicit `.severity(Severity::Error)`; the code number remains W1090; emission is routed by severity to the error channel (first failure takes priority)  | `src/driver/obligations.rs:450` (severity), `:676-699` (E-level arm); code-family/severity decoupling is registered in `src/util/diagnostic/codes/w1xxx.rs:26-36`                                                                                                                                                                                                                                                                                                            |

**8.2 Closure conclusions**

- **Red list reduced to zero**: the number of entries in `INVENTORY`
  (`src/driver/obligations.rs:201`) whose `red_list` is `Some` = **0**
  (`git grep -c 'red_list: Some' -- src/driver/obligations.rs` → 0). The **mechanism is retained**:
  `RedListEntry` (`:120`), `Obligation::red_list()`, gate criterion 4's stale-entry detection, and
  the `stale-red-list` fixture. The gate reports “red list: 0 entries—cleanup complete.”
- **Terminal obligation-diagnostic severity is E**: the **code number and W-family membership of
  `W1090` remain unchanged**, while the emission severity is **error** (settlement rules are in §2
  of this document). This is a **D-class breaking item under semantic-correction triage** (it
  changes externally observable behavior) and is registered in both the third section of this
  section and RFC-013's “Emission Channel.” **Zero emission in the healthy state ⇒ no impact on
  existing corpora or user programs** (corpus 342/342 shows “difference: empty,” with zero
  IR-snapshot drift; t11 independently verified it and t12's review rechecked it).
- **Field census closed**: the `TypeCheckResult` field set = obligation inventory ∪ non-obligation
  registry (8 entries, `src/driver/obligations.rs:150`, each with a measured consumption-surface
  rationale); gate F2 explicitly outputs the difference (currently `21 - 13 - 8 = 0`).
- **No unimplemented promises are retained**: all hardening items in this section have landed
  (F1/F2/F4/F5; see sections V, VII, and VIII). The only two remaining open items are the **known
  boundary** in 8.4 and t7 F5, which has been converted to an issue; neither is an unimplemented
  criterion of this mechanism.

**8.3 Disposition status found by each round's acceptance/review** (explicitly identified):

| Source        | Finding                                                                                                                                                                              | Status                                                                                                                                                                                                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| t3 F1 / t4 R2 | Red-list evidence is a plain-text pointer, so it can become silently stale if the alternative consumer is removed                                                                    | **Landed**: gate F1 anchor validation (uniquely locatable file + line in range + symbol anchor, `scripts/ci/check-obligations.py:251`); negative fixture `tests/baselines/obligations-gate/stale-anchor/`                                                                             |
| t3 F2 / t4 R3 | Gate criterion 1 lacked reverse containment, so adding an unregistered field silently passed                                                                                         | **Landed**: F2 explicitly outputs the difference (`:577`) + F4 reconciles definition lines (`:455`) + F5 reconciles ranges; negative fixture `unregistered-field/`                                                                                                                    |
| t4 R4         | The W-only and E-promotion policies were not registered                                                                                                                              | **Landed**: section III/VII of this section + RFC-013's “Emission Channel” + W1090 help and error-output examples in all six `locales/*.json` files                                                                                                                                   |
| t7 F5         | Dead-code analysis miscounts references to overloaded methods, producing false W1005 reports for legal overloads                                                                     | **Converted to issue `#450`** (correct reference-pool implementation); out of scope for this document                                                                                                                                                                                 |
| t11 F7        | Under the gate's `--root` mode, F1 does not cover anchor promises in module-header prose comments                                                                                    | **Known boundary** (see 8.4)                                                                                                                                                                                                                                                          |
| t11 F8        | Validator-tool self-record: mutation-driven runs once wrote into the main repository (immediately cleared with `git restore`; output from affected rounds was invalidated and rerun) | **Informational** (not a deliverable defect)                                                                                                                                                                                                                                          |
| t11 F9        | A dirty main-repository intermediate state (unstaged files made this document's table header differ from `INVENTORY`) caused the gate to fail                                        | **Informational / resolved**: the frozen commit passes self-consistently; “committing an intermediate state directly fails the gate” is precisely F2/F4's intended behavior                                                                                                           |
| t12 F12-1     | This document described the struct range as `16-73`, while the actual range was `16-76` (t9 added three comment lines without mechanical reconciliation)                             | **Landed + mechanized**: the range was corrected to `16-76`, and gate **F5** was added (range anchors; an incorrect range fails); related numbers were grep-aligned (`17 → 20 cases`, `16 span-keyed fields` → 13)                                                                    |
| t12 F12-2     | Settlement in the multi-file form once overwrote the first failure (a type error in `zzz.yx` was hidden by W1090)                                                                    | **Fixed** (the captain amended the commit message to document this): the `failure.is_none()` guard at `src/driver/obligations.rs:686`; the regression is caught by the **existing pinned case** `test_driver_run_multi_file_proof_error_yields_to_typecheck_error`, not by a new test |

**8.4 Known boundaries (registered items, not unimplemented promises)**

- **F1's scan surface**: anchor validation covers only the text of **registered
  entries**—non-obligation registration rationales (`NON_OBLIGATION_FIELDS`) and red-list evidence.
  **`file:line` promises in module-header prose comments are outside the scan surface** (currently
  no registered entry is affected). If an anchor promise is written in a module header in the
  future, it must either be covered by **manual review** or F1's scan surface must be expanded; the
  two alternatives must be chosen explicitly, with no default assumption that nobody is responsible.
- **The static gate's boundary**: set-level validation of delivery markers occurs on the static side
  (criterion 3), while removal of an individual arm is covered by **runtime settlement**—static +
  runtime dual-layer enforcement is the intended design, not a gap (t11's M11A/M11B/M11C mutation
  verification ran in both directions).

#### Implemented Form of Cross-Layer Contract Keys (`PlanId`)

The two span-keyed obligations (`release_plan` / `overload_resolutions`) have been changed, as
required by RFC-039, from **span-keyed** to **structural-identity-keyed** (`PlanId`). The following
records the implemented form, criteria, classification basis, and known boundaries. The definition
lines are still reconciled by gate **F4** (the line numbers in the two rows above reflect the
current code facts).

**I. Implemented form (carrier choice A: `PlanId`)**

The key is a **structural identity** carried with the AST node, no longer relying on the positional
coincidence of two independently computed spans: `PlanId` (`src/util/plan_id.rs`, a monotonic `u32`,
unique within a compilation unit, with `UNPLANNED = u32::MAX` representing synthesized nodes outside
the parser) is issued by the **sole allocator**, `ParserState::alloc_plan_id`. There are two
carriers: `Stmt.plan_id` (statement identity → release-plan ownership and consumption) and
`Expr::Call.plan_id` (call-site identity → production and consumption of overload decisions).
`Expr::call` is the repository's sole call-expression constructor; synthesized calls outside the
parser are always recorded as `UNPLANNED` (**not consumable**, see section II).

- `release_plan`: `drops` is a `HashMap<PlanId, Vec<String>>` (`layers/ownership.rs`), and the sole
  consumption entry point is `ReleasePlan::consume(stmt)`—**reading and accounting occur in the same
  call**; `ir_gen.rs:360` reads it, and `:3103` uses it. Statement identity is provided by
  `walk_stmt`'s set/restore operations + the CFG-node-to-statement-identity table; a scope-exit Drop
  belongs to the last statement in that scope.
- `overload_resolutions`: `OverloadResolutions` (the table and consumption ledger are **one
  object**), produced at `inference/expressions.rs:4550` (written by call-point `PlanId`; dispatch
  passes it through from destructuring `Expr::Call { plan_id }`), and consumed at `ir_gen.rs:7697`
  (with bindings) / `:7772` (without bindings) through `OverloadResolutions::get` (a hit is
  recorded).

**II. Required-consumption settlement (reuse the 4.3 ledger; do not create a second system)**: the
consumption ledger is a **single implementation**, `ConsumptionLedger<K>`
(`src/util/consumption.rs`), with one instance in each of the two tables. When `generate_module_ir`
returns successfully, the **same point** marks both ledgers as having “completed a full run”
(`ir_gen.rs:1095` for the release plan / `:1097` for overload decisions). The three-state mapping is
unique (`consumption_state` in `src/driver/obligations.rs`), and the sole settlement point connects
one row for each of the two obligations—a nonempty difference produces an **E-level W1090**
(same-code promotion to E, as described in section III). The exemption criterion is attached to the
**ledger's own completion marker** (not to whether `unit.ir` exists), so the Check form's
consumption of the IR product does not constitute an exemption.

**III. Semantic-correction triage classification basis (Class C, red before green)**: the form
`Type.method(positional argument, name = value)` previously **silently returned the wrong answer**
(measured: `r: Int = t.pick(1, a = 2)` compiled cleanly and printed `1` rather than `20`—the
selected decision was discarded, and control fell back to the last binding in definition order).
After the change, the same program fails at compile time with
`error [W1090] ... produced key was not consumed`. The fix deliberately **fails loudly** rather than
“putting the decided name into the call with named arguments”: the latter would lose the named
argument and merely replace one form of silence with another (terminal semantics are described in
issue #452). In addition, a `Drop` instruction is a no-op in the interpreter
(`src/backends/interpreter/executor/ops/control.rs`; the wildcard arm only calls `advance()`), so
migrating the release-plan keys does not change runtime behavior—the 342-corpus differential
producing an empty result is empirical evidence of this.

**IV. Criteria and evidence**: the consumption criterion follows the same shape as
`test_release_plan_spans_consumed` (settled by `PlanId`), with the addition of
`test_overload_resolutions_consumed` (per-file lex→parse→typecheck→ir_gen over the corpus; **the
difference must be empty + an evidence-surface floor**: number of files that produced decisions
`≥ 1`, number of genuinely consumed entries `≥ 2`, no allowlist). Nine pinned cases covering the
decision shapes are in `src/frontend/core/sema/tests/overload_resolutions.rs` (expected return /
positional argument / binding in the type body / `?` operand / purely named / positional + named /
ambiguity / variant construction / unallocated identity). Mutation-driven verification: shifting a
consumption key by one position turns the criterion red + produces a real-program `error [W1090]` +
causes a corpus-gate difference; restoring it returns the tree to green. Gate figures:
`check-obligations.py` PASS, corpus differential empty across 342 entries, `cargo test --lib` 2712
passed / 0 failed, with zero IR-snapshot drift.

**V. Known boundary (registered item, not an unimplemented promise)**: the **unbound consumption
point** at `ir_gen.rs:7766-7790` is **unreachable under the current corpus and test surface**
(method declarations uniformly use `register_type_bindings` and therefore take the bound consumption
path), so the keying correctness of that branch has **no red state that could falsify it**. The
reason for retaining it is that it is the symmetric counterpart to the bound path; deleting it would
rewrite the form “a method call without `type_bindings`” into silence. This is registered by
independent verification (t5 F-1) and review (t6 F2); **no new task is opened**.

### 3. Unified Driver: A Single `dispatch`

```rust
// src/driver/program.rs
pub enum ProgramKind {
    SingleFile,        // Pipeline::run / run_file / build_bytecode
    MultiFile,         // compile_project
    Check,             // check_project / check_files_with_diagnostics
    Lsp,               // analyze_source_in_project (LSP within a project; results filtered to the target file)
    Embedded,          // compile_embedded_module (embedded std)
    WasmPlayground,    // compile_playground in wasm/src/lib.rs — the fourth caller of the single-file path
}

pub enum Aggregation { FailFast, CollectAll }

pub struct Program {
    pub kind: ProgramKind,
    pub units: Vec<Unit>,
    /// May only be one of the 6 predefined combinations from ProgramKind::stages()
    pub stages: &'static [Stage],
    pub aggregation: Aggregation,
    pub config: CompileConfig,
}
```

**`stages()` may only be one of the six predefined combinations above** (one per `ProgramKind`);
callers may not freely pass an array. This is the key constraint preventing the `Program`
abstraction from degenerating into “a free-form parameter that can accept anything,” and it is
asserted by `test_program_stage_coverage`.

```rust
// src/driver/mod.rs
pub struct Driver { config: CompileConfig }

impl Driver {
    pub fn run(&mut self, program: Program) -> Result<CompilationResult, DriverError> {
        let mut state = State::new(program);
        for stage in program.stages() {
            // Topology determines skipping, not the stage return value
            if !state.deps_satisfied(stage) {
                state.record_skipped(stage);   // Must produce a diagnostic; see below
                continue;
            }
            match stage {                            // Exhaustive match
                Stage::VendorConsistency => { self.vendor_consistency(&mut state)? }
                Stage::Discovery         => { self.discovery(&mut state)? }
                // ... all 12 arms; none may be omitted
            }
            if state.should_abort() { break }
        }
        state.obligations.assert_drained();           // The only settlement point
        Ok(state.into_result())
    }
}
```

#### Implemented Form of `Driver` (equivalent to the sketch, with fields relocated)

Field and channel placement relative to the sketch (semantically equivalent):

1. §4's three-state `StageOutcome` is not returned by stage arms. It is expressed through `State`
   failure flags + `Aggregation` gating (Continue / Warn / Abort semantics are unchanged,
   eliminating repetitive return boilerplate in every arm).
2. `Driver` has no `config` field—the sole source of configuration is `Program.config` (§5's “Avoid
   Mutable Global State in Driver” judgment covers the sketch field).
3. In 4.1.3, `Skipped` diagnostics are recorded only in the internal `DriverOutcome.skipped` ledger
   and are not emitted externally—the zero-diff criterion of S2, “deliberately fix no bugs,”
   requires this; external emission is deferred to the 4.3 obligations ledger.
4. `proof_execution` module visibility is relaxed to `pub(crate)`: the driver arm is the sole new
   caller (L1→L2 is an allowed direction); the existing orchestrator call sites return to their
   proper location after migration in 4.2, to be reconsidered then.
5. In the multi-file form, ProofExecution is an independent stage that executes **after all
   typechecking** (A1, user ruling on 2026-10-09): `compile_project` originally interleaved proof
   with the per-file typecheck loop (file N's proof preceded file N+1's typecheck). A single failure
   is byte-for-byte identical; in the multiple-failure scenario “file 1 proof failure + file 2
   typecheck failure,” the first reported error changes from the proof error to the typecheck error
   (pinned by a test).
6. `DriverOutcome` carries products through channels determined by ProgramKind: `result` (pipeline
   contract) / `module` + `failure` (orchestrator contract, 4.2.1)—the external error contracts of
   the entry points (PipelineError / OrchestratorError) are not types that Driver can unify.
7. Check channel implementation (4.2.2): `DriverOutcome.check_diagnostics` carries per-file
   diagnostics (every discovered file has an entry; a clean file has an empty Vec—the existing
   `check_project` contract). The Discovery product is extended to a three-part tuple of “file set +
   `used_by` edge set + shadowing events” in State (the MultiFile form has no downstream consumer,
   so it only records them without emitting them); per-file parsing on the Check path falls from two
   passes to one according to the C3 topology.
8. Lsp form implementation (4.2.3, file-source routing ruling, user decision on 2026-10-09):
   disk-file parse failures use Check's option B (collect + exit the compilation unit—degradation
   converges on both sides); parse failures in edited buffers retain the partial AST and continue
   typechecking (the editor philosophy—semantic functionality should not disappear while the user is
   typing). The Discovery arm preserves buffer source over stale disk content for Lsp; Typecheck in
   Lsp checks only the target file (other units are present only for the registry and signatures);
   intra-file diagnostic ordering is normalized for LSP as well (typecheck diagnostics → W-code
   warnings → proof errors). The old behavior in which LSP hard-aborted on an irrelevant disk file's
   parse error and the handler silently fell back to the single-file path is fixed in this step.
9. Embedded form implementation (4.2.4): `Program` gains a `shared_registry` field—the embedded std
   module is a child compilation, and the registry is an **input**, not a product (EMBEDDED_STAGES
   has no Registry stage). The #94 SymbolTable-sharing contract is thereby made explicit in the
   program declaration rather than implicit in “the caller must remember to pass the same registry.”
   The error-path text is normalized from `<std.test> (embedded std)` to the unit virtual path
   `<std/test>` (compiler-internal error surface only; no test pins it). At this point, all four
   orchestrator entry points have migrated to Driver.
10. Standalone check unification (4.2.5, ruling A + IR-stage ruling, 2026-10-09): the Check form
    faithfully carries the semantics of a program without a project root—the warning surface covers
    only the entry file (adjacent files receive errors only; better to miss than falsely report);
    relative `use` is resolved relative to the importer's directory (aligned with rustc's
    single-file `mod` behavior). The CHECK stage table adds GlobalSlotAlloc + IrGeneration: the old
    standalone path (the full pipeline) already ran IR generation, and errors such as
    E3019/E1014/E1015 are produced only by ir_gen (confirmed by the runner gate). IrGeneration in
    the Check form performs checking only and does not consume the IR; the Script/Bin split is
    expressed through the presence/absence of `module_key` (the existing E3023 switch,
    ir_gen.rs:1660). Monomorphization is not included in CHECK (it only produces
    resource-limit/internal errors and has zero corpus dependency). **〔Withdrawn on 2026-10-10
    following empirical verification in 3.4.8〕**—“zero corpus dependency” was merely evidence
    blindness caused by the corpus's lack of pathological-recursion fixtures; E3005 is the sole
    compile-time defense for this class of program. See note #14. Incidental fix for a latent
    defect: the Registry arm's repeated harvesting of registrations for embedded std units would
    override the native half already merged by `with_std()` (false E1043 reports). Embedded units
    now skip duplicate registration.
11. LSP single-file fallback unification (4.2.6): the manual lex→parse→check_module_collect_all
    sequence in `run_diagnostics` is removed and replaced with
    `Program { kind: SingleFile, aggregation: CollectAll }`—LSP and CLI now use the same Driver. In
    the SingleFile+CollectAll form, Parsing collects all parse errors and retains the partial AST to
    continue typechecking (the editor philosophy extended from the 4.2.3 ruling; the stage is not
    marked failed, because topological skipping would prevent typecheck from ever running);
    Typecheck dispatches to the `check_module_collect_all` free function. The LSP single-file path
    now gains proof (E4018), W-code warnings (W1001–W1005, pinned by tests), and IR-level errors;
    lexical failures now report the real diagnostic (the old synthetic “E0001 lexical error” text
    disappears with deletion of the sequence—the real diagnostic has an exact span, with no
    information loss).
12. Line-by-line verification of `check_module` / `check_module_collect_all` (4.2.7, mandatory C5
    item): the two entry points had already converged—the mod.rs layer has a single boolean
    `check_module_inner(ast, env, collect_all)`, while the checker layer has
    `check_module_impl(module, collect_all)`; the only divergence is
    `init_body_checker(collect_all)` → `set_collect_all_errors`. Pass 3 and drain both run in both
    modes, and the difference is carried by whether `collected_errors` is empty; five collection
    points in `statements.rs` (function body/use/for/block/while). Verification also identified and
    fixed a duplicate-diagnostic defect: collection points put the first error into both
    `collected_errors` and the `Err` return channel, and pass 3's `add_error` for `Err` produced the
    same code, span, and message twice (up to three times when nested). Two independent mechanisms
    were also identified: duplicate visitation of annotation validation signatures and whole
    annotations (E1003/E1103), and duplicate emission from the ownership layer at the same point
    (E2014/E2018). The fix is at the module-result boundary: deduplicate by
    `(code, span, message)`—a diagnostic is a positional fact, and a duplicate carries no
    information. Duplicate copies were removed from 63 corpus entries, with zero drift in run
    columns or exit codes (the apparent “duplicate” in borrow_conflict_err is an artifact of the
    baseline triplet format omitting column numbers—the two E2018 diagnostics are legal diagnostics
    at different columns).
13. wasm playground implementation (4.2.8): `run_code`/`test_compile` construct
    `Program { kind: WasmPlayground }` + Driver through `compile_playground`—the `Compiler` wrapper
    layer no longer participates. Error text is byte-for-byte aligned with the old `CompileError`
    Display prefix (`Parse error:` / `Type error:` / `Internal error:`), producing zero visible
    difference in the playground UI. WasmPlayground shares SINGLE_FILE_STAGES + FailFast with
    SingleFile (the existing 4.1 declaration, with a real production producer beginning in this
    step).
14. Multi-file monomorphization and CHECK stage-table correction (3.4.8, user ruling on 2026-10-10,
    **partially withdrawing the mono exclusion in note #10**). Empirical evidence disproved the
    claim that “mono only produces resource-limit noise”: pathological generic recursion
    (`f(x)=f([x])`) on the multi-file path without mono causes the compiler process to overflow the
    stack (0xc00000fd—the interpreter recurses in Rust, with no graceful runtime error), and the
    mono depth gate is the sole compile-time defense. Excluding mono from standalone check before
    4.2.5 caused a silent coverage regression, because that path previously ran the full pipeline
    and therefore included mono (“zero corpus dependency” only proves that the corpus has no
    pathological fixtures). The “type-erasure fallback” assumption was invalidated by the RFC-033
    reflection ruling—`^^List(Int)` requires the real identity of an instantiation, and
    monomorphization is the foundation of reflection rather than an optional optimization. Four
    design points: ① typecheck produces instantiation requests for qualified calls (`lib.f(x)`, the
    FieldAccess shape), with `generic_id` using the qualified name, in the same namespace as merged
    IR (currently only bare Var is recognized, expressions.rs:2455); ② the `Stage::ALL` topology is
    changed so Linking precedes Monomorphization, and Monomorphization is appended to the MULTI_FILE
    stage table. It consumes merged_ir and aggregates all-unit requests (qualifying the deferred
    bucket's `containing_fn`); mono is promoted from a single-module pass to a whole-program pass.
    The single-file stage table remains unchanged (without Linking, the subsequence property is
    preserved and IR snapshots do not drift); ③ CHECK gains Linking (pure merge—E3020 entry
    validation remains in RoleClassification to prevent duplicate reports) and Monomorphization
    (checking only without consumption, like the Check form of IrGeneration); ④ resource protection
    covers cross-unit mutual recursion through the whole-program BFS. The Monomorphizer itself
    remains unchanged (its ModuleIR + request-set contract already has the merged-IR shape).
15. 3.4.8 R1 (①) landed (2026-10-10, a9438007). Qualified-call instantiation collection was
    implemented according to the design in #14: `ExpressionInferrer` receives a module-qualified key
    table (the three `use` arms register ordinary / alias / item-by-item alias, and only
    SubModule-class exports are eligible), and `callee_generic_name` obtains a uniformly qualified
    name through the same qualification mechanism as merged IR (the concatenation implementation is
    in `frontend::module::symbol`). The qualified-call first path's arity criterion was tightened
    (when the parameter table cannot be resolved, it falls back to the second path and uses the
    signature to obtain the actual arguments, preventing cross-module same-name function mismatches
    and false E3018 reports). Implementation empirically identified and fixed **three asymmetric
    defects** on the mono side in the same round: (1) The deletion-key set (generic-name set) and
    rewrite-key set (`containing_fn` + name + span triplet) had mismatched granularity—when actual
    arguments could not be resolved, the site degraded into a symbol request in the deferred bucket,
    and if the containing function was not generic, the bucket could never drain. The original call
    had already been deleted by name, resulting in a dangling call (runtime E6006 confirmed at
    `list_ops.yx:53`). The fix introduced the restoration gate
    `restore_generics_with_uncovered_call_sites`, using `build_call_site_map` as the single source
    of truth to determine coverage and retaining the original call at uncovered sites. (2) `HashSet`
    iteration order in the restoration section made function-table order nondeterministic (t2 review
    F1) → changed to `Vec`, sorted by name, making the product byte-for-byte reproducible. (3)
    Non-rewrite shapes TailCall / MakeClosure still queried mapping keys unchanged (although the
    comment claimed conservative behavior) → introduced the single-point criterion
    `call_form_is_rewritten`; all non-rewrite shapes are counted as uncovered. Each has a pinned
    test (the pre-fix red state empirically demonstrates discriminating power). The corpus
    differential baseline was regenerated in the same commit with exactly one changed line (a
    `(int64)` added to a remove_at frame). **Commit-strategy note**: when typecheck collection and
    the mono fix were split into two commits, the staging tree containing only the former triggered
    a red `stdlib_docs` result caused by an existing HEAD defect (`list.is_empty([])` in the same
    family, E6006); each half is the other's green-light prerequisite, so they were combined into
    one atomic commit.
16. Five-ruling registration after R1 closure (2026-10-10): (1) **D2 ruling A**—user-module exports
    carry `generic_fn_type_params_snapshot()` through `Export.type_params`, structurally identical
    to the std path (`yx_sources.rs:62/108`): the declaration name becomes the authoritative source
    for qualified-call monomorphization, and signature reverse-inference degrades to a fallback
    (included in R2 scope). (2) HKT remains active on the declaration side but broken on the call
    side (inference passes type arguments E1002 / explicit type arguments E1010), registered as (3)
    three tertiary tasks. (3) The deferred bucket never drains under a non-generic container is
    incorporated as an acceptance subitem of 3.4.8 ②: the bucket must drain or fail loudly; it must
    not silently remain unspecialized. (4) Calling a closure variable by name produces runtime
    E6006, registered as a task; the semantic choices are (i) support indirect calls / (ii) reject
    at compile time, and **(i) has been chosen**—indirect-call support: the `CallDyn` mechanism
    already exists (`ir_gen.rs:7945`, closure-expression path); what is broken is that a `Var`
    callee is degraded to a name-based `Call`, although typecheck already accepts such programs. (5)
    The tradeoff criteria are fixed—a proposal may be rejected only on correctness and readability
    grounds; “large change surface / introduces a new mechanism / high cost” is not a valid
    rejection reason. This is recorded in the second part of `coding-rules.md` and the HOWTO
    checklist; choices requiring a user ruling must follow the four required elements in `AGENTS.md`
    under “Requesting a User Ruling (Mandatory)”: situation + evidence / item-by-item pros and cons
    / explicit recommendation + cost / explicit identification of destructive changes.
17. 3.4.8 ② landed, plus the F1 root cause (2026-10-11, 375789d2 + d922a551). ② follows the design
    in #14: `Stage::ALL` was changed so Linking precedes Monomorphization, and mono was appended to
    the MULTI_FILE table. The Linking arm aggregates whole-program requests and qualifies
    `containing_fn` **before taking each unit's IR** (otherwise the deferred bucket keys and merged
    IR have different sources, and the bucket can never drain). **① closed (D2 ruling A)**:
    user-module exports carry a declaration-time type-parameter snapshot through
    `Export::type_params`, structurally identical to the std path (`yx_sources.rs:62/108`). During
    implementation, existing defects were empirically identified and fixed: (a)
    **F1**—`qualify_names` rewrote only function bodies, and `ir.init` was never visited, so in
    multi-file builds function definitions were qualified while top-level module calls remained bare
    names, leading to runtime E6006 (**reproduces even without generics** and is unrelated to
    generics). The fix made `init` reuse the same `rename`/`aliases` and the same
    `rewrite_call_names`. (b) The mono side's “whole-program unique suffix” heuristic and silent
    `continue` on a miss were removed; a miss now produces a **loud E3018** (ambiguous silent
    mismatching is worse than failing to resolve). **Independent verification identified and fixed a
    regression**: t6 found that a named import (`use lib.{pick}`) followed by a bare-name call was
    falsely rejected with E3018 (the IR instruction name is the alias-qualified name, while the
    request name is bare; the aggregation side qualified only by unit key) → the aggregation side
    now **directly calls ir_gen's** `import_aliases_from` and `resolve_call_target` (extracted as a
    public single point, with one producer and one consumer), and a matrix of pinned tests covers
    both named-import forms. **Archived finding**: the blank DefId in the `init` section was
    empirically shown to be “consistent blankness” rather than a live defect (the codegen name
    fallback can resolve it, and all four classes of init calls work in practice); this is recorded
    to close the policy split between “function bodies use `def`, `init` relies on names.”
18. Closure of the init-section DefId policy split (3.7.4, 2026-10-11, 38bd4b9e): `assign_defs` was
    refactored to extract the single-point `resolve_static_targets` (Call/TailCall string operands +
    MakeClosure), and function bodies and `ir.init` share the same implementation and the same
    `resolve` closure. After regenerating 208 IR snapshots, only 309 `(def=_)`→`(def=dN)` changes
    appeared (other-lines 0; zero residual `(def=_)` anywhere in the tree's init sections).
    Translation results and execution values are identical under both the codegen DefId primary path
    and the name fallback (all four classes of init calls tested empirically). The corpus baseline
    does not drift; the probe was inverted and strengthened according to the new policy (identity +
    exact index + execution value, with fallback init coverage causing red). **Erratum
    (2026-10-11)**: the above commit IDs were rewritten by `git pull --rebase`; the original
    b554497b/e60dcc87/b7ac7396 correspond respectively to 375789d2/d922a551/38bd4b9e after the
    rebase. The pushed dev history uses the new IDs; the old IDs were local temporary IDs that never
    entered the remote history.
19. 3.4.8 ③④ landed and verified (2026-10-11, 8ecf56f93). (The design basis for ③④ is in #14; the
    implementation of ② is in #17, which closes it.) **Implementation**: the tail of `CHECK_STAGES`
    = `…IrGeneration → Linking → Monomorphization`; Check's `Linking` performs only pure merging
    (aggregating requests + `link_module_irs`), and the entire entry-validation block remains in
    `RoleClassification`; after `ir_generation_check` generates the IR, it retains `us.ir` in memory
    only; mono failure enters the collection channel in Check, while MultiFile retains `fail_with`;
    `into_outcome` first calls `take_check_diagnostics` and then checks for failures (structural
    failures no longer clear already-collected diagnostics). **Verification**: four rounds of
    independent verification (t3/t4/t10 + a t5 cross-form matrix) and one review round (t6) all
    passed; the corpus differential was IDENTICAL across 340/340 entries, IR snapshots did not
    drift, and the test count rose from 2643 to 2656. **Existing gaps identified and fixed in the
    same round**: F1—the request names and IR definition keys on the rootless multi-file Check path
    did not share a source, leading to silent failure to specialize (see the implementation note in
    the preceding row)—was fixed by precisely reverse-looking up the actual definition key on the
    aggregation side (no heuristic); the first version of the fix did exactly this (`flat_defs`);
    **same-day erratum**: that bridge was later deleted in the regression fix, and the root cause
    was instead addressed by decoupling the dual use of `module_key` (`script_mode`), so that all
    three share the source `{unit key}.{name}`. The location and fix for this regression (CI
    documentation-example gate: 258 blocks, 10 failures → 0 failures) are recorded in the
    implementation note in the preceding row. **Archived finding (existing, not a regression from
    this round)**: E3005's help text does not match the resource-protection semantics; the span
    label for multi-file E3005 is misplaced (reproducible with the HEAD binary); the position of
    type parameters in the request-collection surface remains dependent (same surface, assigned to
    3.5).

20. 3.9.1 / 3.10.1 / 3.11.1 landed, and the diagnostic surface was closed (2026-10-12, 809b9b936 +
    8605a081b + two subsequent commits). **3.9.1 (execution-layer guard is reachable)**: interpreted
    calls were changed to **explicit stack-driven
    execution**—`CallStatic`/`CallVirt`/`CallDyn`/`Spawn`/`SpawnFromList` push frames and then
    return control to the outer `step_one`; frames carry `ReturnTarget{Host|CallerSlot|Discard}`,
    and return writes the result back to the caller's slot. Multiple calls within one instruction
    continue through `pending_calls` in the frame. Measured baseline: each interpreted call level
    consumes **2544 B** of native stack, with the crash threshold at `count_down(394)` (Windows main
    thread, 1 MiB). After the fix, 20,000 levels of recursion run on a 512 KiB stack thread
    (approximately zero per level). The guard (`push_frame`) is thereby reachable through every
    entry point and under every `max_stack_depth` setting; `ExecutorError::StackOverflow` now
    carries the actual limit (previously `util/diagnostic/mod.rs` always passed 0). **The original
    3.11.2 (truncated deep-stack echo) was merged into this task by user ruling** (same location in
    the same file and impossible to separate at file granularity): the echo now shows the first 16
    frames + an omitted-count marker + the final 8 frames; shallow-stack frames remain unchanged.
    **3.10.1 (no compile-time guard against native recursion, #447)**: locate first, then fix—the
    crash point was recursive `MonoType::type_name` (**328 B/level**, with an SP probe + exact
    critical-point determination). The same path also had a derived `Clone` (~400 B/level), a deep
    copy in `substitute`, `type_name_hash` (164 B/level), and `collect_generic_type_refs`. After
    converting these four locations to work lists and removing one whole-request deep copy per
    level, pathological generic recursion at `mono.max_depth=5000` produces **E3005 (including the
    actual limit)** instead of overflowing the stack. **3.11.1 (task-boundary error-code fidelity,
    #448)**: the task-result error side changed from a value to a **structured** form
    (`TaskResult = Result<SyncValue, TaskFailure>`, `TaskOutcome::Err(TaskFailure)`), with values
    restored at the boundary; E6001/E6003/E6004/E6008 inside tasks are word-for-word identical in
    Standard and Embedded messages. Two **public API payload-shape changes** are recorded with
    `BREAKING CHANGE` in the commits. **Commit-strategy note**: 3.9.1 and 3.11.1 are inseparable at
    file granularity—`interpreter/executor/executor.rs` contains both the trampoline and the
    error-channel producer/consumer points, while `TaskFailure` is defined in `runtime/engine.rs`;
    splitting them would not compile (the pre-commit hook compiles the staged subset and rejected
    the split twice), so they follow the same policy as #15 and are committed atomically. **Known
    boundaries and follow-up**: derived Drop (~75 B/level) means `mono.max_depth ≳ 13000` may still
    crash; the E4012 constant-evaluation gate applies to native recursion (3,696 B/level, with the
    default 256 levels ≈ 924 KiB), but it currently has zero call sites and is unreachable in
    production; future wiring must close the same family. The Standard-mode task interpreter
    inherits the parent executor's `ExecutorConfig`, so its E6004 limit has the same source as the
    host configuration (landed 2026-12-03; still 1024 under the default configuration); the
    test-runtime budget is tracked separately in issue #449 (pathological fixture takes 76 s, clippy
    runs on two targets, and the commit runs the full suite), and is outside this RFC's construction
    surface. **Corpus-directory stratification (same round, 8605a081b)**: `02-type-system` (78) and
    `06-compile-errors` (134), 212 fixtures in total, were split into 23 category-based
    subdirectories; 88 IR snapshots were moved to mirrored paths; the corpus baseline was
    regenerated in the same commit (342 rows, independently recomputed line by line: only the `file`
    field and two new changes), and 41 snapshots were regenerated because their file-header paths
    became longer. Line-by-line verification found **only span-offset changes** (zero differences
    after normalizing away offsets).

21. LSP semantic-data pipeline unification (4.6.1, 2026-10-16). Diagnostics and semantic data are
    produced by the **same compilation**. Cross-file references within a project carry `resolves_to`
    pointing to the real definition—the old form triggered **two** compilations on
    didOpen/didChange: diagnostics used the unified Driver pipeline, while semantic data used a
    manual lex→parse→single-file typecheck in server.rs (no module registry, in-project `use`
    resolution failed, reference events were not produced, and cross-file
    navigation/rename/find-references silently returned nothing—the silent failure in the LSP
    semantic-index registry is closed by this task). **Implementation**: (1) `Export` carries
    `definition_span` (harvested by `extract_module_info` from the AST identifier node and sharing
    the same source and value as typecheck's definition event `def_span`; native std always has
    None), and `ModuleInfo` carries `definition_file` (filled by the Registry arm from
    `DiscoveredFile`); (2) when the checker drains reference events, it uses `import_def_locations`
    to redirect cross-file imported-item `resolves_to` values from the use line to the real location
    in the defining file (std imports are not registered and continue to resolve to the use line);
    (3) the checker's module identity changed from the unified `"<module>"` to the unit file path
    (this value is consumed only by the semantic-data surface, with zero diagnostic
    consumers—verified against all four `env.module_name` consumers); (4) `DriverOutcome` gains a
    `semantic_db` channel—collected in CollectAll forms (Lsp target file regardless of diagnostic
    success + SingleFile fallback). The Lsp arm injects top-level export definitions from the
    registry for non-target files at the end (`external_definitions`; even unopened files can be
    navigated to; type/submodule exports are not injected—typecheck-side type registration does not
    produce definition events, and both sides preserve the same absence); (5) orchestrator gains
    `analyze_source_in_project` (`analyze_source_in_project` delegates to it and takes only the
    diagnostic half); (6) the LSP side's `analysis.rs` single-compilation entry point replaces the
    manual pipeline (`update_semantic_db` is deleted from server.rs), and World keys are unified to
    normalized file URIs (`uri.rs`: `path_to_uri(uri_to_path(u))` is idempotent normalization;
    differences in drive-letter case and `%XX` encoding normalize to the same key). **Incidental fix
    (semantic-correction triage Class B—the old behavior silently did nothing and did not change the
    externally visible behavior of any program that previously succeeded)**: cross-file
    navigation/rename/find-references for in-project files changed from silently returning nothing
    to hitting the real definition; when a lexical error occurs, deleting semantic information in
    the old manual pipeline is replaced by retaining partial AST highlighting (an extension of the
    4.2.6 editor philosophy); when the target file has type errors, semantic data is no longer
    discarded along with `type_result` (highlighting/navigation do not disappear while the user is
    typing). **Pinned cases**: six driver-level cases (target-file path key / cross-file
    `resolves_to` + external-definition surface round trip / std import falling back to the use line
    / error-file retention / single-file fallback path key + error retention), one LSP end-to-end
    case (empirically red before green—before the fix, navigation returned None), and four
    URI-normalization cases.

**How to refactor the ten entry points (specific function by function)**:

| Entry Point                                                                         | After Refactoring                                                                                                                                        |
| ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Pipeline::run` (`pipeline.rs:154-173`)                                             | Only constructs `Program { kind: SingleFile }` and invokes `Driver::run` (landed)                                                                        |
| `Compiler::compile` (`compiler.rs:95`)                                              | Unchanged (already a stateless wrapper)                                                                                                                  |
| `compile_project` (`orchestrator.rs:131-167`)                                       | Only constructs `Program { kind: MultiFile, aggregation: FailFast }` and invokes Driver (landed)                                                         |
| `check_project` (`orchestrator.rs:188-213`)                                         | Only constructs `Program { kind: Check, aggregation: CollectAll }` and invokes Driver (landed)                                                           |
| `analyze_source_in_project` (`orchestrator.rs:239-276`)                             | Only constructs `Program { kind: Lsp }` and invokes Driver; filters results to the target file (landed)                                                  |
| `compile_embedded_module` (`orchestrator.rs:999-1034`)                              | Only constructs `Program { kind: Embedded, units: [embedded] }` and invokes Driver (landed)                                                              |
| `lib::run_file`                                                                     | Unchanged (delegates to `run_project` or `SingleFile`)                                                                                                   |
| `lib::run_project`                                                                  | Unchanged (delegates to Driver)                                                                                                                          |
| In-project branch of `lsp::handlers::diagnostics` (starting at `diagnostics.rs:11`) | In-project uses `analyze_source_in_project` (`Program { kind: Lsp }`); see the same file for the single-file branch (landed)                             |
| `check_files_with_diagnostics` (`diagnostic/mod.rs:795-855`)                        | The `standalone` branch is grouped by project root and uniformly routed through `Program { kind: Check }`; `check_single_file` has been removed (landed) |

**`check_project` and `compile_project` have approximately 40% overlap / 60% divergence.** The
shared parts are: vendor consistency checks, file discovery, `build_registry_from` (removed on
2026-10-26 during zero-caller cleanup; retained here as historical narrative),
`all_method_bindings`, the parsing loop, per-file checker assembly, and result handling. The
divergent parts are items 2/3/4/5/7/8/9/10/11 from the 11-item table above. **This shared 40%
skeleton is precisely Driver's value range**—all 60% of the divergence consists of “different stage
sets” or “different aggregation modes,” which are exactly what the two fields of `Program` can fully
express.

### 4. Failure Semantics: `Continue` / `Abort` / `Warn`

```rust
pub enum StageOutcome {
    Continue,  // The stage succeeded; continue
    Abort,     // The stage failed; abort this compilation
    Warn,      // The stage had non-blocking issues; continue
}
```

**Key design decision: “an upstream failure causes this stage to be skipped” is not a stage return
value.**

The reason is that skipping is determined by **topology**, not by the stage itself. If each stage
returned `Skipped`, the information “why did I not run?” would be scattered across 12 stages and
could not be audited centrally. Instead, `dispatch` determines this at the beginning of the loop
according to dependencies:

```rust
if !state.deps_satisfied(stage) {
    state.record_skipped(stage);
    continue;
}
```

**`Skipped` must produce a diagnostic.** This rule directly addresses the vulnerability discussed in
this document: the current `if !proof_calls.is_empty()` at `pipeline.rs:187` is a silent “skip.” It
produces no diagnostic, merely because the obligation happened to be empty. Once this rule is
established, every case of “Y did not run because X was not done” must be explainable.

The diagnostic text must distinguish three skip reasons:

| Reason                                                      | Text Direction                                                                                                              |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Caused by an upstream `Abort`                               | “Stage Y was not executed because upstream stage X failed”                                                                  |
| Caused by an empty prerequisite obligation                  | “Stage Y was not executed because there were no pending obligations (normal)”—**severity = Info; not counted as a warning** |
| Preconditions not met (e.g. `config.mono.enabled == false`) | “Stage Y was not executed because it was not enabled by configuration”                                                      |

The second category is critical: it distinguishes a “normal skip” from an “abnormal skip” in the
diagnostic stream without polluting `yaoxiang check`'s `warning_count` (the non-blocking contract
depends on this count at `diagnostic/mod.rs:637-641`).

### 5. Diagnostic Aggregation Modes: `FailFast` vs `CollectAll`

```rust
pub enum Aggregation {
    FailFast,    // Abort on the first error (compile paths)
    CollectAll,  // Collect all diagnostics (check / LSP paths)
}
```

| Mode         | Users                                                                                                                                                                                 | Existing Equivalent |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| `FailFast`   | `compile_project` (`orchestrator.rs:125-137`, first-error return `OrchestratorError::TypeCheck`), `Pipeline::run` (`pipeline.rs:150/162/174/193`, four early returns)                 | Existing            |
| `CollectAll` | `check_project` (`orchestrator.rs:188-213`, through `Program { kind: Check }`), `analyze_source_in_project` (`239-276`), `lsp::handlers::diagnostics`, `check_files_with_diagnostics` | Existing            |

**`Aggregation` must be a field of `Program`, not a global Driver setting**—LSP serves both
in-project and single-file files within the same process, while CLI `run` and `check` are separate
invocations. Placing it on Program avoids Driver holding mutable global state.

**Note the semantic difference between the current two typecheck branches**: `check_module`
(`orchestrator.rs:124`) and `check_module_collect_all` (`493`) differ in more than “whether to
return early”—they are two distinct checker entry points. After unification, the same implementation
should be driven by the `Aggregation` parameter rather than retaining two functions (**this is an
additional verification item required by this document; see “Known Limitations and Risks”**).

---

## Detailed Design

### Type-System Impact

| Change                                      | Type-Layer Impact                                                                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New `driver/` module                        | **None**. It introduces no new type representation and does not touch `MonoType` / `PolyType` / `ir::Type`                                                 |
| `TypeCheckResult` → `Obligations` migration | **Field types do not change**; only ownership changes. `release_plan` remains `ownership::ReleasePlan`, and `proof_calls` remains `Vec<ProofFunctionCall>` |
| `Stage` / `Program` / `Obligations`         | **Entirely new types**, unrelated to the language type system                                                                                              |

**This document does not introduce a fourth type representation.** Convergence of the three parallel
type representations (`ast::Type` / `MonoType` / `ir::Type`) belongs to the scope of
`03-type-unification.md` (RFC-039 routing table C).

**Ownership and layering of obligation types**: what moves into the ledger is **settlement
responsibility**, not ownership of the types. `ReleasePlan` remains defined in
`layers/ownership.rs`, `ProofFunctionCall` remains in `proof/`, and the other field types remain in
their original locations. `driver/obligations.rs` holds only the aggregate container and
`assert_drained()`. L3 consumers, such as `ir_gen` reading `release_plan`, continue to receive the
concrete field types through parameters and **must not `use crate::driver`**—consistent with the
driver no-reverse-dependency red line below.

**Dependency direction** (RFC-039 four-layer model): `driver` (L1) depends on the interfaces of
`frontend` (L2), `middle` (L3), and `backends` (L4); **L2/L3/L4 must not depend back on
`use crate::driver`**. The presence of `Driver` in a `TypeChecker` import is a violation,
intercepted by RFC-039's proposed `scripts/ci/check-module-boundary.py`.

### Runtime Behavior

| Scenario                            | Before                                   | After                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ----------------------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yaoxiang run app.yx` (single file) | 5 stages                                 | The same 5 stages + `assert_drained()` settlement (**4.10.3 revision, 2026-10-15**: CLI `run` no longer uses this pipeline for standalone programs—it uniformly routes through `compile_project` (the MULTI_FILE stage table), and Script semantics are driven by the rootless form. This row now describes only the `lib::run_file` / `Compiler::compile` library paths.)                                                                                                                                                               |
| `yaoxiang run` (multi-file)         | No proof_execution, no W1001/W1002/W1003 | proof_execution was connected as P3's immediate mitigation; **the dead-code-family warnings and W1003 / W1004 / W1005 / W1006 now enter the MultiFile `run` path through the same criterion**—the multi-file `run` W-code set is normalized with single-file `check` (the `dead_code_analysis` arm dispatches by “non-pipeline channel,” and Check / Lsp / MultiFile share the same implementation, with no second criterion; the FailFast branch of `typecheck_orchestrated` temporarily stores `result.warnings` for that arm to emit) |
| `yaoxiang check` (multi-file)       | No proof_execution                       | Connected as P3's immediate mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| LSP (in-project)                    | No proof_execution                       | Connected as P3's immediate mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Z3 not installed + single file      | `predicate.rs:35` **panics**             | Changed to `Abort` + E-level diagnostic (**this is a behavior change; see compatibility**)                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Z3 not installed + multi-file       | Silently skipped                         | Unified with the above                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

**The only intentional behavioral break** is changing `.expect()` at `predicate.rs:35` to return a
diagnostic. This is consistent with RFC-027 §8's positioning that the implementation “must not bind
to a specific solver,” and with the contract already declared in `backend.rs:60` (“the caller should
degrade conservently”)—the current implementation contradicts its own contract documentation.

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

| File                                          | Line Range                                      | Change                                                                                                                                                                                                                                                                                                                                                                                            |
| --------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/lib.rs`                                  | `24-36` (module declaration block)              | Add `pub mod driver;`                                                                                                                                                                                                                                                                                                                                                                             |
| `src/lib.rs`                                  | `140-147`                                       | Change `run_file` to construct `Program { kind: SingleFile }`                                                                                                                                                                                                                                                                                                                                     |
| `src/lib.rs`                                  | `154-167`                                       | Change `run_project` to construct `Program { kind: MultiFile }`                                                                                                                                                                                                                                                                                                                                   |
| `src/frontend/pipeline.rs`                    | `154-173`                                       | Replace the `Pipeline::run` body with Program construction + Driver invocation                                                                                                                                                                                                                                                                                                                    |
| `src/frontend/pipeline.rs`                    | `275-278`                                       | Move dead-code analysis out and into the `Stage::DeadCodeAnalysis` arm                                                                                                                                                                                                                                                                                                                            |
| `src/frontend/pipeline.rs`                    | `306-311`                                       | **Retain** `run_proof_execution`, move it into `driver`, and use it as the implementation of `Stage::ProofExecution`                                                                                                                                                                                                                                                                              |
| `src/frontend/pipeline.rs`                    | `381-389`                                       | Move monomorphization out and into the `Stage::Monomorphization` arm                                                                                                                                                                                                                                                                                                                              |
| `src/frontend/module/orchestrator.rs`         | `131-167`                                       | Reduce `compile_project` to a Program constructor                                                                                                                                                                                                                                                                                                                                                 |
| `src/frontend/module/orchestrator.rs`         | `188-213`                                       | Reduce `check_project` to a Program constructor                                                                                                                                                                                                                                                                                                                                                   |
| `src/frontend/module/orchestrator.rs`         | `239-276`                                       | Change `analyze_source_in_project` to use Driver                                                                                                                                                                                                                                                                                                                                                  |
| `src/frontend/module/orchestrator.rs`         | `1374`                                          | Change `compile_embedded_module` to `Program { kind: Embedded }`                                                                                                                                                                                                                                                                                                                                  |
| `src/frontend/module/orchestrator.rs`         | `486-494`                                       | Drive the `check_module` / `check_module_collect_all` choice in `typecheck_with_registry_in` through the `Aggregation` parameter                                                                                                                                                                                                                                                                  |
| `src/lsp/handlers/diagnostics.rs`             | Starting at `11`                                | Change the in-project branch to use `analyze_source_in_project` (`Program { kind: Lsp }`); delete the manual stage sequence                                                                                                                                                                                                                                                                       |
| `src/util/diagnostic/mod.rs`                  | `565-619`                                       | Uniformly route `check_files_with_diagnostics` through `Program { kind: Check }`                                                                                                                                                                                                                                                                                                                  |
| `src/util/diagnostic/mod.rs`                  | `795-855`                                       | After grouping, uniformly route through `Program { kind: Check }`; `check_single_file` has been removed                                                                                                                                                                                                                                                                                           |
| `wasm/src/lib.rs`                             | `30-36`, `42-51`                                | Change `test_compile` / `run_code` to construct `Program { kind: WasmPlayground }` (currently reaches path 1 implicitly through `Compiler::compile_with_source`)                                                                                                                                                                                                                                  |
| `src/frontend/core/sema/layers/predicate.rs`  | `34-36`                                         | Change `.expect()` to return `SMTResult::Unknown` + a diagnostic (**behavior change**)                                                                                                                                                                                                                                                                                                            |
| `src/frontend/core/sema/checker.rs`           | `1303-1314`                                     | Change the empty `ProofResult::Unproven { .. } => {}` arm to produce a diagnostic (**fixes the second silent-discard point**)                                                                                                                                                                                                                                                                     |
| `src/frontend/core/sema/checker.rs`           | `TypeChecker::ownership_inputs` criterion point | Add a warning diagnostic to the `unwrap_or_default()` degradation path                                                                                                                                                                                                                                                                                                                            |
| `src/frontend/core/sema/checker.rs`           | `1244`                                          | Correct the comment that disagrees with `1320`                                                                                                                                                                                                                                                                                                                                                    |
| `src/frontend/core/sema/layers/README.md`     | Entire file                                     | Change the layer-order table to the **actual** execution order; delete “a lower layer's failure prevents an upper layer from running” (no short-circuit exists)                                                                                                                                                                                                                                   |
| `src/frontend/core/sema/proof/smt/backend.rs` | `67-72`                                         | **Use a solver singleton**: add a process-wide shared singleton (`LazyLock<Mutex<Option<Box<dyn Solver>>>>`) + a `with_shared_solver` closure API; change the `predicate.rs`/`checker.rs`/`ownership.rs` consumer points to use the shared API. A bare `&'static` reference is infeasible (`dyn Solver` is not `Sync`), so the original wording is superseded by the solver-singleton formulation |

**Deleted**: `check_single_file` and the LSP manual lex/parse sequence (`diagnostic/mod.rs` and
`lsp/handlers/diagnostics.rs` have both converged on `Program { kind: Check }` / `Lsp`).

**Unchanged**: the production-side logic of the `Unproven` branches (now distributed among
`revalidate_refined` / `check_call_arg_refinements` / `check_return_refinement` in
`checker/refinement.rs` and the ownership-result handling arm in `checker.rs`; originally
`checker.rs:5164/5179/5306/5318/5420/5448`, relocated by P5 5.2.1)—the logic itself is correct;
**the problem lies in the consumer, not the producer**, and changing the producer would conceal the
architectural defect. Also unchanged: `Cargo.toml`; every `#[cfg(target_arch = "wasm32")]` branch
(wasm-branch reachability assessment belongs to `06-cleanup-inventory.md`).

### Backward Compatibility

| Change                                                      | Compatibility                                                                     | Disposition                                                                                                                                                  |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Add proof_execution to the multi-file path                  | **Breaking**: constraints that previously passed silently now report E4018        | Write `test_multifile_proof_obligation_not_dropped` **red first**, then fix; release in batches, and record expected diagnostic-set changes in the CHANGELOG |
| Add W1001/W1002/W1003 to the multi-file path                | **Breaking**: programs that previously compiled successfully now produce warnings | Warnings are non-blocking (`warning_count` is counted separately at `diagnostic/mod.rs:637-641`) and do not change the exit code                             |
| Initial `assert_drained()` run produces W-level diagnostics | **Breaking**: diagnostic set grows                                                | Proceed in two steps, W then E, under S2/S4                                                                                                                  |
| Change `predicate.rs` panic to a diagnostic                 | **Improvement**: no longer crashes                                                | No break                                                                                                                                                     |
| `build` / `dump_bytecode` subcommands                       | **No impact**                                                                     | These two paths do not pass through proof_execution                                                                                                          |
| Migrate `TypeCheckResult` fields to `Obligations`           | **Internal refactoring**                                                          | If the public API has external dependencies, synchronize them; all in-repository consumers are listed in the change list                                     |

---

## Implementation Points

This document corresponds to **P3 (correctness fixes)** and **P4 (stage contracts and unified
Driver)** in RFC-039's global stage sequence. S1–S5 below are the implementation order internal to
this document. **Each step's acceptance criterion cites the C2 category in the
[Equivalence Criteria Document](07-equivalence-oracle.md)** (orchestration changes: identical
**diagnostic sets** across entry points + identical corpus behavior).

### S1: Establish the Criteria (Fail First)

**A prerequisite that cannot be skipped. The vulnerability criterion must first be written as a
failing test.**

| Deliverable                                                                                                                                                                  | Acceptance                                                                                                        |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `test_multifile_proof_obligation_not_dropped`                                                                                                                                | **Must be red**. If it unexpectedly passes, the vulnerability analysis in this document must be reviewed again    |
| Multi-file corpus layer: create `tests/yaoxiang-multifile/` (decision: place multi-file fixtures outside the single-file corpus tree; project fixtures with `yaoxiang.toml`) | The diagnostic sets of the single-file and multi-file corpus versions can be compared                             |
| `src/driver/tests/obligations.rs` skeleton (initially `#[ignore]`)                                                                                                           | Marked `#[ignore]`; turned green in S4 (red state archived: removing the sole settlement point yields `pairs: 0`) |

**Rollback point**: no code changes; additions only.

### S2: Introduce `Stage` + `Program` Without Changing Behavior

| Deliverable                                              | Acceptance (C2)                                                                                          |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `driver/stage.rs`, `driver/program.rs`, `driver/unit.rs` | `test_program_stage_coverage`: `Program::stages()` ⊆ `Stage::ALL` and equals the expected array          |
| Change `pipeline.rs:154-173` to invoke Driver            | **The single-file path's diagnostic set and exit code must be byte-for-byte identical**                  |
| Differential test over the full corpus (293 `.yx` files) | Diagnostic list (sorted by `(code, file, line)`), exit code, and stdout/stderr must all be **zero-diff** |

**This stage deliberately fixes no bugs**—it only moves existing behavior into Driver. The
acceptance standard is C1/C2-level zero-diff.

**Rollback point**: `git revert` a single commit to restore the original `pipeline.rs`.

### S3: Merge the Four Orchestrator Entry Points + Fix the Vulnerabilities

| Deliverable                                                                                                                    | Acceptance (C2)                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| Change `compile_project` / `check_project` / `analyze_source_in_project` / `compile_embedded_module` into Program constructors | Normalize the four entry points' diagnostic sets according to `Aggregation`, then require them to be identical |
| `check_single_file` (already removed)                                                                                          | `yaoxiang check` behaves consistently both inside and outside a project                                        |
| Delete the LSP manual stage sequence                                                                                           | LSP and CLI produce the same diagnostic set for the same file                                                  |
| **`test_multifile_proof_obligation_not_dropped` turns green**                                                                  | The vulnerability is fixed                                                                                     |
| Fix the ownership layer's empty `Unproven` match arm (originally `checker.rs:1313`)                                            | `test_no_silent_pass_on_unproven`: `Unproven` must produce a diagnostic in every mode                          |
| Change `.expect()` at `predicate.rs:34-36` to a diagnostic                                                                     | Removing the Z3 environment no longer causes a panic                                                           |

**Rollback point**: the vulnerability fix and structural merge must be **two separate commits**. If
the structural merge causes problems, only the structural commit can be rolled back while retaining
the vulnerability-fix commit—at that point `test_multifile_proof_obligation_not_dropped` remains
green. The reverse—retaining the structural merge while rolling back the fix—turns the test red,
which is an unacceptable intermediate state and must not be merged.

### S4: Enable the Obligations Ledger

| Deliverable                                  | Acceptance                                                                                                                                                                                    |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/obligations.rs` + `assert_drained()` | The 20 cases in `src/driver/tests/obligations.rs` turn green (the implemented form is described in §2, “Implemented Form of the Obligations Ledger”; the count is authoritative in that file) |
| `scripts/ci/check-obligations.py`            | Static gate takes effect                                                                                                                                                                      |
| Promote obligation diagnostics from W to E   | After the full-corpus differential, manually review every new E                                                                                                                               |

**Rollback point**: the severity of `assert_drained()` can be controlled through a configuration
item; switching between W and E does not require structural code changes.

### S5: Finish the Proof Layer and wasm

| Deliverable                                                                                                                                                                                                                                             | Acceptance                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the layer order in `layers/README.md` to the actual order                                                                                                                                                                                        | Every entry in the document corresponds line by line to a `checker.rs` call site                                                                                       |
| Process-wide shared singleton in `backend.rs` (solver singleton; **hard prerequisite: Unknown must not enter the cache**—otherwise one timeout becomes fixed across compilations through the process-wide cache and pollutes shared cargo-test threads) | Production-path calls to `default_solver()` fall to zero (tests only); cache-hit rate is observable across the three consumer points (the counter landed in 89576fafd) |
| Add a warning to the degradation path at `TypeChecker::ownership_inputs` in `checker.rs` (ownership block `:1296-1340`, emission point `:1531`)                                                                                                         | A diagnostic is produced when there is no `body_checker`                                                                                                               |
| Assess the reachability of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative)                                                                                                                                                        | Submit the conclusion to the “F2 Assessment” section of `06-cleanup-inventory.md`; this document records only the assessment requirement                               |

**Note**: correcting the layer order changes the diagnostic set and may expose many previously
silent `Unproven` results. **This item must proceed independently of S1–S4** and must not be mixed
into the same PR as the entry-point merge.

## Key Decisions and Rationale

| Decision                 | Ruling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Stage model**          | `Stage` is a compile-time-exhaustive enum with 12 variants; **runtime registration is rejected**                                                                                                                                                                                                                                                                                                                                                                                                         | An exhaustive `match` is zero-cost compile-time enforcement: adding a variant makes `dispatch` fail to compile. This is structurally identical to the opcode-table mechanism already validated in RFC-039 routing table B. `StageScope` further turns “per module or per project” into a type-level fact, eliminating the need for human reasoning about invocation counts                                                                                                                                                                       |
| **Obligation mechanism** | Use `Obligations` + `assert_drained()` for **runtime** settlement, together with the **static** `scripts/ci/check-obligations.py` gate; **terminal severity is E** (user ruling A on 2026-10-13: same-code promotion to E, code number unchanged; **implemented form is described in §2, “Implemented Form of the Obligations Ledger”**: the ledger does not copy field structures; the red list—zero entries after cleanup—retains the mechanism but does not enter the user-visible diagnostic stream) | This fixes an entire class of bugs, not just one bug: at least two verified instances of the same hazard currently exist (`proof_calls`, `checker.rs:1313`), and all 13 obligation fields are within scope. The W→E two-step approach was intended to keep every C2 criterion usable. Now that the obligation inventory has been cleaned to 13 entries and the red list has reached zero, the healthy state emits nothing, so the terminal state directly uses E (see sections VII and VIII of §2, “Implemented Form of the Obligations Ledger”) |
| **Fix scope**            | Fix the **consumer** (orchestration layer); do **not** change the production-side logic of the `Unproven` branches (now three locations in `checker/refinement.rs` and one in `checker.rs`; originally `checker.rs:5164/5179/5306/5318/5420/5448`)                                                                                                                                                                                                                                                       | The problem lies in the consumer, not the producer. Changing the producer would conceal the architectural defect behind “the logic has been fixed,” while the logic of these branches is itself correct                                                                                                                                                                                                                                                                                                                                          |

This design additionally eliminates two classes of cracks:

- **The crack between “comment promises” and “code behavior.”** The statement in
  `checker/refinement.rs` (originally `checker.rs:5165`) that “silent pass must not return” is a
  **comment-level contract**, fulfilled by `assert_drained()`.
- **The crack of “an array that someone forgot to append to.”** Currently, five functions each
  hand-write their call sequence. After unification, there is a single stage table, and a missing
  stage fails at compile time.

### Rejected Directions

- **Generic stage chain `Stage<A, B>`
  (`pipeline!(Lex -> Parse -> Typecheck<Ast> -> Proof<Ast> -> Ir)`)**—7 of the 11 inconsistencies
  (two dead-code-analysis implementations, W1006, W1003, monomorphization, role context, and IR
  generation/linking) **do not involve type continuity**. They are configuration questions of
  “should this analysis run?”; this approach also cannot express `Aggregation`, and would merely
  move the `check_module` / `check_module_collect_all` choice from the function layer to the type
  layer.
- **`dyn Stage` + runtime registration (`driver.register(Box::new(...))`)**—this abandons
  compile-time exhaustiveness: adding a stage no longer makes `dispatch` fail to compile, merely
  replacing “five functions each hand-write their calls” with “an array someone forgot to append
  to,” which is precisely the cause of the current 11 inconsistencies. The repository already
  contains a same-shaped counterexample: `ModuleDependencyGraph` / `affected_modules` /
  `ModuleCache` / `HotReloader` described under `docs/src/dev/design/check/` have zero
  implementations.
- **Fix only the bugs without changing the structure**—this can fix the two known bugs, but covers
  only one of the obligation fields. `Stage` would remain scattered across five functions, and the
  next divergence would continue to grow from there. **It must be done first** (as part of S1/S3),
  because the structural refactoring requires a known red test that proves the criterion is
  effective.
- **Make `proof_calls` public and add `debug_assert`**—`check_module` is a general entry point and
  does not know who its caller is, so `debug_assert!(<caller will handle>)` cannot hold;
  `#[must_use]` warns only when the field is discarded **as a whole**. This searches for the bug at
  the wrong layer: the bug lies in the orchestration layer, so detection must occur there.

## Known Limitations and Risks

- **Slimming down `orchestrator.rs` makes it harder to read in the short term.** After splitting the
  139-line `compile_project` into “a Program constructor + several driver arms,” readers must cross
  two files to understand the flow. This is the common cost of every refactor that centralizes
  wiring.
- **S3 significantly changes the diagnostic set, in the direction of exposing previously silent
  problems.** After the fix, users may report a batch of “new errors”—they are real bugs that simply
  were never reported. This must be stated explicitly in the CHANGELOG.
- **Switching the severity of `assert_drained()` requires manual field-by-field judgment.** Some
  obligation fields, such as `module_namespaces`, may deliberately have no consumer and should not
  produce a warning. S4 must review every field rather than applying a blanket rule.
- **The `Program` abstraction may be introduced prematurely.** If the stage sets of certain entry
  points remain unstable for a long time, `stages()` may degenerate into a free-form parameter that
  accepts a different array on every call, and the contract constraint becomes hollow.
  **Mitigation:** `test_program_stage_coverage` asserts that `stages()` can only come from the six
  predefined combinations.
- **Criterion dependency**: the vulnerability-fix criteria for S1/S3 depend on the vulnerability
  tests in the [Equivalence Criteria Document](07-equivalence-oracle.md) being established first.
  **If that document has not first established a multi-file corpus layer, S1 cannot be accepted**,
  because all 293 existing corpus entries use the single-file path and provide zero coverage for
  this class of defect. This document does not cover the IR verifier (`verify_loose`); that
  prerequisite work is outside its scope.
- **Correcting the layer order exposes previously silent `Unproven` results** (`equivalence` is
  absent from the pipeline, and the actual `termination` / `ownership` order is the reverse of the
  declared order). This is a diagnostic-set-change risk and must proceed independently.
- **Thread safety after converting the SMT backend to a singleton is not yet settled.**
  `backend.rs:13-19` states that `Solver` is only `Send`, not `Sync`, and the `Z3Backend` cache uses
  `RefCell`; after conversion to a shared singleton across compilation units, every access path must
  be confirmed to pass through `Mutex`.
- **Stage parallelization has not been evaluated.** Multi-file typechecking is naturally
  parallelizable, but parallelism can **mask order-dependency defects**, such as the actual order
  dependency between termination and ownership. This should be considered only after the equivalence
  criteria are stable.

>

## See Also

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — Four-layer
  model, stage contracts, criterion tiers
- [01-routing.md](01-routing.md) — Stage table and dependency-direction rules,
  `scripts/ci/check-module-boundary.py`
- [03-type-unification.md](03-type-unification.md) — Convergence of the three parallel type
  representations (this document introduces no fourth)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — wasm branch reachability cleanup;
  `checker/semantic_tokens.rs` `include!` refactoring
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C1–C6 tiers, three criterion layers,
  `test_multifile_proof_obligation_not_dropped` vulnerability criterion
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — Design source for Phase 2.5 proof-function execution
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — Reference
  code table for the `build.rs:19-55` gate
- `src/frontend/core/sema/checker/refinement.rs` — Explicit statement that “silent pass must not
  return” (originally `checker.rs:5165-5169`)
- `src/frontend/core/sema/layers/README.md` — Layer-order call table and the true identity of
  `equivalence` (no short-circuit)
- `src/frontend/core/sema/layers/predicate.rs:31-32` — Explicit rationale for hard-failing SMT
  initialization
- `src/frontend/core/sema/proof/smt/backend.rs:60` — Contract declaration that “the caller should
  degrade conservently” (contradicts `predicate.rs`)
- `src/frontend/core/sema/types.rs:16-107` — 16 downstream obligation fields that must be consumed
  (after the 3.4.4/3.4.5/3.4.9 cleanup)
- `src/frontend/core/sema/tests/rfc027_refined_transparency.rs:13-15` — Unit test's own admission
  that it “stops before pipeline”
- `tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx:12-13` —
  Corpus's own admission that it is “executed by pipeline.rs after check_module”
- `compile_playground` in `wasm/src/lib.rs` (compilation is performed through it by `run_code`) —
  the playground's fourth compilation caller (the single-file path, so it executes proof_execution)
- `wasm/Cargo.toml:10-18` — cdylib + wasm-bindgen are in the shim crate rather than the main crate
- `build.rs:19-55` — Build-time error-code gate and an example of this project's enforcement
  mechanisms

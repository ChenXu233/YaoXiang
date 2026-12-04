# Compilation Stage Contracts and the Obligation Ledger

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). See the main
> text of RFC-039 for the four-layer model, acceptance-criterion tiers, and execution-stage order;
> see [the index in this directory](index.md) for the purpose of each companion document.

## Purpose and Scope

This document is the construction blueprint for RFC-039's **L1 orchestration layer**. It addresses
one problem: **“Which stages ran in this compilation, which did not, and why?” is currently wired
manually across six paths and ten entry functions, with no single place able to answer the
question.**

The current state can be summarized in one sentence:

> **Invariants declared by the code are being violated by the architecture rather than by the
> logic.**

The comment inside `revalidate_refined` in `checker/refinement.rs` reads as follows (originally at
`checker.rs:5165`, relocated by P5 5.2.1): “Unproven → compile-time error, no fallback, no silent
pass… silent pass must not return.” Yet this invariant holds only on the **single-file path**:
proof-function constraints such as `x: Sorted(3)` silently pass on the multi-file `yaoxiang run`,
`yaoxiang check`, and LSP paths; the proof function is never executed, and no diagnostic is
produced.

### Coverage

- The `Stage` enum (exhaustively representable, not registered at runtime) and `StageScope`;
- The `Obligations` obligation ledger and `assert_drained()` settlement;
- A unified `Driver` (single `dispatch`) and the individual changes required for each of the ten
  entry functions;
- Stage-failure semantics (`Continue` / `Abort` / `Warn`) and diagnostic aggregation modes
  (`FailFast` / `CollectAll`);
- Every file and line number touched by these changes, compatibility impact, and implementation
  order.

### Not Covered

- The four-layer model, dependency-direction rules, and anti-rebound gate → `01-routing.md`
- Equivalence criteria (C1-C6 tiers and three layers of criteria) → `07-equivalence-oracle.md`
- Convergence of the three parallel type representations → `03-type-unification.md`; SSA conversion
  → `04-ssa.md`; frontend paradigm → `05-frontend-paradigm.md`
- Dead-code and wasm branch reachability cleanup → `06-cleanup-inventory.md`
- The four-layer model and decision registry → main text of RFC-039

### Division of Responsibility with RFC-039

RFC-039 defines the four-layer architecture and decisions; this document defines the shape of the L1
stage contract and the per-file change list. If this document conflicts with RFC-039, RFC-039 takes
precedence.

Equivalence criteria are executed under the **C2 (orchestration change)** category of the
[Equivalence Criteria Document](07-equivalence-oracle.md): identical diagnostic sets across entry
points + identical corpus behavior.

## Current State

> This entire section consists of **verified facts**, each accompanied by a file path and line
> number. Line numbers are based on `9e02e4db`.

### Stage boundaries are the only structural defect in which one mistake silently affects the entire repository

It differs in nature from the other two classes of defects (module boundaries and test wiring):

| Defect                | Typical manifestation               | Signal present?          |
| --------------------- | ----------------------------------- | ------------------------ |
| Lexical/syntax error  | Source code is wrong                | Yes, diagnostic emitted  |
| Type mismatch         | Type is wrong                       | Yes, diagnostic emitted  |
| Missing stage wiring  | A stage is never invoked            | **No signal whatsoever** |
| Unconsumed obligation | A field is populated but never read | **No signal whatsoever** |

The latter two share a defining characteristic: **failure does not produce an error**. Therefore,
they cannot be solved by “writing the code more carefully” or “performing a more rigorous
review”—code review can show what was written, but not **what was omitted**. This is precisely the
root cause identified in RFC-039: “This project treats ‘design’ as a documentation convention rather
than as an executable constraint.”

### Strong enforcement mechanisms already exist in this repository

The same repository already contains mature enforcement mechanisms; they simply have not been
extended to the stage layer:

- The **145 error codes** in `src/util/diagnostic/codes/` (137 E + 8 W) are subject to a
  **build-time hard gate** through `build.rs:19-55` and `tools/code-tables`, which compares them
  item by item against the RFC-013 code table; any discrepancy directly triggers `panic!` and
  rejects the build.
- `src/package/` (**76 files / 13,012 lines**, of which 6,227 lines, or 47.9%, are under `tests/`)
  has a high test density, and every module's test subtree is declared and wired—this is the most
  completely wired test area in the repository and can serve as a formal reference for stage-layer
  gates.

**The design capability is sufficient. What is missing is “an equally strong gate at the
orchestration layer as well.”**

(Line-count convention: `(Get-Content).Count`; see the “Line-count convention” section of
`06-cleanup-inventory.md`.)

### Six compilation paths and ten entry functions

| #   | Path                       | Entry function                                        | Location                                         | Compilation path used                                                                                                 |
| --- | -------------------------- | ----------------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| 1   | **Single-file pipeline**   | `Pipeline::run`                                       | `src/frontend/pipeline.rs:154-173`               | Constructs `Program { kind: SingleFile }` + invokes Driver                                                            |
| 2   | **Single-file wrapper**    | `Compiler::compile` / `Compiler::compile_with_source` | `src/frontend/compiler.rs:95` / `106`            | Wraps `Pipeline`                                                                                                      |
| 3a  | **Multi-file compilation** | `orchestrator::compile_project`                       | `src/frontend/module/orchestrator.rs:131-167`    | Constructs `Program { kind: MultiFile, aggregation: FailFast }` + invokes Driver                                      |
| 3b  | **Multi-file checking**    | `orchestrator::check_project`                         | `src/frontend/module/orchestrator.rs:188-213`    | Constructs `Program { kind: Check, aggregation: CollectAll }` + invokes Driver (12 stages; IR remains in memory only) |
| 3c  | **LSP within a project**   | `orchestrator::analyze_source_in_project`             | `src/frontend/module/orchestrator.rs:239-276`    | `Program { kind: Lsp }`; one compilation simultaneously produces diagnostics and the semantic data plane              |
| 3d  | **Embedded std**           | `orchestrator::compile_embedded_module`               | `src/frontend/module/orchestrator.rs:999-1034`   | `Program { kind: Embedded }` (standalone ModuleIR followed by merging)                                                |
| 4a  | **CLI single-file**        | `lib::run_file`                                       | `run_file` in `src/lib.rs`                       | → `run_with_source_name` → path 1                                                                                     |
| 4b  | **CLI multi-file**         | `lib::run_project`                                    | `run_project` in `src/lib.rs`                    | → `compile_project` (path 3a)                                                                                         |
| 5   | **LSP / `yaoxiang check`** | Project branch of `lsp::handlers::diagnostics`        | Starting at `src/lsp/handlers/diagnostics.rs:11` | Within a project, goes through `analyze_source_in_project` (Lsp form); see the same file for the single-file branch   |
|     |                            | `check_files_with_diagnostics`                        | `src/util/diagnostic/mod.rs:795-855`             | After grouping, uniformly uses `check_project` (`check_single_file` has been removed)                                 |
| 6   | **wasm playground**        | `run_code` / `test_compile`                           | `run_code` / `test_compile` in `wasm/src/lib.rs` | `compile_playground` (`Program { kind: WasmPlayground }` + `Driver::run`) → path 1                                    |

The five stages of the single-file path (`pipeline.rs`):

| Stage               | Call site     | Implementation                                                            |
| ------------------- | ------------- | ------------------------------------------------------------------------- |
| lexing              | `149`         | `run_lexing` (`230-239`)                                                  |
| parsing             | `161`         | `run_parsing`                                                             |
| typecheck           | `173`         | `run_typecheck` (`268-285`)                                               |
| **proof_execution** | **`187-203`** | `run_proof_execution` (`306-311`)—RFC-027 Phase 2.5                       |
| ir_generation       | `205`         | `run_ir_generation`, with **monomorphization embedded in it** (`381-389`) |

### Eleven inconsistencies in stage coverage

The table below provides evidence cell by cell. **An empty cell does not mean that the entry point
“does not do this,” but rather that “no code in that entry point does this”**—which is precisely the
essence of the defect.

| #   | Stage / behavior                                         | `pipeline` (single-file)                            | `compile_project`                                                          | `check_project`                                              | `analyze_source_in_project` (LSP)  | `compile_embedded_module`                     |
| --- | -------------------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------- | --------------------------------------------- |
| 1   | **proof_execution**                                      | **Yes** `187-203`                                   | **No**                                                                     | **No**                                                       | **No**                             | **No**                                        |
| 2   | Dead-code analysis                                       | Yes `275-278` (gated by `config.dead_code.enabled`) | **No**                                                                     | Yes `356-377` (role-aware, no configuration gate)            | **No**                             | **No**                                        |
| 3   | W1006 local-module shadowing                             | **No**                                              | **No**                                                                     | Yes `336-348`                                                | **No**                             | **No**                                        |
| 4   | W1003 unused imports                                     | Yes (`277` collects `type_result.warnings`)         | **Collected but never emitted**                                            | Yes `350`                                                    | **No**                             | **No**                                        |
| 5   | W1001/W1002 dead-code family                             | Yes (same as 2)                                     | **No**                                                                     | Yes (same as 2)                                              | **No**                             | **No**                                        |
| 6   | **Monomorphization**                                     | Yes `381-389` (gated by `config.mono.enabled`)      | **No**                                                                     | Not applicable                                               | Not applicable                     | **No**                                        |
| 7   | Typecheck branch                                         | `check_module`                                      | `check_module` (`124`), **returns immediately on the first error** (`132`) | `check_module_collect_all` (via `315` → `493`), collects all | `check_module_collect_all` (`493`) | `check_module` (`1386`)                       |
| 8   | File discovery                                           | Not applicable                                      | `discover` (`101`, discards `used_by`/`shadow_events`)                     | `discover_with_used` (`275`)                                 | `discover` (`454`)                 | Not applicable                                |
| 9   | Role context (`surfaces`/`test_rules`/`roles::classify`) | **No**                                              | **No**                                                                     | Yes (`321-328`)                                              | **No**                             | **No**                                        |
| 10  | Global slot allocation                                   | Not applicable                                      | Yes, `allocate_global_slots` (`147`)                                       | **No**                                                       | **No**                             | **No**                                        |
| 11  | IR generation + qualified-name rewriting + linking       | Yes (`205`)                                         | Yes (`152-236`)                                                            | **No**                                                       | **No**                             | Yes (standalone ModuleIR followed by merging) |

> **Review note (WBS 3.4.3, cell-by-cell verification on 2026-10-07):** this table is the diagnostic
> snapshot of the `9e02e4db` baseline and is retained unchanged. Current-state differences after P3:
>
> - **Row 1 has been fixed**: the five entry points share the same implementation in
>   `frontend/proof_execution.rs` for proof_execution (pipeline + four orchestrator entry points),
>   so the sole-consumer defect no longer exists.
> - **Rows 2/4/5 have been fixed** (WBS 3.4.6, user decision “do it” on 2026-10-19): multi-file
>   `run` now emits W1003 and the dead-code-family warnings, and the W-code sets of the four paths
>   (single-file run / multi-file run / single-file check / multi-file check) have been
>   normalized—the single source of truth is the shared implementation on the `dead_code_analysis`
>   arm.
> - **Row 6** (monomorphization exclusive to single-file) → assigned to WBS 3.4.8 (prerequisite
>   4.1.3; potential-risk defect not yet proven).
> - **Row 7**, the `check_module` / `check_module_collect_all` dual entry points → assigned to 4.2.7
>   (driven by the `Aggregation` parameter).
> - The code-side reference to “decision #434” previously had no registry entry in the docs—it has
>   now been registered as RFC-039 **D57**.
> - **Asymmetry in embedded std inclusion (new fact outside the table, registered on 2026-10-09):**
>   the single-file path unconditionally injects std.list through `merge_embedded_std_ir` (required
>   for desugaring `for` loops, a hard #117 switch), whereas multi-file `discover` previously
>   recognized only explicit `use` statements—`for` loops within a project compiled successfully and
>   failed at runtime with E6006 (proven by a probe). This has been fixed and WBS 4.10.2 closed; the
>   related “multi-file is missing the single-file parse hard-abort quirk” is tracked as WBS
>   4.10.1—**and has also been fixed** (landed immediately after 4.2.2; the Check path was
>   downgraded to per-file collection). This audit method examines the “stage coverage and field
>   consumption” dimension; this item is a difference in compilation-unit membership and fell
>   outside that dimension.
>
> - **Embedded std registration-surface coverage (found during 4.2.5 implementation, already
>   fixed):** the Registry arm repeatedly harvests registrations for the embedded std unit using
>   `extract_module_info`, which can overwrite the native half registered through `with_std()` (the
>   native half is lost, e.g. `result.is_err`, causing std.test to report a false E1043). This audit
>   identified a third missed dimension: the merge semantics of “two registration sources for the
>   same module key”—the single-file path forms its registry only once through `with_std()`, whereas
>   the multi-file/Check Registry arm must insert unit by unit to achieve coverage.

**Two points require precise wording; otherwise they will be stated incorrectly:**

- **Rows 4/5 have been fixed (WBS 3.4.6):** the W-code sets of the four paths—multi-file `run`,
  single-file `run`, single-file `check`, and multi-file `check`—have been normalized, with the
  single source of truth in the dead-code analyzer. Rows 4/5 in the table are a snapshot from the
  time of the audit.
- **The `main` entry criterion has been normalized**: `check_project` and `compile_project` share
  the `Stage::RoleClassification` arm. That arm holds both signals—`ExplicitSurfaces.bins` (the
  manifest-declared surface) and `is_bin_role` (whether a manifest exists)—instead of each applying
  a separate criterion.

### Correctness defect: proof obligations are silently discarded (complete evidence chain)

**This is the core of the document. All eight steps below can be independently verified.**

**Step 1—there is exactly one obligation-production site.**
`src/frontend/core/sema/layers/predicate.rs:232-239` is the **only** place in the entire repository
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
the proof function must actually be executed before they can be determined.”

**Step 2—the consumer is inside the checker, but it only emits and does not consume.**
`src/frontend/core/sema/checker.rs` has **three isomorphic branches** that handle
`ProofResult::Unproven`:

| Branch                                                                                     | Location                                                                                                                          | Behavior                |
| ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Parameter-refinement validation (`revalidate_refined`, originally `checker.rs:5164`)       | `if calls.is_empty()` → infers a hard error (originally `5170-5177`); `ctx.proof_calls.extend(calls.clone())` (originally `5179`) | **Emits no diagnostic** |
| Call-site argument validation (`check_call_arg_refinements`, originally `checker.rs:5306`) | Infers a hard error (originally `5308-5316`); `ctx.proof_calls.extend(calls)` (originally `5318`)                                 | **Emits no diagnostic** |
| Return-position obligation (`check_return_refinement`, originally `checker.rs:5420`)       | Infers a hard error (originally `5442-5446`); `ctx.proof_calls.extend(calls)` (originally `5448`)                                 | **Emits no diagnostic** |

The comment inside `revalidate_refined` in `checker/refinement.rs` originally read as follows
(originally `checker.rs:5165-5169`):

> `RFC-027 §4/§9: Unproven → compile-time error, no fallback, no silent pass.` …
> `This branch therefore becomes a real line of defense rather than a speculative fallback: silent pass must not return.`

In other words, the author knew that “emitting no diagnostic” was a defect and explicitly classified
it as a **known intermediate state with nowhere to go**, on the design assumption that “someone must
eventually read `proof_calls`.”

**Step 3—the field is indeed populated in the result.** `check_module_impl` declares a local
`proof_calls` and collects into it (originally `checker.rs:1234-1235`), then writes it into
`TypeCheckResult` as `proof_calls, // Phase 2.5 pre-registration of proof-function obligations`
(originally `:1439`). The field is defined at `types.rs:29`.

**Step 4—there is exactly one read site in the entire repository.** In production code,
`TypeCheckResult.proof_calls` (`types.rs:29`) is read in **only one place**:
`src/frontend/pipeline.rs:187`, where it is passed as an argument at `189`:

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
(originally `:1234/4564/5494`); the identically named field of `ProofResult` in `verdict.rs:61`; and
`tests/rfc027_*.rs`, which reads `ProofResult`.)

**Step 5—all four orchestrator entry points bypass that layer.** The `compile_project` (`99`),
`check_project` (`273`), `check_source_in_project` (`450`), and `compile_embedded_module` (`1374`)
functions in `src/frontend/module/orchestrator.rs` **do not call `pipeline.rs`**; they call
`TypeChecker::check_module` directly (`124` / `493` / `1386`). Consequently, they cannot even reach
the sole read site at `pipeline.rs:187`.

**Step 6—consequence: refinement obligations in the standard library itself also take the discard
path.** `compile_embedded_module` (`1374`, with the `check_module` call at `1386`) is responsible
for compiling embedded std. This means that **the embedded std module's own proof obligations are
likewise not executed**.

**Step 7—consequence: constraints silently pass.** `y: Sorted(3) = 5`
(`Sorted: (x: Int) -> Type = { ... }`) **compiles successfully, runs successfully, and produces no
diagnostic** on the multi-file, check, and LSP paths. The proof function is never called.

**Step 8 (supplementary verification)—there is a second silent discard point within the layer.**
When `check_module_impl` handles the ownership-layer result (originally `checker.rs:1303-1314`):

```rust
// Originally checker.rs:1313 (now inside check_module_impl)
ProofResult::Unproven { .. } => {}
```

**The ownership layer's `Unproven` is swallowed by an empty match arm, with no diagnostic and no
accounting.** This directly contradicts the promise at the `5164` branch that “silent pass must not
return,” and it is **independent of the orchestrator problem**—even if the entry layer is completely
fixed, this location will still remain silent. (Timing: it should be handled in the same batch as
the obligation ledger because it is the same class of problem.)

### Why the tests did not catch it

**`tests/integration/multifile.rs` (726 lines / 27 `#[test]` functions) has zero matches for the
three keywords `Sorted`, `proof`, and `refin`.** Proof obligations on the multi-file path have zero
coverage.

The three RFC-027 unit tests (`src/frontend/core/sema/tests/rfc027_phase25_proof_fn.rs`,
`rfc027_refined_transparency.rs`, and `rfc027_return_refinement.rs`) do assert that `proof_calls` is
non-empty—for example, `rfc027_return_refinement.rs:350-359` asserts that a `SumUpTo` call exists in
`result.proof_calls`. However, they **all go through `check_source` →
`checker.check_module(&module)`** (`rfc027_return_refinement.rs:45/75`,
`rfc027_refined_transparency.rs:27/57`), and therefore **stop immediately before `pipeline.rs`**.

The test files' own documentation comments already state this point.
`rfc027_refined_transparency.rs:13-15`:

> `This file asserts only what check_module can see. Proof calls (E4018) are executed by pipeline.rs after check_module, so refinement-violation cases are at the .yx layer.`

**This is exactly the shape of the problem: the tests verify that “the obligation has been
populated,” whereas the bug is that “the consumer never reads it.”** A test that exercises only the
producer and not the consumer is inherently immune to this class of defect.

### Stronger finding: the main corpus for the equivalence criteria uses the single-file path

The [Equivalence Criteria Document](07-equivalence-oracle.md) defines an end-to-end differential
comparison of the 293 `.yx` files in `tests/yaoxiang/` as the **third-layer criterion** and the
primary acceptance mechanism for C2 stages. In practice:

- There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (zero matches across the
  entire directory).
- Therefore, `check_files_with_diagnostics` (`diagnostic/mod.rs:565`) takes the `standalone` branch
  for every corpus file (`614-616`) → `check_single_file` (`623-661`) →
  `Compiler::compile_with_source` (`635`) → `Pipeline::run` → **proof_execution is executed**.
- In other words, **all 293 corpus files take the single-file path, all cover proof_execution, and
  none cover the multi-file path.**

`tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx` is direct
evidence of this point. The file is annotated with `// expect: compile-error E4018` (line 15), and
its header comment states on line 7 that “Status: ❌ should be rejected at compile time”—**it passes
precisely because it takes the only path that executes proof functions**.

**Conclusion: the third-layer criterion needs an additional multi-file corpus layer; otherwise it
cannot serve as the acceptance mechanism for this document.** See “Implementation Points” S1.

### Obligation fields: 16 “production implies contract” fields with no mechanical guarantee

There are **16 fields** in `TypeCheckResult` in `src/frontend/core/sema/types.rs` whose
documentation comments explicitly state “produced by stage X → consumed by stage Y”; in other words,
they are inherently **cross-stage obligations**:

| Field                        | Producer → Consumer                                                                                                                                                                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `proof_calls`                | typecheck → **proof_execution**                                                                                                                                                                                                                 |
| `release_plan`               | ownership → IR generation (**keyed by `PlanId`**: read at `ir_gen.rs:360` (`type_result.release_plan.clone()`), used at `:3103` (`ReleasePlan::consume`); completion marker at `:1095`)                                                         |
| `escaped_refs`               | ownership → IR generation                                                                                                                                                                                                                       |
| `instantiation_requests`     | typecheck → monomorphization (`pipeline.rs:381`)                                                                                                                                                                                                |
| `existential_coercions`      | typecheck → IR generation                                                                                                                                                                                                                       |
| `implementation_proofs`      | typecheck → IR generation                                                                                                                                                                                                                       |
| `sum_types`                  | typecheck → IR generation                                                                                                                                                                                                                       |
| `sum_type_param_names`       | typecheck → IR generation                                                                                                                                                                                                                       |
| `type_identity_by_local_key` | typecheck → lowering (name written → **type identity**; lowering's write boundary implementation and guard tests read it; D64 §2.5, “identity must not be inferred from the name string”)                                                       |
| `operator_dispatches`        | typecheck → IR generation (span-keyed)                                                                                                                                                                                                          |
| `overload_resolutions`       | typecheck → IR generation (**`PlanId`-keyed**—call-site identity: produced at `inference/expressions.rs:4550`, consumed at `ir_gen.rs:7697` / `:7772` (`OverloadResolutions::get`); completion marker at `:1097`)                               |
| `try_expr_impls`             | typecheck → IR generation (span-keyed: implements the **type identity** + success payload + residual payload; all three are settled together by one `query_try_impl`; IR uses this to name four methods and assign their result types)          |
| `match_scrutinee_types`      | typecheck → IR generation (span-keyed)                                                                                                                                                                                                          |
| `module_namespaces`          | typecheck → IR generation                                                                                                                                                                                                                       |
| `record_models`              | typecheck (one declaration pass) → IR generation (quantifier propagation; from B.2 onward, witness-field `TypeDeclField.quantity` and constructor-argument/default-value population both read this table)                                       |
| `expr_result_types`          | typecheck → IR generation (**`PlanId`-keyed**—call-site identity: produced by the Call arm of `inference/expressions/expr.rs`, consumed by `lower/query.rs::expr_value_type`; export points converge, and unconverged entries are not exported) |

> **Line-reference convention**: this table registers only field names and “producer → consumer”; it
> does not anchor line numbers—line numbers inevitably drift after a correct implementation is
> changed (by inserting a comment or field), and under [coding-rules](../coding-rules.md) 7.1 this
> is a “frozen implementation choice.” The corresponding F4/F5 anchor gates were retired on
> 2026-12-01.

**Reclassification record (3.4.9, user decision A on 2026-10-13):** the original row 14,
`interface_impl_registry` (`types.rs:49`), has been **reclassified as an in-tree fact**—by design,
it is consumed within a phase by typecheck and has zero cross-stage reads; it is not an obligation:

- **In-phase consumption sites (live)**: `operator_interfaces.rs:623` (operator query reads
  `env.interface_impl_registry`), seven constraint-solving queries in `inference/expressions.rs`
  (`:1514` / `:1646` / `:3151` / `:3876` / `:3899` / `:4400` / `:4408`), the read-only accessor at
  `checker.rs:214-217`, and injection into `body_checker` at `checker.rs:974`.
- **Zero cross-stage reads (direct proof)**: `git grep -n 'interface_impl_registry' -- src/middle` →
  empty; the `src/driver` side contains only the ledger's own registration and documentation
  (removed during this round).
- **Disposition**: delete the documentation comment's declaration that the field is a “mirror for
  middle-side/LSP consumption”; retain the field and its in-phase consumption. The field is
  registered in `NON_OBLIGATION_FIELDS` in `src/driver/obligations.rs` (with a rationale). If LSP
  genuinely needs the table in the future, register it through 4.6.x; **do not invent a consumer in
  this round**.

**These fields cross layers keyed by `PlanId` (structural identity of statements/call sites),
`Span`, or name tables.** The Equivalence Criteria Document already points out that mismatches in
span-keyed contracts can “fail silently, with no error whatsoever” (`ReleasePlan` is a typical case:
if the two sides compute spans differently in any respect, a `Drop` instruction silently
disappears).

Why did `release_plan` survive while `proof_calls` died? The difference is **structural, not
accidental**:

- The consumer of `release_plan`, `ir_gen.rs:360`
  (`release_plan: type_result.release_plan.clone()`), is inside `generate_ir_with_context`, and
  `compile_project:154-156` **happens to pass the complete `&TypeCheckResult` to it**—the consumer
  is in a downstream module, and that downstream module lies on every entry point's required path.
- The consumer of `proof_calls` is at the **top level** of `pipeline.rs`, which belongs to **another
  entry-point implementation**. The four orchestrator entry points never pass through the
  `pipeline.rs` layer.

**Verified fact**: the repository currently has **no mechanism whatsoever** that guarantees these 16
fields are consumed. The only “protection” is that `ReleasePlan` happened to hitch a ride with IR
generation.

### Registry of non-obligation fields: channel / in-phase / in-tree-fact fields in `TypeCheckResult`

**`NON_OBLIGATION_FIELDS` (9 entries)**: every field in `TypeCheckResult` that is not a cross-stage
obligation is registered individually (field name + rationale), complementing the “§Obligation
Fields” table above:

| Field                     | Why it is not a cross-stage obligation (key point)                                                                                                                                                                                                                                                                                                         |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `module_name`             | Unit-identity metadata (zero matches in `src/middle`)                                                                                                                                                                                                                                                                                                      |
| `diagnostics`             | Error-diagnostic channel (an existing channel, not “production implies contract”)                                                                                                                                                                                                                                                                          |
| `bindings`                | Has cross-stage reads (`ir_gen.rs:735/:5034`), but the documentation comment does not declare a cross-stage contract ⇒ not incorporated                                                                                                                                                                                                                    |
| `local_var_types`         | Used for diagnostic rendering (`ir_gen.rs:852/:4543/:4794`), same as `bindings`—no declared contract                                                                                                                                                                                                                                                       |
| `semantic_db`             | Consumer is LSP (from 4.6.1 onward, emitted through the `DriverOutcome.semantic_db` channel, `src/lsp/server.rs:482`); not a compilation-stage obligation                                                                                                                                                                                                  |
| `trait_table`             | Cross-stage reads at `ir_gen.rs:4336/:6867`; documentation comment does not declare a contract                                                                                                                                                                                                                                                             |
| `warnings`                | Warning-diagnostic channel (same category as `diagnostics`)                                                                                                                                                                                                                                                                                                |
| `interface_impl_registry` | In-tree fact (3.4.9 user decision A; see the in-phase consumption sites in “§Obligation Fields”)                                                                                                                                                                                                                                                           |
| `method_def_ir_names`     | Cross-stage mapping (typecheck produces mixed names by method-declaration `PlanId` → IR generation reads only the name, WBS 7c.3); a miss produces a loud E3005 failure with no silent surface; consumption granularity is per declaration rather than non-emptiness per unit, so the ledger's “unit production implies delivery” criterion does not apply |

**Why this is not “wiring up consumers”**: creating downstream consumers for these fields would
invent spurious obligations and disguise “no cross-stage consumption is needed by design” as a
contract defect. The correct closure mechanism is **reverse containment**—the set of
`TypeCheckResult` fields = obligation inventory ∪ non-obligation registry (hard-checked by criterion
1 of `scripts/ci/check-obligations.py`: adding a field without registration, deleting a field
without synchronization, a non-obligation entry without a rationale, or overlap between the two
tables all fail immediately).

### Four additional contract defects in the proof layer

The following all come from analysis of the proof layer and are independent of the entry-point
divergence, but all belong to the class of “stage contracts are not enforced.”

**(a) Layer order is declared only in documentation; there is no mechanical enforcement, and the
`equivalence` layer is not in the pipeline.**

`src/frontend/core/sema/layers/README.md` describes the actual invocation order of
`checker.rs::check_module_impl` (located by function name/driver point; line numbers are taken from
the current tree):

| Actual order | Call site                                                                                                                                                                                                                        | Corresponding layer |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1            | Refinement traversal driver `predicate::check_predicate` (two sites: `revalidate_refined` carries the E2030 criterion; `judge_refined_obligation` is the sole decision unit shared by call-site and return-position obligations) | `predicate.rs`      |
| 2            | `termination::TerminationChecker::check_module`                                                                                                                                                                                  | `termination.rs`    |
| 3            | `ownership::check_ownership`                                                                                                                                                                                                     | `ownership.rs`      |
| 4            | Type-constraint solving `env.solver().solve()` (not under `layers/`)                                                                                                                                                             | —                   |
| —            | `equivalence::check_type_equivalence`—**zero invocations in `checker.rs`** (narrowed to `pub(crate)` in P10 S5)                                                                                                                  | `equivalence.rs`    |

The layer-number labels (`equivalence.rs` = 0, `ownership.rs` = 1, `predicate.rs` = 3) exist only in
each module's own header comments and do not correspond to the invocation order; the README has no
“number → invocation timing” mapping.

`equivalence` is used only as an `is_subtype` utility by `inference/assignment.rs:17` and is
unrelated to `ProofResult`. At the same time, **there is no short-circuit
whatsoever**—`check_module_impl` adds termination errors one by one with `add_error` and then
continues downward, so “an upper layer does not run when a lower layer fails” is not a fact.

**(b) The SMT backend has three acquisition strategies and two failure philosophies.**

> **Review note (2026-10-07):** the hard-failure panic was removed by P3's 3.3.1 (the SOLVER slot
> was made optional; absence conservatively degrades to `SMTResult::Unknown`); “silent skip (not
> injected)” was supplemented with a W1081 signal by 3.4.2. Unification of the three forms
> (singletonization) is to be executed under **RFC-039 D58**, with the real fix at
> `proof/smt/backend.rs` (adding a process-wide shared singleton + a `with_shared_solver` closure
> interface). The `default_solver() → &'static` formulation in the change list for document 02 is
> governed by D58 (a bare `&'static` reference is infeasible: `dyn Solver` is not `Sync`).

| Consumption site                                                                           | Acquisition strategy                                     | When the solver is unavailable                               |
| ------------------------------------------------------------------------------------------ | -------------------------------------------------------- | ------------------------------------------------------------ |
| `predicate.rs:34-36`                                                                       | Global `static SOLVER: LazyLock<Mutex<Box<dyn Solver>>>` | **`.expect("Z3 solver initialization failed…")` → panic**    |
| `termination.rs` (injected through `check_module_impl`, originally `checker.rs:1265-1268`) | Injected at construction time via `with_solver_owned`    | `None` → **silently skipped** (not injected)                 |
| `ownership.rs:627` (back-edge-cut decision)                                                | Calls `default_solver()` **on every invocation**         | `None => return false` (`629`) → conservatively does not cut |

The comment at `predicate.rs:31-32` explicitly chooses hard failure: “Initialization failure remains
a **hard failure**: softening it would misdiagnose ‘Z3 is not installed’ as ‘the constraint exceeds
the solver's capability’.” By contrast, the contract documentation at `backend.rs:60` states:
“`None`: backend unavailable… **the caller should degrade conservatively**.” **Two philosophies
coexist in the same codebase, and the hard-failure path panics instead of returning an error.**

**(c) Every back-edge decision creates a new Z3 context, making the cache effectively useless.**
`ownership.rs:627` calls `default_solver()` on the hot path of back-edge-cut decisions. Meanwhile,
`src/frontend/core/sema/proof/smt/backend.rs:67-72`:

```rust
pub fn default_solver() -> Option<Box<dyn Solver>> {
    match super::z3_backend::Z3Backend::new() {
        Ok(b) => Some(Box::new(b)),
        Err(_) => None,
    }
}
```

**This is a factory function, not a singleton**—every call executes `Z3Backend::new()`, creating a
new Z3 context. The cache field of `Z3Backend` (`cache: RefCell<HashMap<u64, SMTResult>>` in
`proof/smt/z3_backend.rs:26`) is **instance-local**, while the documentation comment at
`z3_backend.rs:17` states that “SMT query results are cached in `cache`.” Because it is not shared
across calls ⇒ **the cache can never be hit in this invocation mode**.

(For comparison: the `LazyLock` at `predicate.rs:34-36` is indeed a singleton. It is the same
backend with two lifecycle strategies.)

**(d) The checker silently degrades, and its comments do not match reality.** The two `body_checker`
fallbacks in `check_module_impl` (originally `checker.rs:1283-1287` and `1289-1293`):

```rust
let ledger = self.body_checker.as_ref()
    .map(|bc| bc.var_type_ledger().clone())
    .unwrap_or_default();          // body_checker is None → empty type ledger
let call_ownership = self.body_checker.as_ref()
    .map(|bc| bc.call_ownership.clone())
    .unwrap_or_default();          // body_checker is None → empty call-ownership table
```

When `body_checker` is `None`, ownership checking receives an **empty type ledger and empty call
table** and proceeds as usual—ownership analysis degrades to “nothing conflicts,” **without any
warning**. (Recommended handling: record it as a warning-level diagnostic, or at least leave a trace
in the obligation ledger.)

The comment in `check_module_impl` says that termination checking runs “after type checking and
before constraint solving.” In reality, `self.env.solver().solve()` runs after it (originally
`checker.rs:1320`; termination originally `:1256`, ownership originally `:1296`)—**the “before” in
the comment is actually “after two layers.”**

### Current wasm state: hosted by a shim crate, with live branches across 29 files

The wasm target **has been built and is built in CI**; the `cdylib` is not in the main crate but in
a separate shim crate.

| Fact                                                                                          | Evidence                                                                                                                                                                                                                                                                                                           |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Main crate contains only `rlib`                                                               | `Cargo.toml:29-31`                                                                                                                                                                                                                                                                                                 |
| **The shim crate provides `cdylib` + `wasm-bindgen`**                                         | `wasm/Cargo.toml:10-11` (`crate-type = ["cdylib"]`), `wasm/Cargo.toml:18` (`wasm-bindgen = "0.2"`)                                                                                                                                                                                                                 |
| The shim depends on the main crate (`rlib`) as a library                                      | `wasm/Cargo.toml:17` `yaoxiang = { path = "..", default-features = false }`                                                                                                                                                                                                                                        |
| The main crate has a wasm-target dependency section                                           | `Cargo.toml:139-140` `[target.'cfg(target_arch = "wasm32")'.dependencies]` / `web-time = "1"` (`Cargo.toml:131-137` is the corresponding non-wasm section: tokio/ureq/tempfile)                                                                                                                                    |
| The shim directory is excluded from the main workspace                                        | `Cargo.toml:3` `exclude = ["wasm", ...]`                                                                                                                                                                                                                                                                           |
| **CI has four wasm builds**                                                                   | `_build-wasm.yml` (reusable workflow, `:77` `wasm-pack build --target web --out-name yaoxiang`); callers `dist-release.yml:267-273` (artifact `yaoxiang-wasm`), `docs-deploy.yml:23-56` (unpacked into `docs/src/.vitepress/public/wasm`, i.e. the playground), `nightly.yml:110-114`                              |
| The Z3 wasm static library is prebuilt with Emscripten and published in the `z3-wasm` Release | `_build-z3-wasm.yml` (build and publish; `:12` onward explains the rationale for pinning the Release); consumer `_build-wasm.yml:43` fetches the fixed URL `z3-wasm-4.16.0.tar.gz`; **a download failure is a hard error** (`:50` reports `::error::` and aborts; see #435), no longer a warning-level degradation |
| **29 files** contain the literal `wasm32`                                                     | Of these, **22** have actual `#[cfg(...)]` attributes, while the other 7 only mention it in documentation (see the “F2 Assessment” subsection of `06-cleanup-inventory.md` for the list and per-item assessment)                                                                                                   |
| `orchestrator.rs`: 16 occurrences                                                             | 10 attributes (4 positive + 6 negative) + 6 comments                                                                                                                                                                                                                                                               |
| `src/lib.rs`: 11 occurrences                                                                  | All attributes (`28/31/33/47/145/147/151/170/187/196/269`)                                                                                                                                                                                                                                                         |

**Conclusion: the `#[cfg(target_arch = "wasm32")]` branches across these 29 files are
load-bearing.** They determine which main-crate APIs `wasm/src/lib.rs` (152 lines) can call on the
wasm target—`src/lib.rs:151/170/187` gate off `run_file` / `run_project` / `build_bytecode` entirely
(all three require `std::fs`), while the shim takes a different path.

**This produces a fact directly relevant to this document**: the playground entry point
`compile_playground` in `wasm/src/lib.rs` (`:84`) constructs `Program { kind: WasmPlayground }` and
passes it to `Driver::run` (the JS-side entry point is `run_code`, `:122`)—**the single-file path**.
Therefore:

| Path consuming `proof_calls`                              | Executes proof functions? |
| --------------------------------------------------------- | ------------------------- |
| Single-file CLI (`run_file` in `src/lib.rs`, `:152`)      | **Yes**                   |
| wasm playground (`run_code` in `wasm/src/lib.rs`, `:122`) | **Yes**                   |
| `build_bytecode` (`src/lib.rs`, `:188`)                   | **Yes**                   |
| Multi-file `run` (`compile_project`)                      | **No**                    |
| `check` (`check_project`)                                 | **No**                    |
| LSP within a project (`analyze_source_in_project`)        | **No**                    |

In other words, **the existence of `wasm/` changes “proof_execution has only one consumer” into “it
has three,” but all three are on the single-file side.** This path is covered by
`ProgramKind::WasmPlayground` (`src/driver/program.rs:31`), which shares the same single-file stage
table as `SingleFile` (`:135`).

(Cleanup scope—which of the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative) are
unreachable in playground scenarios—is assigned to the “F2 Assessment” subsection of
`06-cleanup-inventory.md`: four wasm arms are unreachable at playground runtime but load-bearing at
compile time; six `not(wasm32)` arms are load-bearing on the native three stage tables; there is no
low-risk item that can be deleted directly. The wasm target has already been built, and these
branches are not an open question.)

---

## Target Design

### 1. Stage model: the `Stage` enum (exhaustively representable, not registered at runtime)

**Core constraint: `Stage` is a compile-time exhaustively representable enum; runtime registration
is forbidden.** The reason is that Rust's exhaustive `match` can enforce at compile time that “a new
stage must be handled by the orchestration layer”—precisely the mechanism already proven effective
by the opcode table (RFC-039 routing table B).

```rust
// src/driver/stage.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    VendorConsistency,  // Vendor consistency verification          Project
    Discovery,          // File discovery                  Project
    Parsing,            // Lexical + syntactic analysis               PerModule
    Registry,           // Module registry construction            Project
    RoleClassification, // Role classification (Script/Bin/…)   Project
    Typecheck,          // Type checking (including embedded proof layer)   PerModule
    DeadCodeAnalysis,   // Dead-code-family analysis              Project
    ProofExecution,     // Compile-time execution of proof functions         PerModule
    GlobalSlotAlloc,    // Global slot allocation              Project
    IrGeneration,       // AST → ModuleIR            PerModule
    Monomorphization,   // Monomorphization                    Project
    Linking,            // Cross-module linking / IR merging       Project
}

impl Stage {
    /// All stages. When a variant is added, this array and the exhaustive match in `dispatch` will fail to compile.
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
once—this eliminates questions such as whether `orchestrator.rs` should invoke
`allocate_global_slots` once per file, which currently require human reasoning.

**The stage table is ordered topologically rather than alphabetically**, because failure propagation
depends on order.

#### Implementation correction of stage order (based on data flow)

**Order is determined by data flow**:

1. **`Parsing` precedes `Registry` / `RoleClassification`**: signature collection
   (`extract_module_info`) and `ast_has_main` both consume AST products; hiding parsing inside the
   Registry arm would make the stage table misrepresent the data flow, and multi-file parsing would
   increase from one pass to two. Parse failures follow Rust-style collection semantics: the Check
   path degrades to per-file diagnostic collection, with the affected file leaving the compilation
   unit (not entering the registry, causing importers to report E5001); the MultiFile path retains
   hard abort (under FailFast, a bad file cannot produce IR, which is the correct semantics and a
   long-term invariant).
2. **`Monomorphization` follows `IrGeneration`**: monomorphization consumes IR products
   (`Monomorphizer::monomorphize(&ir, …)`, pipeline.rs).
3. **The Check form executes according to the topological order of `Stage::ALL`**: dead-code
   analysis precedes proof (there is no data dependency between them, and the diagnostic sets are
   identical—C2 set semantics, with only intra-file diagnostic ordering normalized); the single-file
   path embeds dead-code analysis inside typecheck before proof, which is already within the ALL
   order.
4. **The Check form has 16 data-dependency edges**: `RoleClassification` consumes Discovery's
   `used_by` edge set, and `DeadCodeAnalysis` consumes Discovery's W1006 shadowing events. E3020
   entry validation is in the `RoleClassification` arm (Check has no Linking stage, so the arm
   holding surfaces and AST is responsible for validation); intra-file diagnostic order = stage
   topological order (E3020 → typecheck → W1006/W1003/dead code → proof); the diagnostic set is
   unchanged (C2).

### 2. Obligation ledger: `Obligations` + `assert_drained()`

**Design objective**: turn “a field is produced but nobody consumes it” from an undetectable
condition into a fact that can be asserted at compile time or test time. RFC-039 already ranks this
as “the single highest-value item.”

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
    /// Each unconsumed field produces one W-level diagnostic (default) or a hard error (strict mode).
    pub fn assert_drained(&self) -> Vec<Diagnostic>;
}
```

**Settlement semantics (three tiers)**:

| Condition                                       | Criterion                                                        | Handling                                                                           |
| ----------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| The obligation is read by its declared consumer | The field in `Obligations` is `take()`n/marked consumed          | Pass                                                                               |
| The obligation is non-empty but has no consumer | Field is non-empty + consumer stage has run + no delivery marker | Emit `W1090` (**emission level `E`**; the code remains in the W family, see below) |
| The obligation is empty                         | The field is empty                                               | Pass (no consumption required)                                                     |

**The emission level is `E`** (from 4.3.2 onward): fixing obligation discard changes the diagnostic
set, and the C2 criterion requires “the same diagnostic set across entry points”—first observe at W
level and confirm that the criterion is usable before promoting it to E, to avoid `yaoxiang check`
suddenly producing a large number of previously silent `Unproven` diagnostics. The code remains in
the W family (`src/util/diagnostic/codes/w1xxx.rs`); the level is explicitly set to
`Severity::Error` at the settlement point. See “Implementation Points” S4.

**`assert_drained()` has exactly one call site**: `Driver::run`, at the end of the stage table and
before producing `CompilationResult`.

**Companion static gate**: RFC-039 proposed `scripts/ci/check-obligations.py` (a field appears at
least twice but is not read by a third file → failure). `assert_drained()` is a **runtime** gate;
the script is a **static** gate. The two complement each other, and both are required.

#### Implemented form of the obligation ledger (`Obligations` / `assert_drained`)

**The deliverables, measured values, and 4.3.2 interface** correspond item by item to code file:line
(implementation commit `1941cc47a`, verification tree `99079bc52`). It is also the **third** of the
three “not silent” mechanisms (the other two are the audit surface and the static gate).

**I. Deliverables (file:line)**

- Ledger `src/driver/obligations.rs`: 13-entry obligation inventory `INVENTORY` (:201, field
  name/consumer stage/red list), **non-obligation field registry `NON_OBLIGATION_FIELDS` (:175, 9
  entries with rationales)**, delivery-marker ledger `DeliveryLedger`, pure settlement function
  `settle_obligations` (:577), external emission `emit_obligation_diagnostics` (:654), non-consumer
  gating `consumer_visible_unit` (:538), skip criterion `consumer_stage_skipped` (:549),
  IrGeneration delivery set `IR_GENERATION_DELIVERED` (:285), and W1090 code-string constant
  `OBLIGATION_UNDRAINED_CODE`.
- **Sole settlement point**: at the end of the `Driver::run` stage table and before `into_outcome()`
  produces `CompilationResult`—`src/driver/mod.rs:110` (`State::assert_drained`,
  obligations.rs:570). The early-return path under `Aggregation::FailFast` also settles (the ledger
  must still balance).
- **Seven delivery points** (one per arm; removing any one makes the runtime W1090 fire):
  ProofExecution `src/driver/arms.rs:554` (`proof_calls()` is the sole externally visible read path
  for this obligation from `TypeCheckResult`, `types.rs:170`); IrGeneration `arms.rs:672` (Check) /
  `:726` (Embedded) / `:781` (SingleFile·WasmPlayground) / `:842` (MultiFile)—all four use the same
  delivery point: `AstToIrGenerator::new_with_type_result` / `middle::generate_ir_with_context`;
  Monomorphization `arms.rs:936` (single-file direct read of the request table) / `:1221`
  (MultiFile·Check: aggregated by the Linking arm, `driver/helpers.rs:295` reads each unit's
  `instantiation_requests`).
- Audit surface: `DriverOutcome.obligations` (`src/driver/state.rs:73`) =
  `ObligationSettlement{ findings, pairs, empty, consumer_stage_absent, consumer_stage_skipped, delivered, drained_kinds, emitted }`;
  the conservation identity
  `pairs = empty + consumer_stage_absent + consumer_stage_skipped + delivered + findings.len()` is
  pinned by test cases.
- Diagnostic code: W1090 is registered at `src/util/diagnostic/codes/w1xxx.rs:32`
  (`span_exempt=true`; the rationale is written above the entry at :26-31—the settlement granularity
  is “unit × obligation,” with no user-identifiable source location, so no dummy span is inserted);
  text for six languages is in `locales/*.json`. **Emission level**: from 4.3.2 onward it is
  **error** (same code promoted to E, see part III)—determined by the explicit
  `.severity(Severity::Error)` in `to_diagnostic` (obligations.rs:444); the code itself remains in
  the W family.
- Static gate: `scripts/ci/check-obligations.py`; new CI job `obligations`
  (`.github/workflows/ci.yml:140-155`, including `--selftest`).

**II. Cell-by-cell implementation of the three-tier table + two additional tiers**

| Condition from the three-tier table above       | Implementation criterion                                                                             | Code                   |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------- |
| The obligation is read by its declared consumer | **A delivery marker exists** (the marker ↔ actual read is reconciled by the static gate; see part V) | obligations.rs:618-623 |
| The obligation is non-empty but has no consumer | Non-empty + consumer stage has run + no marker → W1090 (**error level**, see part III)               | obligations.rs:624-630 |
| The obligation is empty                         | `Obligation::is_produced` checks each field for emptiness → pass                                     | obligations.rs:587-591 |

Two **additional tiers** (user decision on 2026-10-13; not included in the sketch):

1. **S1**: the consumer stage of an obligation is not in the stage table for this `ProgramKind` →
   **not considered under-delivered** (obligations.rs:593-597). Evidence: `LSP_STAGES` has no
   IrGeneration/Monomorphization (program.rs:112-119), and `EMBEDDED_STAGES` has no Monomorphization
   (:121-126).
2. **Skip exemption**: if the consumer stage is skipped with `SkipReason::UpstreamFailed` /
   `ConfigDisabled` → not considered under-delivered (obligations.rs:598-602). `NoObligations`
   **does not** grant an exemption—if an obligation is non-empty while the stage declares that it
   has none, the ledger is unbalanced and must be reported.

**III. External-emission policy (decision “C”) and the measured values behind it**

**4.3.1 (observation period)**: this mechanism emits only at **W level** (W1090); **there is no
strict switch**. **4.3.2 (final state, user decision A on 2026-10-13)**: **the same code is promoted
to E**—the `W1090` code remains unchanged, but the emission level is raised to `error` (explicit
`.severity(Severity::Error)`, `to_diagnostic` obligations.rs:444); **no new E code is added** (one
fact must not have two parallel codes). **The promotion changes only the emission level, not the
emission conditions.** **This is a D-class breaking item under D59 (changes externally observable
behavior), registered truthfully**: healthy programs emit nothing (no diagnostics when all
obligations have delivery markers), so existing corpora and user programs are unaffected (342/342,
“difference: empty”); however, when a run genuinely hits an undelivered obligation, that diagnostic
**counts toward `error_count`, is rendered as `error[W1090]`, and causes a nonzero exit code**,
unlike the previous “W-level diagnostics do not block compilation” behavior. The policy that code
family and emission level are decoupled is registered in RFC-013's “Emission Channel” section (a
code prefix determines only numbering ownership; the level is determined by the explicit severity at
the construction site). Mechanism facts (measured): the severity is taken from an explicit
`.severity()`, otherwise “a code beginning with `W` → Warning” (`codes/builder.rs:186-203`); the
registry's `ErrorCategory` **does not participate** in severity; the exit code is determined by
`(error_count, warning_count)` (`util/diagnostic/command.rs:87`) and `--deny-warnings`
(`src/main.rs:567-568`); **because W1090 has an explicit error severity, it counts toward
`error_count` (from 4.3.2 onward)**.

**Red-list fields do not enter the user-visible diagnostic stream** (captain's decision C on
2026-10-13; the current red list is empty, see part IV), for a reason that can be independently
recomputed:

- Decision A (emit red-list fields at W level) had a measured cost: `interface_impl_registry` is
  populated from the typecheck prebuilt table and is **always non-empty**, so emitting it once per
  compilation is a **constant signal** (with no discriminating power), yet it breaks three existing
  external contracts—“clean programs emit no diagnostics / LSP emits no diagnostics /
  `warning_count == 0`”: `cargo test --lib --all-features` measured **12 existing tests turning
  red**, of which **8 were on out-of-scope paths** (`orchestrator/tests/namespace_data_access.rs`
  ×5, `lsp/handlers/tests/diagnostics.rs` ×2, `util/diagnostic/tests/mod_tests.rs` ×1; the other 4
  were under `src/driver/tests/`); 24/342 corpus fixtures changed; the only viable modification
  would be “filter W1090 out of zero-diagnostic assertions,” which means weakening an existing
  criterion.
- Decision B (downgrade to Info level) would still break 9/12 list-style assertions, and Info is not
  “the level according to the decision.”
- Decision C measured as follows: existing tests required **zero modifications**, and the corpus
  baseline had **zero changes** (342/342, “difference: empty, behavior equivalent”). Runtime W1090
  became a **discriminating regression detector**—the healthy tree remains silent throughout, and
  removing any delivery marker makes it fire (all three delivery points were tested with
  marker-removal mutations; the CLI `check` path emitted two `warning [W1090]` diagnostics when the
  Check-arm marker was removed).

The red list's “not silent” requirement is borne by three mechanisms: ① the
`DriverOutcome.obligations.findings` audit surface (emitted on every run, including the WBS ID and
evidence pointers); ② `check-obligations.py`, which prints the red list on every run (currently
empty) and performs stale-entry detection; ③ this section.

**IV. Current state of the red list (ledger closure) and implementation records for
3.4.4/3.4.5/3.4.9**

The red list went from 3 → **0**; all three cleanup tasks were completed on 2026-10-13:

Note: the line anchors below record the file state as of **2026-10-22**; after P5 split the checker
into `checker.rs` + `checker/{semantic_tokens,refinement,annotations}.rs` on 2026-10-26, the
`checker.rs` line numbers shifted as a whole, so the anchors below no longer correspond to the
current file and are retained only as historical evidence.

- **3.4.4 `variant_ctor_calls` → delete the field**. Its declared responsibility (“ir_gen generates
  CreateVariant”) is equivalently fulfilled by local shape detection on the IR side:
  `src/middle/core/ir_gen.rs:7448 fn detect_variant_ctor_call` (the same AST shape
  `FieldAccess{Call(Var)/Var}` + declaration order from `sum_type_variants`), with the call site at
  `:7496` replacing the entire Call with `CreateVariant`; the function's documentation explicitly
  states that “span keys are unreliable across systems (the two sides have different semantics for
  the span of a Call node), so detection is performed locally”—**wiring up a consumer would
  reintroduce the already-fixed span-mismatch defect**. Deletion surface: the `types.rs` field,
  collection at `checker.rs:1489-1493/:1565`, the collection chains in `inference/expressions.rs`
  and `inference/statements.rs`, and the `VariantCtorCall` structure in `environment.rs`;
  `infer_variant_ctor_call` type inference and all diagnostics remain **unchanged**.
- **3.4.5 `method_overload_ir_names` → delete the cross-stage mirror** (retain the in-phase
  candidate-name table and `overload_resolutions`). All read/write sites: written in phase
  (`environment.rs:205-219`, registered in the same order as `method_overloads` → `checker.rs:972` →
  `inference/statements.rs:2871-2874` → `inference/expressions.rs:498`), read in phase (the decision
  point at `expressions.rs:4490-4550`; a unique match at `:4550` is written to
  `overload_resolutions`); what was deleted was the **zero-reader mirror** at `checker.rs:1558`
  injected into `TypeCheckResult`. The naming fact still has a single expression: the candidate-name
  table (in phase) + span-keyed decision (cross-stage, `ir_gen.rs:380` constructs it, `:7632/:7705`
  consumes it); the mixed name on the definition side is computed independently by
  `method_def_ordinals` (`:1828`).

- **3.4.9 `interface_impl_registry` → reclassified as an in-tree fact** (user decision A; see the
  reclassification record in this document's §Obligation Fields table). What was deleted was the
  documentation comment's **declaration** that it was a “mirror for middle/LSP consumption”
  (types.rs:47-48); the field and its in-phase consumption are retained
  (`operator_interfaces.rs:623` operator query, seven constraint-solving queries in
  `inference/expressions.rs`, and the read-only accessor at `checker.rs:214-217`); direct proof of
  zero cross-stage reads: `git grep -n 'interface_impl_registry' -- src/middle` → empty. **Why no
  consumer was wired up**: the table's content is an environment mirror populated by typecheck
  (always non-empty); if LSP genuinely needs it, it must be registered through 4.6.x; creating a
  consumer for a field that by design requires no cross-stage consumption would introduce a spurious
  obligation into the ledger.

After the cleanup, the **field census is closed by “obligation inventory ∪ non-obligation field
registry (`NON_OBLIGATION_FIELDS`, with rationales)”**—the reverse-containment end of gate criterion
1 protects this end to end (adding a field without registration / deleting a field without
synchronization fails immediately). The red-list **mechanism** is retained: stale-entry detection
under gate criterion 4 and the `--selftest` `stale-red-list` fixture continue to cover its detection
surface; any future re-registration must go through an explicit decision.

Alongside the cleanup, the policy was updated: obligation inventory 16 → **13** (`INVENTORY` /
`Obligation::ALL` / this document's §Obligation Fields table); the gate's `--selftest` now covers
seven fixture categories (adding “unregistered field,” “stale anchor,” and “empty red list” forms),
as seen under
`tests/baselines/obligations-gate/{stale-manifest,stale-struct,stale-red-list,unregistered-field,stale-anchor}/`.

**V. Actual criteria of the static gate (9.2) (three criteria beyond the sketch's one sentence)**

1. **Three-way reconciliation + reverse containment (F2) + anchor validation (F1)**: the `INVENTORY`
   in `obligations.rs` ↔ the `TypeCheckResult` field definitions ↔ this document's “§Obligation
   Fields” table (including the table header's count declaration); any drift fails. In addition, the
   field set of `TypeCheckResult` must be **exactly equal** to “obligation inventory ∪
   non-obligation registry (`NON_OBLIGATION_FIELDS`, with rationales)”—adding a field without
   registration, deleting a field without synchronization, a non-obligation entry without a
   rationale, or overlap between the two tables all fail immediately.
2. **Read evidence**: a non-red-list obligation must have a real read in the **declared consumer
   file** (`.fieldname` member access; comments/tests/strings do not count)—this makes “delivery
   marker ↔ actual downstream read” a hard criterion (the primary risk under mechanism A is drift
   between the two).
3. **Delivery markers**: a non-red-list obligation must be marked at the delivery point; conversely,
   a red-list entry must not be marked.
4. **Red-list stale detection**: a red-list field must have zero real reads (growing a consumer
   fails), and each entry must carry a WBS ID and evidence pointer. There is also `--selftest`: it
   includes positive/negative fixtures; negatives must fail and positives must pass, proving that
   the detector is not vacuous.

**VI. Point-by-point deviations from the sketch above**

1. The sketch's `pub struct Obligations { …fields… }` **does not duplicate the fields**: the
   obligation data remains owned by `TypeCheckResult`, and the ledger records only the “inventory +
   delivery markers + settlement conclusions.” The reason is that duplication creates two sources of
   truth (the fields are produced separately by the checker and ownership layers in typecheck) and
   necessarily drifts; the cross-layer data plane should not also be copied into the orchestration
   layer.
2. The sketch's `take()` / “mark consumed” **was not adopted**; it was replaced by `is_produced`
   emptiness checks + `DeliveryLedger` delivery markers. The reason is that an obligation and its
   product are the same data, and `take()` would remove what downstream code needs; moreover, 11
   IrGeneration obligations take the form of “hand the complete `&TypeCheckResult` to ir_gen,” so
   they cannot be taken field by field.
3. The sketch signature `pub fn assert_drained(&self) -> Vec<Diagnostic>` → actual
   `State::assert_drained(&mut self)`: conclusions are written to `DriverOutcome.obligations`, and
   diagnostics are routed by `ProgramKind`: Check/Lsp use the per-file collection channel; the other
   forms are routed by **severity** (from 4.3.2 onward, W1090 is E level)—the single-file path uses
   `PipelineError::TypeCheck` (the external-emission arm at obligations.rs:654), while
   multi-file/embedded forms record an `OrchestratorError` failure (otherwise `result.errors` has no
   consumer). The reason is that returning `Vec<Diagnostic>` would discard form-based routing—Check
   diagnostics must remain attributable to individual files.
4. The first tier's criterion changed from “the obligation is read by its declared consumer” to “a
   delivery marker exists”; “marker ↔ actual read” is delegated to the static gate (criterion 2 in
   part V).
5. The second tier's “promote to E level in `strict` mode” **does not use a strict switch**; it was
   replaced with **4.3.2's same-code promotion to E** (promoted to E even without a strict switch,
   because zero emission in the healthy state is sufficiently safe, R4).
6. The static-gate criterion was upgraded from “a field appears at least twice but is not read by a
   third file” to the four criteria in part V.
7. The two additional tiers in the sketch (S1 and skip exemption) are in part II.
8. The single test name `test_obligations_drained` mentioned in the S1/S4 table was actually
   implemented as **20 cases** in `src/driver/tests/obligations.rs` (first an `#[ignore]` skeleton →
   then green; the red state is retained in the record: after removing the sole settlement point,
   `pairs: 0` and six failures). The S1/S4 rows have been synchronized to the actual file.

**VII. Implementation record for 4.3.2 (level assignment + gate hardening)**

- **Inputs for field-by-field review**: `ObligationSettlement.drained_kinds` (the obligation kinds
  actually drained in this run, available per run) and five counts (the conservation identity in
  part II); combined with the `findings` audit surface, these provide the fact of “whether this
  field has ever been consumed by any entry point.”
- **Level: same-code promotion to E implemented** (user decision A on 2026-10-13; see the
  final-state registration in part III). Implementation: explicit `.severity(Severity::Error)` in
  `to_diagnostic`; the external-emission arm routes errors according to level. Mutation evidence:
  removing any delivery marker causes that compilation form to fail, and `check` exits nonzero
  (`error [W1090]`); after restoration, the healthy state emits nothing (zero changes across 342
  corpus files). The locale text in all six languages states that the code belongs to the W family
  while its emission level is error.
- **Gate hardening items (F1/F2, both implemented)**:
  - **F1/R2 anchor validation**: the gate now parses `file:line` anchors in **non-obligation
    registry rationales and red-list evidence**, validating that “the file can be uniquely located +
    the line number is registered + the symbol immediately following the anchor really appears in
    the anchored file”; an anchor pointing to a nonexistent symbol fails. It includes a negative
    fixture under `tests/baselines/obligations-gate/stale-anchor/` (one case for a nonexistent
    symbol, one for an out-of-range line). Note: the red list is currently empty, so the actual
    landing point of this criterion is the **non-obligation registry** and future evidence pointers
    (the same code path).
  - **F2/R3 reverse containment**: the gate prints “`TypeCheckResult` field count − obligation count
    − non-obligation registry count = difference”; a nonzero difference fails. It includes a
    negative fixture under `unregistered-field/` (a new struct field not registered).
- **Informational item F3**: the `SkipReason::UpstreamFailed` exemption is unreachable in real entry
  points (a unit whose typecheck failed does not retain a `type_result`, so the obligation does not
  exist in the first place); this tier's semantics are pinned by synthetic `State` cases, while real
  end-to-end coverage only includes `ConfigDisabled` (t3 T06).

**VIII. Closure of secondary task 4.3 (red list to zero + final E-level obligation diagnostics)**

**8.1 Three-round implementation timeline** (corresponds item by item to code file:line; this round
only registers conclusions and changes no code)

| Round                  | Conclusion                                                                                                                                                                                  | Code anchor                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 4.3.1 Ledger launch    | `State::assert_drained()` as the sole settlement point; 13-entry obligation inventory + delivery markers + three-tier settlement; audit surface `DriverOutcome.obligations`                 | Call site `src/driver/mod.rs:110`; settlement `src/driver/obligations.rs:577`; emission `:654`; seven delivery markers `src/driver/arms.rs:554/:672/:726/:781/:842/:936/:1221`                                                                                                                                                                                                                                                                                                       |
| 3.4.4 Cleanup          | `variant_ctor_calls` field deleted—its declared responsibility is equivalently fulfilled by local shape detection on the IR side                                                            | `src/middle/core/ir_gen.rs:7448` (`detect_variant_ctor_call`), `:7496` (call site)                                                                                                                                                                                                                                                                                                                                                                                                   |
| 3.4.5 Cleanup          | `method_overload_ir_names` cross-stage mirror deleted (in-phase candidate-name table + `overload_resolutions` retained)                                                                     | Decision consumer `ir_gen.rs:380/:7632/:7705`; definition side `method_def_ordinals` `:1828`                                                                                                                                                                                                                                                                                                                                                                                         |
| 3.4.9 Cleanup          | `interface_impl_registry` reclassified as an **in-tree fact**: delete the “mirror for middle/LSP consumption” declaration, retain in-phase consumption; obligations 14 → 13, red list 1 → 0 | Declaration carrier `src/frontend/core/sema/types.rs:52` (field declaration line; its doc comment is at `:47-51` in the same file, rewritten under decision A); in-phase consumption `src/frontend/core/sema/operator_interfaces.rs:623`, seven locations in `src/frontend/core/sema/inference/expressions.rs` (`:1514/:1646/:3151/:3876/:3899/:4400/:4408`), `src/frontend/core/sema/checker.rs:214` (read-only accessor at :214-217); registration `src/driver/obligations.rs:150` |
| 4.3.2 Level assignment | **Same-code promotion to E**: explicit `.severity(Severity::Error)`, code remains `W1090`; external emission routed through the error channel (first failure takes priority)                | `src/driver/obligations.rs:450` (severity), `:676-699` (E-level branch); code-family/level decoupling is registered in `src/util/diagnostic/codes/w1xxx.rs:26-36`                                                                                                                                                                                                                                                                                                                    |

**8.2 Closure conclusions**

- **Red list to zero**: the number of entries with `red_list: Some` in `INVENTORY`
  (`src/driver/obligations.rs:201`) = **0**
  (`git grep -c 'red_list: Some' -- src/driver/obligations.rs` → 0). The mechanism is **retained**:
  `RedListEntry` (`:120`), `Obligation::red_list()`, the gate's criterion 4 stale detection, and the
  `stale-red-list` fixture; the gate prints “red list 0 entries—cleanup complete.”
- **Final obligation-diagnostic level: E**: the **code and W-family membership of `W1090` remain
  unchanged**, but the emission level is `error` (final D5 state, user decision A on 2026-10-13).
  This **is a D-class breaking item under D59** (changes externally observable behavior), registered
  in both part III of this section and the “Emission Channel” section of RFC-013; **the healthy
  state emits nothing ⇒ no impact on existing corpora or user programs** (342/342, “difference:
  empty”; zero IR snapshot drift; independently verified by t11 and reviewed by t12).
- **Field census closed**: the `TypeCheckResult` field set = obligation inventory ∪ non-obligation
  registry (8 entries, `src/driver/obligations.rs:150`, each with a measured consumption rationale);
  gate F2 explicitly prints the difference (currently `21 - 13 - 8 = 0`).
- **No unimplemented promises retained**: all hardening items registered in this section have **been
  implemented** (F1/F2/F4/F5; see parts V, VII, and VIII). The only two items not fully closed are
  the **known boundary** in 8.4 and t7 F5, which has been moved to an issue; neither is an
  unimplemented criterion of this mechanism.

**8.3 Disposition of findings from each acceptance/review round (explicitly identified)**

| Source        | Finding                                                                                                                                                                               | Status                                                                                                                                                                                                                                                                               |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| t3 F1 / t4 R2 | Red-list evidence is a plain-text pointer and can silently become stale when the replacement consumer is removed                                                                      | **Implemented**: gate F1 anchor validation (unique file location + registered line number + symbol anchor, `scripts/ci/check-obligations.py:251`); negative fixture under `tests/baselines/obligations-gate/stale-anchor/`                                                           |
| t3 F2 / t4 R3 | Gate criterion 1 lacks reverse containment, so adding a field without registration silently passes                                                                                    | **Implemented**: F2 explicitly prints the difference (`:577`) + F4 reconciles definition lines (`:455`) + F5 reconciles ranges; negative fixture under `unregistered-field/`                                                                                                         |
| t4 R4         | The W-only versus promoted-to-E policy was not registered                                                                                                                             | **Implemented**: parts III and VII of this section + RFC-013's “Emission Channel” + W1090 help and error_output examples in all six `locales/*.json` files                                                                                                                           |
| t7 F5         | Dead-code analysis incorrectly counts method-overload references (a valid overload is still falsely reported as `W1005`)                                                              | **Moved to issue `#450`** (correct reference-pool implementation); outside this document's scope                                                                                                                                                                                     |
| t11 F7        | Under the gate's `--root` mode, F1 does not cover anchor promises in prose comments at the top of a module                                                                            | **Known boundary** (see 8.4)                                                                                                                                                                                                                                                         |
| t11 F8        | Validator-side note: a mutation run once wrote to the main repository by mistake (cleared immediately with `git restore`; outputs from the affected round were invalidated and rerun) | **Informational** (not a deliverable defect)                                                                                                                                                                                                                                         |
| t11 F9        | An intermediate main-repository state (unstaged files made this document's table header inconsistent with `INVENTORY`) caused the gate to fail                                        | **Informational / resolved**: the frozen commit passes self-consistently; “directly committing an intermediate state fails the gate” is precisely F2/F4's intended behavior                                                                                                          |
| t12 F12-1     | This document gives the struct range as `16-73`, but the actual range is `16-76` (t9 added three comment lines without mechanical reconciliation)                                     | **Implemented + mechanized**: the range was corrected to `16-76`, and a new gate **F5** (range anchor) was added, with a failure on mismatch; related numbers were aligned by grep (`17 → 20 cases`, `16 span-keyed fields` → 13)                                                    |
| t12 F12-2     | Settlement in the multi-file form once overwrote the first failure (the type error in `zzz.yx` was masked by W1090)                                                                   | **Fixed** (the captain amended the commit message to document it): the `failure.is_none()` guard at `src/driver/obligations.rs:686`; this regression is caught by the **existing pinned test** `test_driver_run_multi_file_proof_error_yields_to_typecheck_error`, not by a new test |

**8.4 Known boundaries (registered items, not unimplemented promises)**

- **F1's scanning surface**: anchor validation covers only text in **registered
  entries**—non-obligation registry rationales (`NON_OBLIGATION_FIELDS`) and red-list evidence.
  **`file:line` promises in prose comments at the top of a module are outside the scanning surface**
  (no registered entry is currently affected). If such an anchor promise is written in a module
  header in the future, it must **either be covered by human review or have F1's scanning surface
  expanded**—one of the two is required; it must not be left unattended by default.
- **The gate's static boundary**: set-level validation of delivery markers is handled statically
  (criterion 3), while per-arm removal is covered by **runtime settlement**—the static + runtime
  two-layer structure is intentional, not a gap (bidirectional validation through t11's
  M11A/M11B/M11C mutations).

#### Implemented form of cross-layer contract keys (`PlanId`)

The two span-keyed obligations (`release_plan` / `overload_resolutions`) have been changed to
**structural-identity keys** (`PlanId`) in accordance with RFC-039 **D20**. Their implemented form,
criteria, classification basis, and known boundaries are recorded below; the definition lines are
still reconciled by gate **F4** (the line numbers in the table above are current code facts).

**I. Implemented form (carrier choice A: `PlanId`)**

The key is a **structural identity** carried with the AST node, no longer relying on the positional
coincidence of independently computed spans on both sides: `PlanId` (`src/util/plan_id.rs`, a
monotonically increasing `u32`, unique within a compilation unit, with `UNPLANNED = u32::MAX` for
synthetic nodes outside the parser) is issued by the **sole allocator**,
`ParserState::alloc_plan_id`. It has two carriers: `Stmt.plan_id` (statement identity → ownership of
the release plan and its consumption) and `Expr::Call.plan_id` (call-site identity → production and
consumption of overload decisions); `Expr::call` is the repository's sole call-expression
constructor, and all synthetic calls outside the parser use `UNPLANNED` (**not consumable**, see
part II).

- `release_plan`: `drops` is a `HashMap<PlanId, Vec<String>>` (`layers/ownership.rs`), and the sole
  consumption entry is `ReleasePlan::consume(stmt)`—**reading and accounting occur in the same
  call**; `ir_gen.rs:360` reads it, `:3103` uses it (statement identity is provided by `walk_stmt`'s
  set/restore operations + the CFG-node-to-statement-identity table; a Drop at scope exit belongs to
  the last statement in that scope).
- `overload_resolutions`: `OverloadResolutions` (the table and consumption ledger are **one
  object**), produced at `inference/expressions.rs:4550` (written by call-site `PlanId`; dispatch
  transparently propagates it by destructuring `Expr::Call { plan_id }`), consumed at
  `ir_gen.rs:7697` (with bindings) / `:7772` (without bindings) via `OverloadResolutions::get` (a
  hit is accounted for).

**II. Guaranteed consumption settlement (reusing the 4.3 ledger rather than creating a second
one)**: the consumption ledger is a **single implementation**, `ConsumptionLedger<K>`
(`src/util/consumption.rs`), with one instance held by each of the two tables; when
`generate_module_ir` returns successfully, the same point marks both ledgers as having “completed
one full pass” (`ir_gen.rs:1095` release plan / `:1097` overload decisions); the three-state mapping
is unique (`consumption_state` in `src/driver/obligations.rs`), and the sole settlement point
connects one row for each of the two obligations—a nonempty difference produces an **E-level W1090**
(same-code promotion to E; see part III). The exemption criterion is attached to the **ledger's own
completion marker** (not to whether `unit.ir` exists), so a Check form that takes away the IR
product does not constitute an exemption.

**III. D59 classification basis (class C, red before green)**: before the change, the form
`Type.method(positional argument, name = value)` **silently returned the wrong answer** (measured:
`r: Int = t.pick(1, a = 2)` compiled cleanly and printed `1` rather than `20`—the selected candidate
was discarded and the compiler fell back to the last binding in definition order); after the change,
the same program fails at compile time with `error [W1090] ... produced key was not consumed`. The
fix takes the **loud** route rather than “put the decision name into the call with a named
argument”: the latter would lose the named argument, replacing one silent failure with another
(final-state semantics are tracked in issue #452). In addition: `Drop` instructions are no-ops in
the interpreter (the wildcard arm in `src/backends/interpreter/executor/ops/control.rs` only calls
`advance()`), so migrating release-plan keys does not change runtime behavior—the zero differential
across 342 corpus files is direct evidence of this.

**IV. Criteria and evidence**: the D41-equivalent criterion `test_release_plan_spans_consumed`
(settlement by `PlanId`) and the new `test_overload_resolutions_consumed` (per corpus file:
lex→parse→typecheck→ir_gen, **the difference must be empty + evidence floor**: number of files that
produced decisions `≥ 1`, number of truly consumed entries `≥ 2`, with no whitelist); the decision
forms covered by nine pinned cases are in `src/frontend/core/sema/tests/overload_resolutions.rs`
(expected return / positional argument / argument in type body / `?` operand / named-only /
positional + named / ambiguous / variant construction / unallocated identity). Mutation-driven
verification: shifting a consumption key by one position ⇒ criterion fails + the real program emits
`error [W1090]` + the corpus gate differs; restoring it returns to green. Gate values:
`check-obligations.py` PASS, zero differential across 342 corpus files, `cargo test --lib` 2712
passed / 0 failed (zero IR snapshot drift).

**V. Known boundary (registered item, not an unimplemented promise)**: the **unbound consumption
point** at `ir_gen.rs:7766-7790` is **unreachable** under the current corpus and test surface
(method declarations uniformly go through `register_type_bindings` and therefore use the bound
consumption point), so the keying correctness of this branch has **no red state that can falsify
it**. The reason for retaining it is that it is the symmetric counterpart of the bound path, and
deleting it would rewrite the “method call without `type_bindings`” form into silence. This is
registered through independent verification (t5 F-1) and review (t6 F2); **no new task is opened**.

### 3. Unified Driver: a single `dispatch`

```rust
// src/driver/program.rs
pub enum ProgramKind {
    SingleFile,        // Pipeline::run / run_file / build_bytecode
    MultiFile,         // compile_project
    Check,             // check_project / check_files_with_diagnostics
    Lsp,               // analyze_source_in_project (LSP within a project, results filtered to the target file)
    Embedded,          // compile_embedded_module (embedded std)
    WasmPlayground,    // compile_playground in wasm/src/lib.rs —— the fourth caller of the single-file path
}

pub enum Aggregation { FailFast, CollectAll }

pub struct Program {
    pub kind: ProgramKind,
    pub units: Vec<Unit>,
    /// May only be one of the 6 predefined combinations from `ProgramKind::stages()`
    pub stages: &'static [Stage],
    pub aggregation: Aggregation,
    pub config: CompileConfig,
}
```

**`stages()` may only be one of the six predefined combinations above (one per `ProgramKind`);
callers may not freely supply an array.** This is the key constraint preventing the `Program`
abstraction from degenerating into a “free parameter that can accept anything,” and is asserted by
`test_program_stage_coverage`.

```rust
// src/driver/mod.rs
pub struct Driver { config: CompileConfig }

impl Driver {
    pub fn run(&mut self, program: Program) -> Result<CompilationResult, DriverError> {
        let mut state = State::new(program);
        for stage in program.stages() {
            // Topology determines whether to skip; the stage's return value does not
            if !state.deps_satisfied(stage) {
                state.record_skipped(stage);   // Must produce a diagnostic; see below
                continue;
            }
            match stage {                            // Exhaustive match
                Stage::VendorConsistency => { self.vendor_consistency(&mut state)? }
                Stage::Discovery         => { self.discovery(&mut state)? }
                // … 12 arms; not one may be omitted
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

1. The three-state `StageOutcome` from §4 is not returned by stage arms. It is expressed through
   `State` failure markers + `Aggregation` gating (Continue / Warn / Abort semantics are unchanged,
   eliminating repetitive return boilerplate from every arm).
2. `Driver` has no `config` field—the sole configuration source is `Program.config` (the “avoid
   mutable global state in Driver” decision in §5 covers the sketch's field).
3. In 4.1.3, `Skipped` diagnostics are recorded only in the internal `DriverOutcome.skipped` ledger
   and are not emitted externally—the zero-diff criterion of S2, “deliberately fix no bugs,”
   requires this; external emission accompanies the 4.3 obligation ledger.
4. The visibility of the `proof_execution` module is relaxed to `pub(crate)`: the driver arm is its
   sole new caller (L1→L2 is an allowed direction); the disposition of existing orchestrator call
   sites after the 4.2 migration will be reconsidered later.
5. In the multi-file form, ProofExecution is an independent stage and runs after **all**
   typechecking (A1, user decision on 2026-10-09): `compile_project` originally interleaved proof
   with the per-file typecheck loop (file N's proof preceded file N+1's typecheck). For a single
   failure, the two are byte-for-byte identical; in the multiple-failure scenario “file 1 proof
   failure + file 2 typecheck failure,” the first reported failure changes from a proof error to a
   typecheck error (pinned by a test).
6. `DriverOutcome` carries products through separate channels by ProgramKind: `result` (pipeline
   contract) / `module` + `failure` (orchestrator contract, 4.2.1)—the external error contracts of
   the entry points (PipelineError / OrchestratorError) are outside the type surface that Driver can
   unify.
7. The Check channel is implemented (4.2.2): `DriverOutcome.check_diagnostics` carries per-file
   diagnostics (every discovered file has an entry; clean files have an empty Vec—the existing
   `check_project` contract); the Discovery product is extended to a triple of “file set + `used_by`
   edge set + shadowing events” in State (the MultiFile form has no downstream consumer, so this is
   recorded but not emitted); per-file parsing on the Check path drops from two passes to one as C3
   topology requires.
8. The Lsp form is implemented (4.2.3, decision on routing by file source, user decision on
   2026-10-09): disk-file parse failures use Check's option B (collect and leave the compilation
   unit—both sides degrade consistently); parse failures in the edited buffer retain a partial AST
   and continue typechecking (the editor philosophy—an intermediate typing state should not make
   semantic features disappear). The Discovery arm lets Lsp override stale disk content with buffer
   source code; Typecheck under Lsp checks only the target file (other units exist only to provide
   signatures to the registry); intra-file diagnostic ordering is normalized for LSP as well
   (typecheck diagnostics → W-code warnings → proof errors). The old LSP quirk—hard-aborting on an
   unrelated disk-file parse error and silently falling back to the single-file path—is fixed in
   this step.
9. The Embedded form is implemented (4.2.4): `Program` gains a `shared_registry` field—the embedded
   std module is a child compilation, and the registry is an **input**, not a product
   (EMBEDDED_STAGES has no Registry stage); #94's SymbolTable-sharing contract is thereby made
   explicit as a program declaration rather than “the caller must remember to pass the same
   registry.” Error-path text is normalized from `<std.test> (embedded std)` to the unit virtual
   path `<std/test>` (compiler-internal error surface only; no test pins it). All four orchestrator
   entry points have now migrated to Driver.
10. Standalone Check is unified (4.2.5, decision A + IR-stage decision, user decision on
    2026-10-09): the Check form faithfully carries the single-file semantics for programs without a
    project root—the warning surface covers only the entry file (adjacent files receive only errors;
    prefer omission over false positives); relative `use` is resolved relative to the importer's
    directory (aligned with rustc's single-file `mod`). The CHECK stage table gains
    GlobalSlotAlloc + IrGeneration: the old standalone path (the complete pipeline) already ran IR
    generation, and errors such as E3019/E1014/E1015 are produced only by ir_gen (verified by the
    runner gate). IrGeneration in the Check form is check-only and does not consume IR; the
    Script/Bin distinction is expressed through the None/Some value of module_key (the existing
    E3023 switch, ir_gen.rs:1660). Monomorphization is not included in CHECK (it produces only
    resource-limit/internal errors and has zero corpus dependency). **〔Withdrawn on 2026-10-10
    after empirical validation in 3.4.8〕**—“zero corpus dependency” was merely evidence from the
    absence of pathological recursion fixtures; E3005 is the only compile-time defense for this
    class of program. See note #14. An incidental latent defect was also fixed: the Registry arm's
    repeated harvesting of registrations for the embedded std unit would overwrite the native half
    already merged by with_std() (false E1043); the embedded unit now skips duplicate registration.
11. The LSP single-file fallback is unified (4.2.6): the manual lex→parse→`check_module_collect_all`
    sequence in `run_diagnostics` is removed and replaced with
    `Program { kind: SingleFile, aggregation: CollectAll }`—LSP and CLI now use the same Driver.
    Under the SingleFile+CollectAll form, Parsing collects all parse errors, retains a partial AST,
    and continues typechecking (the editor philosophy extends the 4.2.3 decision; the stage is not
    marked as failed, because otherwise topological skipping would prevent typecheck from ever
    running); Typecheck dispatches the `check_module_collect_all` free function. The LSP single-file
    path now covers proof (E4018), W-code warnings (W1001–W1005, pinned by tests), and IR-level
    errors; lexical failures now report real diagnostics (the old synthetic “E0001 lexical error”
    text disappears with the sequence—the real diagnostic has a precise span, with no information
    loss).
12. `check_module` / `check_module_collect_all` verified line by line (4.2.7, mandatory C5 item):
    the two entry points had already converged separately—the mod.rs layer uses the single boolean
    `check_module_inner(ast, env, collect_all)`, and the checker layer uses
    `check_module_impl(module, collect_all)`; the only divergence is
    `init_body_checker(collect_all)` → `set_collect_all_errors`, with both pass-3 and drain modes
    running, and the difference carried by whether `collected_errors` is empty; five collection
    points in statements.rs (function body/use/for/block/while). Verification uncovered and fixed a
    duplicate-diagnostic defect: collection points put the first error in both `collected_errors`
    and the Err return channel, and pass-3's `add_error` for Err produced two copies of the same
    code, span, and message (up to three when nested); two independent mechanisms were also
    identified: duplicate annotation validation (E1003/E1103) and duplicate ownership-layer emission
    at the same point (E2014/E2018). The fix is at the module-result boundary: deduplication by
    (code, span, message)—diagnostics are positional facts, and duplicates carry no information; 63
    corpus entries lose duplicate copies, with zero drift in the run list and exit code (the
    apparent “duplicate” in borrow_conflict_err is an artifact of the baseline triple format
    omitting the column number—the two E2018 diagnostics are legitimate diagnostics at different
    columns).
13. The wasm playground is implemented (4.2.8): `run_code`/`test_compile` construct
    `Program { kind: WasmPlayground }` + Driver through `compile_playground`—the `Compiler` wrapper
    layer no longer participates. Error text is aligned byte for byte with the old `CompileError`
    Display prefix (Parse error:/Type error:/Internal error:), with no visible difference in the
    playground UI. WasmPlayground shares SINGLE_FILE_STAGES + FailFast with SingleFile (the
    declaration already existed in 4.1; this step introduces a real producer).
14. Multi-file monomorphization and the CHECK stage table are corrected (3.4.8, user decision on
    2026-10-10, **partially withdrawing note #10's mono exclusion**). Empirical evidence disproved
    the claim that “mono produces only resource-limit noise”: pathological generic recursion
    (`f(x)=f([x])`) caused the compiler process to overflow the stack on the multi-file path without
    mono (0xc00000fd—the interpreter recurses in Rust, with no graceful runtime error); the mono
    depth gate is the only compile-time defense. The standalone-check exclusion decision introduced
    a silent coverage regression (before 4.2.5, standalone check followed the complete pipeline and
    therefore had mono); “zero corpus dependency” proves only that the corpus has no pathological
    fixture. The “type-erasure fallback” assumption was invalidated by the RFC-033 reflection
    decision—`^^List(Int)` requires the true identity of an instantiated type, so monomorphization
    is the foundation of reflection, not an optional optimization. Four design points: ① typecheck
    produces an instantiation_request for qualified calls (`lib.f(x)`, FieldAccess form), with
    generic_id using the qualified name to share the merged IR namespace (currently only bare Var is
    recognized, expressions.rs:2455); ② the `Stage::ALL` topology is changed so Linking precedes
    Monomorphization, and the MULTI_FILE stage table gains Monomorphization at its end—it consumes
    merged_ir and aggregates requests from all units (qualifying the deferred bucket's
    containing_fn), elevating mono from a per-module pass to a whole-program pass; the single-file
    stage table remains unchanged (no Linking, so the subsequence property is preserved and IR
    snapshots do not drift); ③ CHECK gains Linking (pure merging—E3020 entry validation stays in
    RoleClassification to avoid duplicate reporting) and Monomorphization (check-only and
    non-consuming, like IrGeneration in the Check form); ④ resource protection covers cross-unit
    mutual recursion through the whole-program BFS. The Monomorphizer itself is unchanged (its
    contract for consuming ModuleIR + the request set happens to match the merged IR form).
15. 3.4.8 R1 (①) implemented (2026-10-10, a9438007). Qualified-call instantiation collection was
    implemented as designed in #14: the `ExpressionInferrer` receives a module-qualified key table
    (registered by the three `use` arms—ordinary / alias / item-by-item alias and only
    SubModule-class exports), and `callee_generic_name` is formed through unified qualified-name
    concatenation, giving it the same source as the merged IR (the concatenation implementation is
    in `frontend::module::symbol`); the qualified-call first path tightens the arity criterion (when
    the parameter table cannot resolve it, it falls back to a second path that uses the signature to
    obtain actual arguments, avoiding a false E3018 from mismatching same-named functions across
    modules). Implementation empirically uncovered and fixed **three asymmetric defects** on the
    mono side in the same round: (1) the delete-key set (generic-name collection) and rewrite-key
    (containing_fn + name + span triple) have mismatched granularity—a call site whose arguments
    cannot be resolved degrades to a symbolic request in the deferred bucket, but when the
    containing function is non-generic, that bucket never drains while the original entry has
    already been deleted by name → dangling call (runtime E6006 evidenced by `list_ops.yx:53`); the
    fix is the restoration gate `restore_generics_with_uncovered_call_sites`, using
    `build_call_site_map` as the sole source of truth to determine coverage and retaining the
    original entry at uncovered sites. (2) The restoration segment's `HashSet` iteration order made
    function-table order nondeterministic (t2 review F1) → changed to `Vec`, sorted by name,
    producing byte-for-byte reproducible output. (3) Non-rewrite forms TailCall / MakeClosure still
    looked up mapping keys unchanged (despite the comment claiming conservatism) →
    `call_form_is_rewritten` provides a single decision point, and every non-rewrite form is counted
    as uncovered. Each has a pinned test (the red state before the fix demonstrates discriminating
    power). The corpus differential baseline was regenerated with the same commit, yielding exactly
    one changed line (remove_at frame completion `(int64)`). **Commit-strategy note**: when
    typecheck collection and the mono fix were split into two commits, the staging tree containing
    only the former caused `stdlib_docs` to fail on a pre-existing HEAD defect (`list.is_empty([])`,
    same E6006 family)—each half is the other's green-light prerequisite, so they were combined into
    one atomic commit.
16. Registration of five decisions on 2026-10-10 (after R1 closure): (1) **D2 decision
    A**—user-module exports carry `generic_fn_type_params_snapshot()` through `Export.type_params`,
    isomorphic to the std path (`yx_sources.rs:62/108`): the declaration name becomes the
    authoritative source for qualified-call monomorphization, while signature reverse-engineering is
    demoted to a fallback (folded into R2's scope). (2) **HKT: the declaration side is live, but the
    call side is broken** (type-argument inference E1002 / explicit type arguments E1010) is
    registered as WBS 3.5 (three tertiary tasks). (3) **The deferred bucket never drains under a
    non-generic container** is folded into acceptance subitem ② of 3.4.8: the bucket must drain or
    fail loudly; it must not silently fail to specialize. (4) **Calling closure variables by name
    causes runtime E6006** is registered as WBS 3.6; the semantics (i) support indirect calls / (ii)
    reject at compile time, and **(i) has been chosen**—supporting indirect calls: the `CallDyn`
    mechanism already exists (the closure-expression path at `ir_gen.rs:7945`); what is broken is
    that a `Var` callee is downgraded to a name-based `Call`, although typecheck already accepts the
    program. (5) **The tradeoff criterion is fixed**—a proposed approach may be rejected only on
    correctness and readability grounds; “large change surface / introduces a new mechanism / high
    cost” does not constitute a reason for rejection. This is recorded in the second part of
    `coding-rules.md` and the HOWTO self-check table; tradeoffs requiring a user decision must
    follow all four items in `AGENTS.md` under “Requesting a user decision (mandatory)” (situation +
    evidence / item-by-item pros and cons / explicit recommendation + cost / explicit identification
    of breaking changes).
17. 3.4.8 ② implemented, with F1 root cause (2026-10-11, 375789d2 + d922a551). ② was implemented as
    designed in #14: `Stage::ALL` was changed so Linking precedes Monomorphization, and the
    MULTI_FILE table gained mono at its end; the Linking arm aggregates whole-program requests and
    qualifies `containing_fn` **before taking away each unit's IR** (otherwise the deferred-bucket
    keys would not share a source with the merged IR and the bucket would never drain). **① was
    closed (D2 decision A)**: user-module exports carry a declaration-time type-parameter snapshot
    through `Export::type_params`, isomorphic to the std path (`yx_sources.rs:62/108`). **Existing
    defects empirically uncovered and fixed during implementation**: (a) **F1**—`qualify_names`
    rewrites only function bodies; `ir.init` is never visited, so in multi-file builds function
    definitions are qualified while top-level module calls remain bare-named → runtime E6006
    (**reproduces even without generics**, unrelated to generics); the fix makes init reuse the same
    `rename`/`aliases` and the same `rewrite_call_names`. (b) On the mono side, the “whole-program
    unique suffix” heuristic and the silent `continue` on a miss → the heuristic was removed, and a
    miss became a **loud E3018** (silent ambiguity is worse than a parse failure). **A regression
    found and fixed by independent verification**: t6 discovered that after a named import
    `use lib.{pick}`, a bare-name call was falsely rejected by E3018 (the IR instruction name is the
    alias-qualified name, whereas the request name is bare, and the aggregation side qualified only
    by unit key) → fixed by having the aggregation side **call ir_gen's** `import_aliases_from` and
    `resolve_call_target` directly (extracted as a public single point, one producer and one
    consumer), with a pinned matrix test covering both forms of named import. **Retained record**:
    the blank `DefId` in the init segment was empirically established as a “consistency blank”
    rather than a live defect (the codegen name fallback can resolve it, and all four forms of init
    call work in practice); the discrepancy between “function bodies use def, init uses names” is
    registered as WBS 3.7.4 for closure.
18. Closure of the DefId-policy divergence in the init segment (3.7.4, 2026-10-11, 38bd4b9e):
    `assign_defs` was refactored to extract the single point `resolve_static_targets` (string
    operands in Call/TailCall + MakeClosure), and function bodies and `ir.init` share both the
    implementation and the `resolve` closure; after regenerating 208 IR snapshots, only 309
    `(def=_)`→`(def=dN)` pairs changed (other-lines 0; zero residual `(def=_)` entries in the init
    segment across the tree). The codegen DefId primary path and the name-fallback path yield
    identical translation results and execution values item by item (all four forms of init call
    tested empirically), with zero drift in the corpus baseline; the probe flips and strengthens
    under the new policy (identity + exact index + execution value; removing init coverage turns it
    red). **Erratum (2026-10-11)**: the commit numbers above were rewritten by
    `git pull --rebase`—the original b554497b/e60dcc87/b7ac7396 correspond, in order, to
    375789d2/d922a551/38bd4b9e after the rebase; the pushed dev history uses the new numbers (the
    old numbers were local temporary numbers and never entered the remote history).
19. 3.4.8 ③④ implemented and verified (2026-10-11, 8ecf56f93). (The design basis for ③④ is in #14; ②
    is implemented in #17, which this item closes.) **Implementation**: the CHECK_STAGES tail =
    `…IrGeneration → Linking → Monomorphization`; Check's `Linking` only performs pure merging
    (aggregating requests + `link_module_irs`), with entry validation left entirely to
    `RoleClassification`; `ir_generation_check` retains `us.ir` (memory only); mono failure enters
    the collection channel under Check and retains `fail_with` under MultiFile; `into_outcome` first
    calls `take_check_diagnostics` and then evaluates failure (structural failures no longer clear
    already collected diagnostics). **Verification**: four rounds of independent verification
    (t3/t4/t10 + a t5 cross-form matrix) and one review (t6) all passed; the corpus differential was
    340/340 line-by-line IDENTICAL, IR snapshots showed zero drift, and the test count rose from
    2643 to 2656. **Existing gaps discovered and fixed in the same round**: F1 (for rootless
    multi-file check, request names and IR definition keys have different sources → silent failure
    to specialize; see the implementation note in the WBS 3.4.8 row)—the fix precisely
    reverse-looks-up the real definition key on the aggregation side (no heuristic), with the first
    version precisely reverse-looking-up the real definition key on the aggregation side
    (`flat_defs`); **same-day erratum**: that bridge was subsequently deleted during a regression
    fix, and the root cause was instead solved by decoupling the dual use of `module_key`
    (`script_mode`), with all three drawing from the same source: `{unit key}.{name}`. The
    regression (CI documentation-example gate, 258 blocks with 10 failures → 0 failures) is located
    and fixed in the implementation note in the WBS 3.4.8 row. **Retained record (existing, not a
    regression from this round)**: the E3005 help text does not match the resource-protection
    semantics; the multi-file E3005 span label is misaligned (reproducible with the HEAD binary);
    the type-parameter position dependency on the request-collection surface remains (same surface
    assigned to 3.5).

20. 3.9.1 / 3.10.1 / 3.11.1 implemented, with diagnostic-surface closure (2026-10-12, 809b9b936 +
    8605a081b + two subsequent commits). **3.9.1 (execution-layer guard reachable)**: interpreted
    calls were changed to **explicit stack-driven
    execution**—`CallStatic`/`CallVirt`/`CallDyn`/`Spawn`/`SpawnFromList` push frames and then
    return control to the outer `step_one`; the frame carries
    `ReturnTarget{Host|CallerSlot|Discard}`, and on return writes the value back to the caller's
    slot; multiple call instructions continue through the frame's `pending_calls`. Baseline
    measurement showed that each interpreted-call level consumed **2544 B** of native stack, with
    the crash threshold at `count_down(394)` (1 MiB on the Windows main thread); after the fix,
    20,000 levels of recursion can run on a 512 KiB stack thread (approximately zero per level). The
    guard (`push_frame`) is therefore reachable from every entry point and under every
    `max_stack_depth` value; `ExecutorError::StackOverflow` now carries the actual limit (previously
    `util/diagnostic/mod.rs` always passed 0). **The original 3.11.2 (truncating deep-stack
    backtraces) was merged into this task by user decision** (same location in the file and
    indivisible at file granularity): the backtrace now shows the first 16 frames + an omitted-frame
    count + the last 8 frames, while shallow backtraces remain frame-for-frame unchanged. **3.10.1
    (no compile-time gate for native recursion, #447)**: locate first, then change—the crash point
    was recursive `MonoType::type_name` (**328 B/level**, identified using an SP probe +
    per-operation threshold measurement); the same path also had derived `Clone` (~400 B/level), a
    deep copy in `substitute`, `type_name_hash` (164 B/level), and `collect_generic_type_refs`;
    after converting these four sites to work lists and removing one deep copy of the entire request
    per level, the pathological generic recursion at `mono.max_depth=5000` produces **E3005 (with
    the real limit)** instead of overflowing the stack. **3.11.1 (task-boundary error fidelity,
    #448)**: the task-result error side was changed from a value to a **structured form**
    (`TaskResult = Result<SyncValue, TaskFailure>`, `TaskOutcome::Err(TaskFailure)`), with values
    restored structurally across the boundary; the task-side E6001/E6003/E6004/E6008 messages are
    word-for-word identical in Standard and Embedded modes. Two **pub API payload-shape changes**
    are recorded in the commit as `BREAKING CHANGE`. **Commit-strategy note**: 3.9.1 and 3.11.1
    **cannot be split at file granularity**—`interpreter/executor/executor.rs` simultaneously hosts
    the trampoline and the error-channel producer/consumer sites, and the `TaskFailure` definition
    in `runtime/engine.rs` cannot be moved to only one side without breaking the build (pre-commit
    compiles only the staged subset and was rejected twice); following the same policy as #15, both
    are combined into **one atomic commit**. **Known boundaries and follow-up**: derived Drop (~75
    B/level) ⇒ `mono.max_depth ≳ 13000` may still crash; the E4012 (constant-evaluation) gate relies
    on native recursion (3,696 B/level, the default 256 levels ≈ 924 KiB) and currently has zero
    call sites and is unreachable in production, so future wiring must close the same family of
    issues; the Standard-mode task interpreter inherits the parent executor's `ExecutorConfig` ⇒ its
    E6004 limit shares the host configuration's source (WBS 3.12, implemented 2026-12-03; 1024 under
    the default configuration); the test runtime budget is tracked by a separate issue #449
    (pathological fixture 76 s, clippy on both targets, full submission run), outside this RFC's
    implementation surface. **Corpus directory stratification (same round, 8605a081b)**: 212
    fixtures from `02-type-system` (78) and `06-compile-errors` (134) were moved into 23
    category-specific subdirectories, and 88 IR snapshots were relocated along their mirrored paths;
    the corpus baseline was regenerated in the same commit (342 lines, independently recomputed and
    compared line by line: only the `file` field and two new changes); 41 snapshots were regenerated
    because their file-header paths became longer, and line-by-line verification found **only
    span-offset changes** (zero differences after normalizing offsets).
21. Unified LSP semantic-data pipeline (4.6.1, 2026-10-16). Diagnostics and semantic data are
    produced by the **same compilation**, and cross-file references within a project carry
    `resolves_to` pointing to the actual definition. The old form triggered **two** compilation
    passes on didOpen/didChange: diagnostics used the unified Driver pipeline, while semantic data
    used a manual lex→parse→single-file typecheck in server.rs (no module registry, project-internal
    `use` resolution failed, reference events were not generated, and cross-file
    navigation/rename/find-references silently failed—the silent failure registered as D55 was
    closed in this task). **Implementation**: (1) `Export` carries `definition_span` (harvested from
    the AST identifier node by `extract_module_info`, with the same source and value as the checker
    definition event's `def_span`; native std is always None), and `ModuleInfo` carries
    `definition_file` (filled by the Registry arm from `DiscoveredFile`); (2) when the checker
    drains reference events, it uses `import_def_locations` to redirect cross-file imported items'
    `resolves_to` from the use line to the actual location in the defining file (std imports have no
    registration and remain on the use line); (3) the checker's module identity changes from the
    unified `"<module>"` to the unit file path (this value is consumed only by the semantic-data
    surface, with zero diagnostic consumption—all four `env.module_name` consumption sites were
    verified); (4) `DriverOutcome` gains a `semantic_db` channel—CollectAll forms (the Lsp target
    file regardless of diagnostic success + the SingleFile fallback) feed into it, and the Lsp arm's
    tail injects the top-level export definition surface for non-target files from the registry
    (`external_definitions`, allowing navigation to unopened files; type/submodule exports are not
    injected—typecheck-side type registration does not produce definition events, and both sides
    preserve the same gap); (5) the orchestrator gains `analyze_source_in_project`
    (`analyze_source_in_project` delegates to it and takes only the diagnostic half); (6) the
    LSP-side `analysis.rs` single-compilation entry point replaces the manual pipeline
    (`update_semantic_db` is removed from server.rs), and World keys are unified as normalized file
    URIs (`uri.rs`: `path_to_uri(uri_to_path(u))` is idempotently normalized, with drive-letter case
    and `%XX` encoding differences normalized to the same key). **Incidental fix (D59 routing class
    B—the old behavior silently did nothing, without changing the externally visible behavior of any
    previously successful program)**: cross-file navigation/rename/find-references within a project
    changes from silently failing to hitting the actual definition; lexical errors no longer discard
    semantic information, because the old manual pipeline is replaced by partial-AST coloring (an
    extension of the 4.2.6 editor philosophy); when the target file has type errors, semantic data
    is no longer discarded along with `type_result` (coloring/navigation no longer disappear during
    intermediate typing). **Pinned tests**: six at the driver level (target-file path key /
    cross-file `resolves_to` + external-definition-surface round trip / std import fallback to the
    use line / preservation for erroneous files / single-file fallback path key + error
    preservation) and one LSP e2e test (red before green, empirically proving that navigation
    previously returned None), plus four URI-normalization tests.

**Changes required for the ten entry points (function by function)**:

| Entry point                                                                      | After the change                                                                                                                                    |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Pipeline::run` (`pipeline.rs:154-173`)                                          | Only constructs `Program { kind: SingleFile }` and invokes `Driver::run` (implemented)                                                              |
| `Compiler::compile` (`compiler.rs:95`)                                           | Unchanged (already a stateless wrapper)                                                                                                             |
| `compile_project` (`orchestrator.rs:131-167`)                                    | Only constructs `Program { kind: MultiFile, aggregation: FailFast }` and invokes Driver (implemented)                                               |
| `check_project` (`orchestrator.rs:188-213`)                                      | Only constructs `Program { kind: Check, aggregation: CollectAll }` and invokes Driver (implemented)                                                 |
| `analyze_source_in_project` (`orchestrator.rs:239-276`)                          | Only constructs `Program { kind: Lsp }` and invokes Driver; results are filtered to the target file (implemented)                                   |
| `compile_embedded_module` (`orchestrator.rs:999-1034`)                           | Only constructs `Program { kind: Embedded, units: [embedded] }` and invokes Driver (implemented)                                                    |
| `lib::run_file`                                                                  | Unchanged (delegates to `run_project` or `SingleFile`)                                                                                              |
| `lib::run_project`                                                               | Unchanged (delegates to Driver)                                                                                                                     |
| Project branch of `lsp::handlers::diagnostics` (starting at `diagnostics.rs:11`) | Within a project, uses `analyze_source_in_project` (`Program { kind: Lsp }`); see the same file for the single-file branch (implemented)            |
| `check_files_with_diagnostics` (`diagnostic/mod.rs:795-855`)                     | The `standalone` branch is grouped by project root and uniformly uses `Program { kind: Check }`; `check_single_file` has been removed (implemented) |

**Duplication between `check_project` and `compile_project` (approximately 40% shared / 60%
divergent)**. The shared parts are: vendor-consistency verification, file discovery,
`build_registry_from` (removed on 2026-10-26 during cleanup of zero callers; retained here as
historical narrative), `all_method_bindings`, the parsing loop, per-file checker assembly, and
result handling. The divergent parts are items 2/3/4/5/7/8/9/10/11 of the 11-item table above.
**This 40% shared skeleton is precisely the value range of `Driver`**—all 60% of the divergence
consists of either “a different set of stages” or “a different aggregation mode,” and these are
exactly what the two `Program` fields can fully express.

### 4. Failure semantics: `Continue` / `Abort` / `Warn`

```rust
pub enum StageOutcome {
    Continue,  // Stage succeeded; continue
    Abort,     // Stage failed; terminate this compilation
    Warn,      // Stage had a non-blocking problem; continue
}
```

**Key design decision: “skipping a stage because an upstream stage failed” is not a stage return
value.**

The reason is that skipping is determined by **topology**, not by the stage itself. If every stage
returned `Skipped` on its own, information about “why did I not run?” would be scattered across 12
stages and could not be centrally audited. Instead, `dispatch` determines this at the start of each
loop iteration based on dependencies:

```rust
if !state.deps_satisfied(stage) {
    state.record_skipped(stage);
    continue;
}
```

**`Skipped` must produce a diagnostic.** This rule directly addresses the defect targeted by this
document—the current `if !proof_calls.is_empty()` at `pipeline.rs:187` is a silent “skip” that
produces no diagnostic, merely because the obligation happens to be empty. Once the rule is
established, every “Y did not run because X was not done” must be explainable.

Diagnostic text must distinguish three skip reasons:

| Reason                                                      | Text direction                                                                                                                         |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Caused by an upstream `Abort`                               | “Stage Y did not execute because upstream stage X failed”                                                                              |
| Caused by an empty prerequisite obligation                  | “Stage Y did not execute because there were no pending obligations (normal)”—**severity = Info; not counted toward the warning count** |
| Preconditions not met (e.g. `config.mono.enabled == false`) | “Stage Y did not execute because it was not enabled by configuration”                                                                  |

The second category is critical: it distinguishes “normal skipping” from “abnormal skipping” in the
diagnostic stream without polluting `yaoxiang check`'s `warning_count` (the non-blocking contract
depends on this count at `diagnostic/mod.rs:637-641`).

### 5. Diagnostic aggregation modes: `FailFast` vs `CollectAll`

```rust
pub enum Aggregation {
    FailFast,    // Abort on the first error (compile paths)
    CollectAll,  // Collect all diagnostics (check / LSP paths)
}
```

| Mode         | Users                                                                                                                                                                             | Current equivalent |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `FailFast`   | `compile_project` (`orchestrator.rs:125-137`, returns `OrchestratorError::TypeCheck` on the first error), `Pipeline::run` (four early returns at `pipeline.rs:150/162/174/193`)   | Existing           |
| `CollectAll` | `check_project` (`orchestrator.rs:188-213`, via `Program { kind: Check }`), `analyze_source_in_project` (`239-276`), `lsp::handlers::diagnostics`, `check_files_with_diagnostics` | Existing           |

**`Aggregation` must be a field of `Program`, not a global Driver setting**—LSP serves both
project-internal and single-file files in the same process, while the CLI's `run` and `check` are
separate invocations; placing it on Program avoids Driver holding mutable global state.

**Note the semantic difference between the current two typecheck branches**: `check_module`
(`orchestrator.rs:124`) and `check_module_collect_all` (`493`) differ not merely in “whether they
return early,” but in being two different checker entry points. After unification, a single
implementation should be driven by the `Aggregation` parameter rather than retaining both functions
(**this is an additional item requiring verification under “Known Limitations and Risks”**).

---

## Detailed Design

### Type-System Impact

| Change                                      | Type-layer impact                                                                                                                                      |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| New `driver/` module                        | **None**. It introduces no new type representation and does not touch `MonoType` / `PolyType` / `ir::Type`                                             |
| `TypeCheckResult` → `Obligations` migration | **Field types unchanged**, only ownership changes. `release_plan` remains `ownership::ReleasePlan`, and `proof_calls` remains `Vec<ProofFunctionCall>` |
| `Stage` / `Program` / `Obligations`         | **Entirely new types**, unrelated to the language type system                                                                                          |

**This document does not introduce a fourth type representation.** Convergence of the three parallel
type representations (`ast::Type` / `MonoType` / `ir::Type`) is in scope for
`03-type-unification.md` (RFC-039 routing table C).

**Ownership of obligation types and layering**: what migrates into the ledger is **settlement
responsibility**, not ownership of the types. `ReleasePlan` remains defined in
`layers/ownership.rs`, `ProofFunctionCall` remains in `proof/`, and the remaining field types stay
in their original locations; `driver/obligations.rs` holds only the aggregate container and
`assert_drained()`. L3 consumers (such as `ir_gen` reading `release_plan`) continue to receive
concrete field types through parameters and **must not `use crate::driver`**—consistent with the
driver anti-reverse-dependency red line below.

**Dependency direction** (RFC-039 four-layer model): `driver` (L1) depends on the interfaces of
`frontend` (L2) / `middle` (L3) / `backends` (L4); **L2/L3/L4 must not depend back on
`use crate::driver`**. The presence of `Driver` in a `TypeChecker` import is considered a violation
and is intercepted by the proposed `scripts/ci/check-module-boundary.py`.

### Runtime Behavior

| Scenario                            | Before                                   | After                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `yaoxiang run app.yx` (single-file) | 5 stages                                 | Same 5 stages + `assert_drained()` settlement (**4.10.3 revision, 2026-10-15**: CLI `run` no longer uses this pipeline for standalone—now uniformly uses `compile_project` with the MULTI_FILE stage table; Script semantics are driven by the rootless driver. This row now describes only the library paths `lib::run_file` / `Compiler::compile`)                                                                                                                                                                                       |
| `yaoxiang run` (multi-file)         | No proof_execution, no W1001/W1002/W1003 | proof_execution was already connected as a P3 stopgap; **the dead-code-family warnings and W1003 / W1004 / W1005 / W1006 now enter the MultiFile `run` path through the same criterion**—the multi-file `run` W-code set is normalized with single-file `check` (the `dead_code_analysis` arm dispatches by “non-pipeline channel,” and Check / Lsp / MultiFile share one implementation with no second criterion; the FailFast branch of `typecheck_orchestrated` temporarily stores `result.warnings` for external emission by that arm) |
| `yaoxiang check` (multi-file)       | No proof_execution                       | Already connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| LSP (within a project)              | No proof_execution                       | Already connected as a P3 stopgap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Z3 not installed + single-file      | `predicate.rs:35` **panics**             | Changed to `Abort` + E-level diagnostic (**this is a behavior change; see Compatibility**)                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Z3 not installed + multi-file       | Silently skipped                         | Unchanged to `Abort` + E-level diagnostic                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

**The only intentional behavioral break** is replacing the `.expect()` at `predicate.rs:35` with a
returned diagnostic. This aligns with RFC-027 §8's positioning of “not binding to a specific solver”
and the contract already declared at `backend.rs:60` (“the caller should degrade conservently”)—the
current implementation contradicts its own contract documentation.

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

| File                                          | Line range                                     | Change                                                                                                                                                                                                                                                                                                                                                                      |
| --------------------------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/lib.rs`                                  | `24-36` (module declaration block)             | Add `pub mod driver;`                                                                                                                                                                                                                                                                                                                                                       |
| `src/lib.rs`                                  | `140-147`                                      | Change `run_file` to construct `Program { kind: SingleFile }`                                                                                                                                                                                                                                                                                                               |
| `src/lib.rs`                                  | `154-167`                                      | Change `run_project` to construct `Program { kind: MultiFile }`                                                                                                                                                                                                                                                                                                             |
| `src/frontend/pipeline.rs`                    | `154-173`                                      | Replace the `Pipeline::run` body with Program construction + Driver invocation                                                                                                                                                                                                                                                                                              |
| `src/frontend/pipeline.rs`                    | `275-278`                                      | Move dead-code analysis out and into the `Stage::DeadCodeAnalysis` arm                                                                                                                                                                                                                                                                                                      |
| `src/frontend/pipeline.rs`                    | `306-311`                                      | **Retain** `run_proof_execution`, move it into `driver`, and use it as the `Stage::ProofExecution` implementation                                                                                                                                                                                                                                                           |
| `src/frontend/pipeline.rs`                    | `381-389`                                      | Move monomorphization out and into the `Stage::Monomorphization` arm                                                                                                                                                                                                                                                                                                        |
| `src/frontend/module/orchestrator.rs`         | `131-167`                                      | Reduce `compile_project` to a Program constructor                                                                                                                                                                                                                                                                                                                           |
| `src/frontend/module/orchestrator.rs`         | `188-213`                                      | Reduce `check_project` to a Program constructor                                                                                                                                                                                                                                                                                                                             |
| `src/frontend/module/orchestrator.rs`         | `239-276`                                      | Change `analyze_source_in_project` to use Driver                                                                                                                                                                                                                                                                                                                            |
| `src/frontend/module/orchestrator.rs`         | `1374`                                         | Change `compile_embedded_module` to `Program { kind: Embedded }`                                                                                                                                                                                                                                                                                                            |
| `src/frontend/module/orchestrator.rs`         | `486-494`                                      | Drive the `check_module` / `check_module_collect_all` choice in `typecheck_with_registry_in` through the `Aggregation` parameter                                                                                                                                                                                                                                            |
| `src/lsp/handlers/diagnostics.rs`             | Starting at `11`                               | Change the project branch to use `analyze_source_in_project` (`Program { kind: Lsp }`); delete the manual stage sequence                                                                                                                                                                                                                                                    |
| `src/util/diagnostic/mod.rs`                  | `565-619`                                      | Uniformly use `Program { kind: Check }` in `check_files_with_diagnostics`                                                                                                                                                                                                                                                                                                   |
| `src/util/diagnostic/mod.rs`                  | `795-855`                                      | After grouping, uniformly use `Program { kind: Check }`; remove `check_single_file`                                                                                                                                                                                                                                                                                         |
| `wasm/src/lib.rs`                             | `30-36`, `42-51`                               | Change `test_compile` / `run_code` to construct `Program { kind: WasmPlayground }` (currently they implicitly reach path 1 through `Compiler::compile_with_source`)                                                                                                                                                                                                         |
| `src/frontend/core/sema/layers/predicate.rs`  | `34-36`                                        | Change `.expect()` to return `SMTResult::Unknown` + a diagnostic (**behavior change**)                                                                                                                                                                                                                                                                                      |
| `src/frontend/core/sema/checker.rs`           | `1303-1314`                                    | Change the `ProofResult::Unproven { .. } => {}` empty arm to emit a diagnostic (**fixes the second silent discard point**)                                                                                                                                                                                                                                                  |
| `src/frontend/core/sema/checker.rs`           | `TypeChecker::ownership_inputs` decision point | Add a warning diagnostic to the `unwrap_or_default()` degradation path                                                                                                                                                                                                                                                                                                      |
| `src/frontend/core/sema/checker.rs`           | `1244`                                         | Correct the comment that disagrees with `1320`                                                                                                                                                                                                                                                                                                                              |
| `src/frontend/core/sema/layers/README.md`     | Entire file                                    | Change the layer-order table to the **actual** execution order; delete “an upper layer does not run when a lower layer fails” (there is no short-circuit)                                                                                                                                                                                                                   |
| `src/frontend/core/sema/proof/smt/backend.rs` | `67-72`                                        | **Per D58**: add a process-wide shared singleton (`LazyLock<Mutex<Option<Box<dyn Solver>>>>`) + a `with_shared_solver` closure interface; change the three consumer sites in `predicate.rs`/`checker.rs`/`ownership.rs` to use the shared interface. The bare `&'static` reference form is infeasible (`dyn Solver` is not `Sync`); the original wording is governed by D58 |

**Deletions**: `check_single_file` and the LSP manual lex/parse sequences (both `diagnostic/mod.rs`
and `lsp/handlers/diagnostics.rs` have converged on `Program { kind: Check }` / `Lsp`).

**No changes**: the production-side logic of the `Unproven` branches (now distributed among
`revalidate_refined` / `check_call_arg_refinements` / `check_return_refinement` in
`checker/refinement.rs` and the ownership-result handling arm in `checker.rs`; originally
`checker.rs:5164/5179/5306/5318/5420/5448`, relocated by P5 5.2.1)—the logic itself is correct;
**the problem is in the consumer, not the producer**, and changing the producer would conceal the
architectural defect; `Cargo.toml`; any `#[cfg(target_arch = "wasm32")]` branch (wasm branch
reachability assessment belongs to `06-cleanup-inventory.md`).

### Backward Compatibility

| Change                                                           | Compatibility                                                                          | Handling                                                                                                                                       |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Add proof_execution to the multi-file path                       | **Breaking**: constraints that previously passed silently will now report E4018        | Write `test_multifile_proof_obligation_not_dropped` **red first**, then fix; release in stages; expect diagnostic-set changes in the CHANGELOG |
| Add W1001/W1002/W1003 to the multi-file path                     | **Breaking**: programs that previously compiled successfully will now produce warnings | Warnings are non-blocking (`warning_count` is counted separately, `diagnostic/mod.rs:637-641`), with no exit-code change                       |
| The first run of `assert_drained()` produces W-level diagnostics | **Breaking**: diagnostic set grows                                                     | Move from W to E in two steps, S2/S4                                                                                                           |
| Replace the `predicate.rs` panic with a diagnostic               | **Improvement**: no more crash                                                         | No break                                                                                                                                       |
| `build` / `dump_bytecode` subcommands                            | **No impact**                                                                          | These paths do not pass through proof_execution                                                                                                |
| Migrate `TypeCheckResult` fields to `Obligations`                | **Internal refactor**                                                                  | Synchronize any external dependencies on the `pub` API surface; all in-repository consumers are listed in the change list                      |

---

## Implementation Points

This document corresponds to **P3 (fixing the correctness defect)** and **P4 (stage contracts and
the unified Driver)** in RFC-039's global stage sequence. The following S1-S5 are the internal
implementation order of this document. **The acceptance criterion for every step references the C2
category of the [Equivalence Criteria Document](07-equivalence-oracle.md)** (orchestration changes:
identical **diagnostic sets** across entry points + identical corpus behavior).

### S1: Establish the criteria (red first)

**A prerequisite; cannot be skipped.** The defect criterion must first be written as a failing test.

| Deliverable                                                                                                                                                      | Acceptance                                                                                                                      |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `test_multifile_proof_obligation_not_dropped`                                                                                                                    | **Must be red**. If it unexpectedly passes, the defect analysis in this document must be re-reviewed                            |
| Multi-file corpus layer: create `tests/yaoxiang-multifile/` (decision D48—do not mix it into the single-file corpus tree; project fixtures with `yaoxiang.toml`) | The diagnostic sets of the single-file and multi-file versions can be compared                                                  |
| `src/driver/tests/obligations.rs` skeleton (initially `#[ignore]`)                                                                                               | Marked `#[ignore]`; turned green in S4 (red state retained in the record: after removing the sole settlement point, `pairs: 0`) |

**Rollback point**: no code changes; only new tests.

### S2: Introduce `Stage` + `Program` without changing behavior

| Deliverable                                                | Acceptance (C2)                                                                                      |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `driver/stage.rs`, `driver/program.rs`, `driver/unit.rs`   | `test_program_stage_coverage`: `Program::stages()` ⊆ `Stage::ALL` and equals the expected array      |
| Change `pipeline.rs:154-173` to invoke Driver              | **The single-file path's diagnostic set and exit code are byte-for-byte identical**                  |
| Differential test across the full corpus (293 `.yx` files) | Diagnostic list (sorted by `(code, file, line)`), exit code, and stdout/stderr are all **zero-diff** |

**This stage deliberately fixes no bugs**—it only moves existing behavior into Driver. Acceptance is
at the C1/C2 zero-diff level.

**Rollback point**: `git revert` a single commit to restore `pipeline.rs` to its original state.

### S3: Merge the four orchestrator entry points + fix the defect

| Deliverable                                                                                                                         | Acceptance (C2)                                                                           |
| ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Change all of `compile_project` / `check_project` / `analyze_source_in_project` / `compile_embedded_module` to Program constructors | The four entry points' diagnostic sets are identical after normalization by `Aggregation` |
| `check_single_file` (already removed)                                                                                               | `yaoxiang check` behaves consistently inside and outside a project                        |
| Delete the LSP manual stage sequence                                                                                                | LSP and CLI produce the same diagnostic set for the same file                             |
| **`test_multifile_proof_obligation_not_dropped` turns green**                                                                       | The defect is fixed                                                                       |
| Fix the ownership-layer `Unproven` empty match arm (originally `checker.rs:1313`)                                                   | `test_no_silent_pass_on_unproven`: `Unproven` must produce a diagnostic in every mode     |
| Change `.expect()` at `predicate.rs:34-36` to a diagnostic                                                                          | No panic when Z3 is absent                                                                |

**Rollback point**: the defect fix and structural merge must be **two separate commits**. If the
structural merge causes problems, only the structural commit can be rolled back while retaining the
defect-fix commit—at that point `test_multifile_proof_obligation_not_dropped` remains green; the
reverse (retaining the structure and rolling back the fix) turns it red and is an unacceptable
intermediate state that must not be merged.

### S4: Enable the obligation ledger

| Deliverable                                  | Acceptance                                                                                                                                                                           |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `driver/obligations.rs` + `assert_drained()` | The 20 cases in `src/driver/tests/obligations.rs` turn green (implemented form described in §2 “Implemented Form of the Obligation Ledger”; the file is authoritative for the count) |
| `scripts/ci/check-obligations.py`            | Static gate takes effect                                                                                                                                                             |
| Promote obligation diagnostics from W to E   | Manually review every new E after the full corpus differential                                                                                                                       |

**Rollback point**: the severity of `assert_drained()` can be controlled by a configuration option;
switching between W and E does not require structural changes.

### S5: Finish the proof layer and wasm

| Deliverable                                                                                                                                                                                                                                        | Acceptance                                                                                                                                                                       |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the layer order in `layers/README.md` to the actual order                                                                                                                                                                                   | The documentation corresponds line by line to the call sites in `checker.rs`                                                                                                     |
| Process-wide shared singleton in `backend.rs` (D58; **hard prerequisite: Unknown must not enter the cache**—otherwise a timeout would be fixed across compilations by the process-wide cache and would pollute cross-thread sharing in cargo test) | Production-path `default_solver()` call sites drop to zero (tests only); cache hit rate is observable across all three consumer sites (counter already implemented in 89576fafd) |
| Add a warning to the degradation path at the `TypeChecker::ownership_inputs` decision point in `checker.rs` (ownership block `:1296-1340`, emission point `:1531`)                                                                                 | A diagnostic is produced when there is no `body_checker`                                                                                                                         |
| Reachability assessment for the 10 wasm attributes in `orchestrator.rs` (4 positive + 6 negative)                                                                                                                                                  | The conclusion is sent to the “F2 Assessment” subsection of `06-cleanup-inventory.md`; this document registers only the assessment requirement                                   |

**Note**: correcting the layer order changes the diagnostic set and may expose many previously
silent `Unproven` cases. **This item must proceed independently of S1-S4** and must not be mixed
into the same PR as the entry-point merge.

## Key Decisions and Rationale

| Decision                 | Resolution                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stage model**          | `Stage` is a compile-time exhaustively representable enum with 12 variants; **runtime registration is rejected**                                                                                                                                                                                                                                                                                                                                                                                             | An exhaustive `match` is zero-cost compile-time enforcement: adding a variant causes `dispatch` to fail compilation. This is isomorphic to the mechanism already proven effective by the opcode table in RFC-039 routing table B. `StageScope` further turns “per module or per project” into a type-level fact, eliminating call-count questions that require human reasoning                                                                                                               |
| **Obligation mechanism** | `Obligations` + `assert_drained()` perform **runtime** settlement and are used together with the **static** gate `scripts/ci/check-obligations.py`; the **final severity is E** (user decision A on 2026-10-13: same-code promotion to E, code unchanged; **implemented form described in §2 “Implemented Form of the Obligation Ledger”**: the ledger does not duplicate the field structures; the red list—zero after cleanup—retains the mechanism but does not enter the user-visible diagnostic stream) | It fixes an entire class of bugs, not one bug: at least two same-class risks have been verified (`proof_calls`, `checker.rs:1313`), and all 13 obligation fields are within scope. The two-step W→E transition was intended to keep each C2 criterion usable—now that the inventory has been cleaned to 13 entries and the red list is empty, the healthy state emits nothing, so the final state directly uses E (see parts VII and VIII of §2 “Implemented Form of the Obligation Ledger”) |
| **Fix scope**            | Fix the **consumer side** (orchestration layer); do **not** change the production-side logic of the `Unproven` branches (now three locations in `checker/refinement.rs` and one in `checker.rs`; originally `checker.rs:5164/5179/5306/5318/5420/5448`)                                                                                                                                                                                                                                                      | The problem lies in the consumer, not the producer. Changing the producer would conceal the architectural defect behind “the logic has been fixed,” while the logic of these three branches is itself correct                                                                                                                                                                                                                                                                                |

This design additionally eliminates two classes of cracks:

- **The crack between “documentary promise” and “code behavior.”** The “silent pass must not return”
  statement in `checker/refinement.rs` (originally `checker.rs:5165`) is a **document-level
  contract**, enforced by `assert_drained()`.
- **The crack of “an array that someone forgot to append to.”** The current implementation has five
  functions with hand-written invocation sequences; after unification, there is one stage table, and
  a missing new-stage connection fails at compile time.

### Rejected Approaches

- **Generic stage chain `Stage<A, B>`
  (`pipeline!(Lex -> Parse -> Typecheck<Ast> -> Proof<Ast> -> Ir)`)**—seven of the 11
  inconsistencies (two dead-code-analysis implementations, W1006, W1003, monomorphization, role
  context, and IR generation/linking) **involve no type-interface continuity**; they are
  configuration questions of “whether to run a particular analysis.” It also cannot express
  `Aggregation`, and would only move the `check_module` / `check_module_collect_all` choice from the
  function layer to the type layer.
- **`dyn Stage` + runtime registration (`driver.register(Box::new(...))`)**—this cancels
  compile-time exhaustiveness: adding a stage no longer causes `dispatch` to fail compilation,
  replacing “five functions with hand-written invocation sequences” with “an array someone forgot to
  append to,” precisely the cause of the current 11 inconsistencies. This repository already
  contains a counterexample of the same form: the `ModuleDependencyGraph` / `affected_modules` /
  `ModuleCache` / `HotReloader` described under `docs/src/dev/design/check/` have zero
  implementations.
- **Fixing only the bugs without changing the structure**—this would fix the two known bugs, but
  cover only one of the obligation fields; `Stage` would remain scattered across five functions, and
  the next point of divergence would continue to grow from there. **It must be done first** (as part
  of S1/S3), because the structural refactoring needs a known red test to prove that the criterion
  works.
- **Making `proof_calls` public and adding `debug_assert`**—`check_module` is a general entry point
  and does not know who the caller is, so `debug_assert!(<caller will handle>)` cannot hold;
  `#[must_use]` warns only when the field is discarded **as a whole**. This searches for the bug at
  the wrong layer: the bug is in the orchestration layer, so detection must occur there too.

## Known Limitations and Risks

- **Slimming down `orchestrator.rs` makes it harder to read in the short term.** After the 139-line
  `compile_project` is split into a “Program constructor + several driver arms,” readers must cross
  two files to understand the flow. This is the common cost of refactorings that “centralize
  wiring.”
- **S3 significantly changes the diagnostic set, in the direction of “exposing previously silent
  problems.”** After the fix, users may report a batch of “new errors”—these are real bugs that were
  never reported before. The CHANGELOG must state this explicitly.
- **Switching the severity of `assert_drained()` requires manual field-by-field judgment.** In some
  obligation fields, the absence of a consumer (for example, `module_namespaces`) may mean that
  consumption is not required by design and should not be reported. S4 must review each field rather
  than applying a one-size-fits-all rule.
- **The `Program` abstraction may be premature.** If the stage sets of certain entry points remain
  unstable for a long time, `stages()` could degenerate into a “free parameter that accepts a
  different array on every call,” and the contract constraint would fail. **Mitigation:
  `test_program_stage_coverage` asserts that `stages()` can only come from the six predefined
  combinations.**
- **Dependency on criteria**: the defect-fix criteria for S1/S3 depend on the multi-file corpus
  layer being established first under the [Equivalence Criteria Document](07-equivalence-oracle.md).
  **If that document has not first established the multi-file corpus layer, S1 cannot be
  accepted**—the existing 293 corpus files all take the single-file path and provide zero coverage
  for this class of defect. This document does not cover the IR verifier (`verify_loose`); that
  prerequisite work is outside its scope.
- **Correcting the layer order exposes previously silent `Unproven` cases** (`equivalence` is not in
  the pipeline at all, and the `termination` and `ownership` order is the reverse of the declared
  order). This is a diagnostic-set change risk and should proceed independently.
- **Thread safety after converting the SMT backend to a singleton remains unsettled.**
  `backend.rs:13-19` already states that `Solver` is `Send` but not `Sync`, and the `Z3Backend`
  cache uses `RefCell`; after converting it to a singleton shared across compilation units, all
  access paths must be confirmed to pass through `Mutex`.
- **Stage parallelization has not been assessed.** Multi-file typechecking is naturally
  parallelizable, but parallelism can **mask order-dependency defects** (such as the actual order
  dependency between termination and ownership). It should be considered only after the equivalence
  criteria have stabilized.

> **All open questions originally listed in this section have been decided.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) for each decision
> (D1–D64). **This document leaves no pending items.**

## See Also

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — four-layer
  model, stage contracts, criterion tiers, decision registry D1–D64
- [01-routing.md](01-routing.md) — stage tables and dependency-direction rules,
  `scripts/ci/check-module-boundary.py`
- [03-type-unification.md](03-type-unification.md) — convergence of the three parallel type
  representations (this document introduces no fourth)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — wasm branch reachability cleanup;
  `checker/semantic_tokens.rs` `include!` refactoring
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C1-C6 tiers, three layers of criteria,
  `test_multifile_proof_obligation_not_dropped` defect criterion
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — design source for Phase 2.5 proof-function execution
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — reference
  code table for the `build.rs:19-55` gate
- `src/frontend/core/sema/checker/refinement.rs` — explicit statement that “silent pass must not
  return” (originally `checker.rs:5165-5169`)
- `src/frontend/core/sema/layers/README.md` — layer invocation table and the true identity of
  `equivalence` (no short-circuit)
- `src/frontend/core/sema/layers/predicate.rs:31-32` — explicit rationale for hard failure during
  SMT initialization
- `src/frontend/core/sema/proof/smt/backend.rs:60` — contract declaration that “the caller should
  degrade conservently” (contradicts `predicate.rs`)
- `src/frontend/core/sema/types.rs:16-107` — 16 obligation fields that downstream code must consume
  (after the 3.4.4/3.4.5/3.4.9 cleanup)
- `src/frontend/core/sema/tests/rfc027_refined_transparency.rs:13-15` — the unit test's own
  statement that it “stops before pipeline”
- `tests/yaoxiang/06-compile-errors/refinement/refined_annotation_literal_violates_err.yx:12-13` —
  the corpus's own statement that it is “executed by pipeline.rs after check_module”
- `compile_playground` in `wasm/src/lib.rs` (used by `run_code` to compile)—the playground's fourth
  compilation caller (the single-file path, so proof_execution is executed)
- `wasm/Cargo.toml:10-18` — cdylib + wasm-bindgen are in the shim crate rather than the main crate
- `build.rs:19-55` — build-time error-code gate, a model for this project's enforcement mechanisms

# Compilation Stage Contract and Obligation Ledger

> This document describes the structure currently in effect in the L1 orchestration layer: the stage
> set, the shape of `Program`, the sole `Driver`, and the delivery and settlement of cross-stage
> obligations. The four-layer model is described in
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md); stage implementations are in
> `src/driver/`.

## Stage Model

Compilation stages are **exhaustively enumerable**: adding a new stage requires adding a `Stage`
variant, and the exhaustive `match` in `Driver::dispatch` enforces this at compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order according
to data dependencies:

```text
VendorConsistency → Discovery → Parsing → Registry → RoleClassification
→ Typecheck → DeadCodeAnalysis → ProofExecution → GlobalSlotAlloc
→ IrGeneration → Linking → Monomorphization
```

`StageScope` declares the execution granularity of each stage:

- `PerModule`: Executed once per compilation unit.
- `Project`: Executed once per project; `dispatch` structurally guarantees that it runs only once.

Stage implementations are dispatched by stage name in `src/driver/arms.rs`; `Driver` is responsible
only for ordering, skipping, and failure propagation.

## Program and Entry Point

`src/driver/program.rs` describes a single compilation as a `Program`:

| `ProgramKind`    | Purpose                                           |
| ---------------- | ------------------------------------------------- |
| `SingleFile`     | Single-file `run`                                 |
| `MultiFile`      | Multi-file project `run`                          |
| `Check`          | `yaoxiang check` (diagnostics only; no execution) |
| `Lsp`            | Compilation for LSP requests                      |
| `Embedded`       | Internal compilation, such as embedded std        |
| `WasmPlayground` | wasm playground                                   |

`ProgramKind::stages()` is the sole source of the stage table; callers cannot pass arbitrary arrays.
`Aggregation` determines how diagnostics are aggregated: `FailFast` is used for compilation paths,
while `CollectAll` is used for `check` and LSP.

`Driver` is the only place where `Program` is interpreted; cross-stage diagnostic aggregation and
exit-code determination are handled in `src/driver/diagnostics.rs`.

## Skipping and Failure

Stages may be skipped because an upstream stage failed or the relevant configuration was disabled.
The reason is recorded in `SkipReason`:

- `UpstreamFailed`: The upstream stage failed, so this stage did not run.
- `ConfigDisabled`: Disabled by configuration (such as the mono depth/toggle).
- `NoObligations`: There is no data that needs processing (skipping does not mean discarding).

Skipping must be **explicitly recorded**; it is forbidden to disguise “having run” with an empty
result.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories:

1. **Cross-stage obligation fields**: The producer must deliver them, and the consumer must read
   them.
2. **Non-obligation fields**: They do not constitute cross-stage contracts; the reason must be
   recorded individually (diagnostic channel, in-tree fact, existing read without a declared
   contract, etc.).

The union of the two categories must equal all fields in the struct. The following three locations
must match exactly:

- The `INVENTORY` in `src/driver/obligations.rs`;
- The `TypeCheckResult` field definitions in `src/frontend/core/sema/types.rs`;
- The §Obligation Fields table in this document (the header declares the count).

`scripts/ci/check-obligations.py` performs a bidirectional reconciliation: adding a field without
registering it, deleting a field without synchronizing it, or any drift between the table and the
code causes an immediate failure. The criterion is anchored to the field set and actual reads, not
to line numbers.

### Delivery and Settlement

Obligations are delivered at the producer (`deliver`) and read at the consumer. `Driver::run` calls
`assert_drained` once at the end of the stage table to settle them. The following cases pass:

- There are no obligations.
- The consumer stage is not in this `ProgramKind`’s stage table.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation was delivered, and the consumption ledger has no unconsumed keys.

All other cases produce `W1090`, with emission level `Severity::Error`. The W-family code is
retained: the same fact is never assigned two codes, and the severity is explicitly specified at the
settlement point.

`ReleasePlan` and `overload_resolutions` additionally maintain consumption ledgers
(`ConsumptionLedger`): keyed by `PlanId` (the structural identity of a statement/call site),
retrieving an entry records it as consumed; if unconsumed keys remain after a compilation run,
`W1090` is produced. The audit surface `DriverOutcome.obligations` provides settlement details for
every run.

### Obligation Fields: 16 “Contract-on-Output” Fields

| Field                        | Producer → Consumer                               |
| ---------------------------- | ------------------------------------------------- |
| `proof_calls`                | typecheck → ProofExecution                        |
| `release_plan`               | ownership → IrGeneration (`PlanId`-keyed)         |
| `escaped_refs`               | ownership → IrGeneration                          |
| `instantiation_requests`     | typecheck → Monomorphization                      |
| `existential_coercions`      | typecheck → IrGeneration                          |
| `implementation_proofs`      | typecheck → IrGeneration                          |
| `sum_types`                  | typecheck → IrGeneration                          |
| `sum_type_param_names`       | typecheck → IrGeneration                          |
| `operator_dispatches`        | typecheck → IrGeneration (span-keyed)             |
| `overload_resolutions`       | typecheck → IrGeneration (`PlanId`-keyed)         |
| `try_expr_impls`             | typecheck → IrGeneration (span-keyed)             |
| `match_scrutinee_types`      | typecheck → IrGeneration (span-keyed)             |
| `module_namespaces`          | typecheck → IrGeneration                          |
| `record_models`              | typecheck → IrGeneration (quantifier propagation) |
| `type_identity_by_local_key` | typecheck → lower (write name → type identity)    |
| `expr_result_types`          | typecheck → IrGeneration (`PlanId`-keyed)         |

### Non-Obligation Fields

| Field                     | Why It Is Not a Cross-Stage Obligation                                       |
| ------------------------- | ---------------------------------------------------------------------------- |
| `module_name`             | Compilation-unit identity metadata; zero hits in `src/middle`                |
| `diagnostics`             | Error-diagnostic channel; not a “contract on output”                         |
| `bindings`                | Has cross-stage reads, but no contract is declared                           |
| `local_var_types`         | Local type table used for diagnostic rendering                               |
| `semantic_db`             | Consumed by LSP; exposed externally through `DriverOutcome.semantic_db`      |
| `trait_table`             | Cross-stage reads exist, but the documentation declares no contract          |
| `warnings`                | Warning-diagnostic channel                                                   |
| `method_def_ir_names`     | Per-declaration mapping; a miss produces `E3005`, so there is no silent path |
| `interface_impl_registry` | In-tree fact, consumed within the phase                                      |
| `type_identity_index`     | Identity-index snapshot, with zero cross-stage consumers                     |

## Diagnostics and Exit Codes

- Error diagnostics come from each stage’s `Diagnostic` collection and are aggregated by
  `driver/diagnostics.rs`.
- `Aggregation::FailFast`: The first error immediately aborts subsequent stages; `CollectAll`: All
  errors are collected before deciding.
- The exit code is determined by diagnostic severity: if `Severity::Error` is present, the exit code
  is nonzero; `W1090` is error-level, and triggering it counts toward the total number of errors.
- Warnings do not change the exit code, but are included in the diagnostic surface of LSP / `check`.

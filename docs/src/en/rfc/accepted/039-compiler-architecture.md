---
title: 'RFC-039: Compiler Architecture'
status: 'Accepted'
author: 'ChenXu233'
created: '2026-10-03'
updated: '2026-12-04'
accepted: '2026-10-05'
issue: '#430'
---

# RFC-039: Compiler Architecture

## Abstract

The YaoXiang compiler is organized into four layers: orchestration (L1), frontend (L2), semantics
and intermediate representation (L3), and execution (L4). Dependencies between layers are
unidirectional; the stages run in a compilation are determined solely by `Driver`, and the set of
stages is exhaustively enumerable. Obligation fields produced across stages must be consumed
downstream, otherwise the compilation is rejected with `W1090` (error level). Equivalence evidence
for changes is graded according to C1–C6, while semantic fixes are routed according to the criteria
in 07. This RFC defines these contracts; see `01`–`08` in `docs/src/dev/architecture/` for the
details of each layer.

## Four-Layer Model

| Layer               | Directory                                                                              | Responsibilities                                                                                                                                  |
| ------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| L1 Orchestration    | `src/driver/`                                                                          | Determines which stages to run, how many times to run them, and how failures propagate; aggregates cross-stage diagnostics and sets the exit code |
| L2 Frontend         | `src/frontend/core/lexer/`, `src/frontend/core/parser/`, `src/frontend/module/`        | Lexing, parsing, module discovery and registration; produces the AST                                                                              |
| L3 Semantics and IR | `src/frontend/core/sema/`, `src/middle/ir/`, `src/middle/lower/`, `src/middle/passes/` | Type checking, static analysis, monomorphization, AST → ModuleIR, and IR-level validation                                                         |
| L4 Execution        | `src/middle/bytecode/`, `src/middle/passes/codegen/`, `src/backends/`, `src/std/`      | Bytecode format and generation, interpreter, runtime, and standard library                                                                        |
| Shared Data Domain  | `src/ast/`                                                                             | The single AST and type representation; constructed by L2 and consumed by L3                                                                      |
| Peripheral Tools    | `src/formatter/`, `src/lsp/`, `src/repl/`, `src/package/`, `src/util/`                 | Consume only the L1–L4 `pub` API and do not participate in compilation stages                                                                     |

Layer rules:

- Dependencies point only downward. L2 does not `use` `sema`, `middle`, or `backends`; L3 does not
  `use` `lexer` or `parser`; L4 does not refer back to L1 or L2.
- The number of `include!` occurrences is 0.
- Opcode constants are defined only in `src/middle/bytecode/opcode.rs`; `backends/` only consumes
  the opcode vocabulary and does not define it.
- Peripheral tools do not touch `pub(crate)`; the cross-layer `pub(crate)` leakage count may only
  decrease.
- These rules are checked by `scripts/ci/check-boundary.py`, `check-concepts.py`, and
  `check-fanout.py`.

## Stage Contracts

Compilation stages are an exhaustively enumerable set, not a list registered at runtime. Adding a
stage requires adding a `Stage` variant, and the exhaustive `match` in `Driver::dispatch` enforces
its handling at compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order according
to data dependencies:

`VendorConsistency`, `Discovery`, `Parsing`, `Registry`, `RoleClassification`, `Typecheck`,
`DeadCodeAnalysis`, `ProofExecution`, `GlobalSlotAlloc`, `IrGeneration`, `Linking`,
`Monomorphization`.

The scope of each stage is declared by `StageScope`: `PerModule` (executed once per compilation
unit) or `Project` (executed once at project scope). Project-scoped stages are structurally
guaranteed by `dispatch` to run only once.

`src/driver/program.rs` describes a compilation as a `Program`:

- `ProgramKind` has six variants: `SingleFile`, `MultiFile`, `Check`, `Lsp`, `Embedded`, and
  `WasmPlayground`.
- The stage table may use only predefined combinations from `ProgramKind::stages()`; callers cannot
  pass arbitrary arrays.
- `Aggregation` determines diagnostic aggregation: `FailFast` is used for compilation paths, while
  `CollectAll` is used for `check` and LSP.

`Driver` is the only place where `Program` is interpreted; cross-stage diagnostic aggregation and
exit-code determination are handled in `src/driver/diagnostics.rs`.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories: cross-stage obligation fields and
non-obligation fields that do not constitute a cross-stage contract. The union of the two categories
must equal all fields of the struct. `scripts/ci/check-obligations.py` performs a bidirectional
reconciliation, and every added or removed field must be registered in sync.

Obligations are delivered at the producer (`deliver`) and read at the consumer. `Driver::run`
invokes `assert_drained` once at the end of the stage table to settle them. The following cases
pass:

- The obligation is empty.
- The consumer stage is not in the stage table for this `ProgramKind`.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation has been delivered, and the consumption ledger has no unconsumed keys.

All other cases produce `W1090` with severity `Severity::Error`. The code number remains in the W
family: the same fact must not have two codes, and its severity is explicitly specified at the
settlement point.

`ReleasePlan` and `overload_resolutions` additionally carry a consumption ledger
(`ConsumptionLedger`). Entries are keyed by `PlanId`, and reading an entry records it in the ledger;
if any unconsumed keys remain after a compilation run, `W1090` is produced. The audit surface
`DriverOutcome.obligations` provides settlement details for every run.

## Equivalence Criteria

Changes are graded by equivalence strength; not every change is required to use the same criterion:

| Category | Change                                                                         | Criterion                                                               |
| -------- | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| C1       | Pure relocation (splitting files, changing directories, extracting submodules) | Zero diff in normalized IR snapshots                                    |
| C2       | Orchestration changes (stage-based organization, unified Driver)               | Same diagnostic set at each entry point + same corpus behavior          |
| C3       | Type representation convergence                                                | Same diagnostic codes and messages (order may be normalized)            |
| C4       | IR shape changes (conversion to SSA)                                           | Behavioral equivalence + IR structural invariants                       |
| C5       | Frontend paradigm changes                                                      | AST snapshot + diagnostic code/span + behavior, all three used          |
| C6       | Pure deletion                                                                  | Confirm that there are no references; no equivalence criterion required |

The criteria have three levels:

1. The IR static verifier (`verify`, `verify_loose`, and `verify_ssa` in `src/middle/ir/verify.rs`):
   dominance, single-definition points, `Phi` predecessor consistency, existence of jump targets,
   slot bounds, type consistency, and inner isolation.
2. Normalized IR snapshots (`src/middle/ir/tests/snapshots/`): strip `Span`, rename temporaries in
   order of appearance, relativize global slots, and sort predecessors; snapshots are checked into
   the repository, and diffs are manually reviewed when updating them.
3. End-to-end corpus differencing: compare diagnostic lists, exit codes, standard output, and
   standard error item by item.

Semantic corrections do not follow the equivalence criteria; instead, they follow the routing under
[07 §Routing Criteria for Semantic Corrections](../../dev/architecture/07-equivalence-oracle.md):
A/B/C changes that can identify an RFC/SPEC section and provide a minimal counterexample may be
fixed along with the change; D/E/F changes must first receive user adjudication.

## Glossary

| Term                            | Definition                                                                                               |
| ------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Stage (Stage)                   | An exhaustively enumerable step in a compilation; the set is an enum and cannot be registered at runtime |
| Orchestration Layer (L1)        | The layer that determines which stages to run, how many times to run them, and how failures propagate    |
| Obligation (Obligation)         | A contract item produced by a stage that must be consumed downstream or the compilation fails            |
| Obligation Ledger (Obligations) | A container for all obligations, settled uniformly at the end of the stage table                         |
| Equivalence Oracle              | An executable check that proves behavior has not changed, graded according to C1–C6                      |
| Separation of Responsibilities  | Each module handles only one category of responsibility; there are no line-count or size gates           |

## Related Documents

| Document                                                                          | Layer       | Topic                                                                                                 |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------- |
| [01-routing.md](../../dev/architecture/01-routing.md)                             | Cross-layer | Feature routing table, dependency direction rules, directory responsibilities, and naming conventions |
| [02-stage-contract.md](../../dev/architecture/02-stage-contract.md)               | L1          | Stage contracts, obligation ledger, Driver, and ProgramKind                                           |
| [03-type-unification.md](../../dev/architecture/03-type-unification.md)           | L2/L3       | Unification of type representations and type-table enforcement gates                                  |
| [04-ssa.md](../../dev/architecture/04-ssa.md)                                     | L3          | SSA discipline and validation criteria for intermediate representations                               |
| [05-frontend-paradigm.md](../../dev/architecture/05-frontend-paradigm.md)         | L2          | Lexical convergence and declarative priority tables                                                   |
| [06-cleanup-inventory.md](../../dev/architecture/06-cleanup-inventory.md)         | Global      | Cleanup of dead code and vestigial design                                                             |
| [07-equivalence-oracle.md](../../dev/architecture/07-equivalence-oracle.md)       | Cross-layer | Equivalence criteria and regression gates                                                             |
| [08-maintenance-mechanism.md](../../dev/architecture/08-maintenance-mechanism.md) | Cross-layer | Repository maintenance mechanisms and decision procedures                                             |

## References

- [RFC-010 Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011 Generic Type System](011-generic-type-system.md)
- [RFC-013 Error Code Specification](013-error-code-specification.md)
- [RFC-027 Compile-Time Evaluation and Types](027-compile-time-evaluation-types.md)
- [RFC-029 Module Semantics](029-module-semantics.md)
- [RFC-030 Assertion Mechanism](030-assert-mechanism.md)
- [RFC-036 Testing Framework](036-test-framework.md)

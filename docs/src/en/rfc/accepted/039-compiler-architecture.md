---
title: 'RFC-039: Compiler Architecture'
status: 'accepted'
author: 'ChenXu233'
created: '2026-10-03'
updated: '2026-12-04'
accepted: '2026-10-05'
issue: '#430'
---

# RFC-039: Compiler Architecture

## Abstract

The YaoXiang compiler is organized into four layers: orchestration (L1), frontend (L2), semantics
and intermediate representation (L3), and execution (L4). Dependencies flow in one direction between
layers; a single `Driver` determines which stages a compilation runs, and the set of stages is
exhaustively enumerable; cross-stage obligation fields must be consumed downstream, otherwise the
compilation is rejected with `W1090` (error severity); equivalence evidence for changes is
classified according to C1–C6, while semantic corrections are routed according to the criteria
in 07. This RFC defines these contracts; see `01`–`08` under `docs/src/dev/architecture/` for
details of each layer.

## Four-Layer Model

| Layer               | Directory                                                                              | Responsibilities                                                                                                                               |
| ------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| L1 Orchestration    | `src/driver/`                                                                          | Determines which stages run, how many times they run, and how failures propagate; aggregates cross-stage diagnostics and determines exit codes |
| L2 Frontend         | `src/frontend/core/lexer/`, `src/frontend/core/parser/`, `src/frontend/module/`        | Lexing, parsing, module discovery and registration; produces ASTs                                                                              |
| L3 Semantics and IR | `src/frontend/core/sema/`, `src/middle/ir/`, `src/middle/lower/`, `src/middle/passes/` | Type checking, static analysis, monomorphization, AST → ModuleIR, IR-level validation                                                          |
| L4 Execution        | `src/middle/bytecode/`, `src/middle/passes/codegen/`, `src/backends/`, `src/std/`      | Bytecode format and generation, interpreter, runtime, standard library                                                                         |
| Shared Data Domain  | `src/ast/`                                                                             | The canonical AST and type representation; constructed by L2 and consumed by L3                                                                |
| Peripheral Tools    | `src/formatter/`, `src/lsp/`, `src/repl/`, `src/package/`, `src/util/`                 | Consume only the `pub` APIs of L1–L4 and do not participate in compilation stages                                                              |

Rules between layers:

- Dependencies flow only downward. L2 does not `use` `sema`, `middle`, or `backends`; L3 does not
  `use` `lexer` or `parser`; L4 does not reference L1 or L2 in the reverse direction.
- The number of `include!` invocations is 0.
- Opcode constants are defined only in `src/middle/bytecode/opcode.rs`; `backends/` only consumes
  the opcode table and does not define it.
- Peripheral tools do not touch `pub(crate)`; the number of cross-layer `pub(crate)` leaks may only
  decrease.
- These rules are checked by `scripts/ci/check-boundary.py`, `check-concepts.py`, and
  `check-fanout.py`.

## Stage Contract

Compilation stages form an exhaustively enumerable set, not a runtime-registered list. Adding a
stage requires adding a `Stage` variant; the exhaustive `match` in `Driver::dispatch` enforces
handling it at compile time.

`src/driver/stage.rs` defines 12 stages, arranged in `Stage::ALL` in topological order according to
their data dependencies:

`VendorConsistency`, `Discovery`, `Parsing`, `Registry`, `RoleClassification`, `Typecheck`,
`DeadCodeAnalysis`, `ProofExecution`, `GlobalSlotAlloc`, `IrGeneration`, `Linking`,
`Monomorphization`.

The scope of each stage is declared by `StageScope`: `PerModule` (executed once per compilation
unit) or `Project` (executed once per project). Project-level stages are structurally guaranteed by
`dispatch` to run only once.

`src/driver/program.rs` describes a compilation as a `Program`:

- `ProgramKind` has six variants: `SingleFile`, `MultiFile`, `Check`, `Lsp`, `Embedded`,
  `WasmPlayground`.
- A stage table may only use predefined combinations from `ProgramKind::stages()`; callers cannot
  pass arbitrary arrays.
- `Aggregation` determines diagnostic aggregation: `FailFast` is used for compilation paths, while
  `CollectAll` is used for `check` and LSP.

`Driver` is the only place where `Program` is interpreted; cross-stage diagnostic aggregation and
exit-code determination are handled in `src/driver/diagnostics.rs`.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories: cross-stage obligation fields and
non-obligation fields that do not constitute cross-stage contracts. The union of the two categories
must equal all fields of the struct; `scripts/ci/check-obligations.py` performs bidirectional
reconciliation, and adding or removing a field requires registering it at the same time.

Obligations are delivered at the producer (`deliver`) and read at the consumer; `Driver::run` calls
`assert_drained` once at the end of the stage table to settle them. The following cases pass:

- The set of obligations is empty.
- The consumer stage is not in the stage table for this `ProgramKind`.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation has been delivered, and the consumption ledger contains no unconsumed keys.

All other cases emit `W1090` at `Severity::Error`. The code remains in the W family: a single fact
is never assigned two codes, and severity is explicitly specified at the settlement point.

`ReleasePlan` and `overload_resolutions` also carry a consumption ledger (`ConsumptionLedger`):
entries are keyed by `PlanId`, and retrieving an entry records it as consumed; any unconsumed keys
remaining after a compilation run produce `W1090`. The audit surface `DriverOutcome.obligations`
provides settlement details on every run.

## Equivalence Criteria

Changes are classified by equivalence strength; not every change is required to use the same
criterion:

| Class | Change                                                                         | Criterion                                                              |
| ----- | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| C1    | Pure relocation (splitting files, changing directories, extracting submodules) | Zero diff in normalized IR snapshots                                   |
| C2    | Orchestration changes (staging, unified `Driver`)                              | Same diagnostic set at each entry point + same corpus behavior         |
| C3    | Type representation convergence                                                | Same diagnostic codes and messages (order may be normalized)           |
| C4    | IR shape changes (conversion to SSA)                                           | Behavioral equivalence + IR structural invariants                      |
| C5    | Frontend paradigm changes                                                      | AST snapshot + diagnostic code/span + behavior; all three are required |
| C6    | Pure deletion                                                                  | Confirm that there are no references; no equivalence criterion         |

The criteria have three layers:

1. IR static verifier (`verify`, `verify_loose`, and `verify_ssa` in `src/middle/ir/verify.rs`):
   dominance, single-definition points, consistent `Phi` predecessors, valid jump targets, slot
   bounds, type consistency, and inner isolation.
2. Normalized IR snapshots (`src/middle/ir/tests/snapshots/`): remove `Span`, rename temporaries in
   order of appearance, relativize global slots, and sort predecessors; snapshots are committed to
   the repository, and diffs are manually reviewed when updating them.
3. End-to-end corpus differencing: compare diagnostic lists, exit codes, standard output, and
   standard error item by item.

Semantic corrections do not follow the equivalence criteria. Instead, they follow the routing rules
in [03 §Semantic Correction Routing](../../dev/architecture/03-ir-and-criteria.md): A/B/C-class
changes that identify an RFC/SPEC section and provide a minimal counterexample may be fixed together
with the change; D/E/F classes must first be adjudicated by the user.

## Glossary

| Term                           | Definition                                                                                                          |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Stage                          | An exhaustively enumerable step within a compilation; the set is an enumeration and cannot be registered at runtime |
| Orchestration Layer (L1)       | The layer that determines which stages run, how many times they run, and how failures propagate                     |
| Obligation                     | A contract item produced by one stage that must be consumed downstream or compilation fails                         |
| Obligations Ledger             | A container for all obligations, settled centrally at the end of the stage table                                    |
| Equivalence Oracle             | An executable check that proves behavior is unchanged, classified according to C1–C6                                |
| Separation of Responsibilities | Each module handles only one category of responsibility; no line-count or size gate is imposed                      |

## Associated Documents

| Document                                                              | Layer          | Topic                                                                                                     |
| --------------------------------------------------------------------- | -------------- | --------------------------------------------------------------------------------------------------------- |
| [01-architecture.md](../../dev/architecture/01-architecture.md)       | Cross-layer/L1 | Layering and dependencies, directory responsibilities, feature routing, stages and the obligations ledger |
| [02-frontend.md](../../dev/architecture/02-frontend.md)               | L2             | Lexing, parsing, type representation, type identity, and type-table gates                                 |
| [03-ir-and-criteria.md](../../dev/architecture/03-ir-and-criteria.md) | L3/Cross-layer | IR/SSA, lowering, bytecode, and equivalence criteria C1–C6                                                |

## References

- [RFC-010 Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011 Generic Type System](011-generic-type-system.md)
- [RFC-013 Error Code Specification](013-error-code-specification.md)
- [RFC-027 Compile-Time Evaluation and Types](027-compile-time-evaluation-types.md)
- [RFC-029 Module Semantics](029-module-semantics.md)
- [RFC-030 Assertion Mechanism](030-assert-mechanism.md)
- [RFC-036 Testing Framework](036-test-framework.md)

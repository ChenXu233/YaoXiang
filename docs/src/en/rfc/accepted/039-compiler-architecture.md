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
unidirectional; the sole `Driver` determines which stages run in a compilation, and the set of
stages is exhaustively enumerable; obligation fields produced across stages must be consumed
downstream, otherwise the compilation is rejected with `W1090` (at error severity); equivalence
evidence for changes is classified from C1–C6, and semantic corrections are routed according to the
criteria in 07. This RFC defines these contracts; the detailed breakdown of each layer is documented
in `docs/src/dev/architecture/` under `01`–`08`.

## Four-Layer Model

| Layer               | Directory                                                                              | Responsibilities                                                                                                                    |
| ------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| L1 Orchestration    | `src/driver/`                                                                          | Determines which stages run, how many times they run, and how failures propagate; cross-stage diagnostic aggregation and exit codes |
| L2 Frontend         | `src/frontend/core/lexer/`, `src/frontend/core/parser/`, `src/frontend/module/`        | Lexing, parsing, module discovery and registration; produces the AST                                                                |
| L3 Semantics and IR | `src/frontend/core/sema/`, `src/middle/ir/`, `src/middle/lower/`, `src/middle/passes/` | Type checking, static analysis, monomorphization, AST → ModuleIR, IR-level validation                                               |
| L4 Execution        | `src/middle/bytecode/`, `src/middle/passes/codegen/`, `src/backends/`, `src/std/`      | Bytecode format and generation, interpreter, runtime, standard library                                                              |
| Shared Data Domain  | `src/ast/`                                                                             | The sole AST and type representation; constructed by L2 and consumed by L3                                                          |
| Peripheral Tooling  | `src/formatter/`, `src/lsp/`, `src/repl/`, `src/package/`, `src/util/`                 | Consumes only the `pub` APIs of L1–L4 and does not participate in compilation stages                                                |

Rules between layers:

- Dependencies point only downward. L2 does not `use` `sema`, `middle`, or `backends`; L3 does not
  `use` `lexer` or `parser`; L4 does not refer back to L1 or L2.
- The number of `include!` invocations is 0.
- Opcode constants are defined only in `src/middle/bytecode/opcode.rs`; `backends/` only consumes
  the opcode vocabulary and does not define it.
- Peripheral tooling does not access `pub(crate)`; the number of cross-layer `pub(crate)` leaks may
  only decrease.
- The above rules are checked by `scripts/ci/check-boundary.py`, `check-concepts.py`, and
  `check-fanout.py`.

## Stage Contract

Compilation stages are an exhaustively enumerable set, not a list registered at runtime. Adding a
stage requires adding a `Stage` variant; the exhaustive `match` in `Driver::dispatch` enforces
handling at compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order according
to data dependencies:

`VendorConsistency`, `Discovery`, `Parsing`, `Registry`, `RoleClassification`, `Typecheck`,
`DeadCodeAnalysis`, `ProofExecution`, `GlobalSlotAlloc`, `IrGeneration`, `Linking`,
`Monomorphization`.

Each stage's scope is declared by `StageScope`: `PerModule` (executed once per compilation unit) or
`Project` (executed once per project). Project-level stages are structurally guaranteed by
`dispatch` to run only once.

`src/driver/program.rs` describes a compilation as a `Program`:

- `ProgramKind` has six variants: `SingleFile`, `MultiFile`, `Check`, `Lsp`, `Embedded`, and
  `WasmPlayground`.
- The stage table may only use a predefined combination from `ProgramKind::stages()`; callers cannot
  pass arbitrary arrays.
- `Aggregation` determines diagnostic aggregation: `FailFast` for compilation paths, and
  `CollectAll` for `check` and LSP.

The `Driver` is the only place that interprets a `Program`; cross-stage diagnostic aggregation and
exit-code determination are handled in `src/driver/diagnostics.rs`.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories: cross-stage obligation fields, and
non-obligation fields that do not constitute cross-stage contracts. The union of the two categories
must equal all fields of the struct; `scripts/ci/check-obligations.py` performs a bidirectional
reconciliation, and adding or removing a field must update the registry accordingly.

Obligations are delivered at the producer (`deliver`) and read at the consumer; `Driver::run`
invokes `assert_drained` once at the end of the stage table. The following cases pass:

- The obligation set is empty.
- The consumer stage is not present in this `ProgramKind`'s stage table.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation has been delivered, and the consumption ledger contains no unconsumed keys.

All other cases emit `W1090` at `Severity::Error`. The code number remains in the W family: a single
fact must not be assigned two codes, and severity is explicitly specified at the settlement point.

`ReleasePlan` and `overload_resolutions` carry an additional consumption ledger
(`ConsumptionLedger`): entries are keyed by `PlanId`, and retrieving an entry records its
consumption; if unconsumed keys remain after a compilation run, `W1090` is emitted. The audit
surface `DriverOutcome.obligations` provides settlement details on every run.

## Equivalence Criteria

Changes are classified by equivalence strength; not every change is required to use the same
criterion:

| Category | Change                                                                         | Criterion                                                          |
| -------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| C1       | Pure relocation (splitting files, changing directories, extracting submodules) | Zero diff in normalized IR snapshots                               |
| C2       | Orchestration changes (stage decomposition, unified Driver)                    | Same diagnostic set at each entry point + same corpus behavior     |
| C3       | Convergence of type representations                                            | Same diagnostic codes and messages (order may be normalized)       |
| C4       | IR shape changes (SSA conversion)                                              | Behavioral equivalence + IR structural invariants                  |
| C5       | Frontend paradigm changes                                                      | AST snapshot + diagnostic code/span + behavior; all three required |
| C6       | Pure deletion                                                                  | Confirm no references; no equivalence criterion required           |

The criteria are organized into three layers:

1. IR static validator (`verify`, `verify_loose`, and `verify_ssa` in `src/middle/ir/verify.rs`):
   dominance, single definition points, consistent `Phi` predecessors, existing jump targets, slot
   bounds, type consistency, and inner isolation.
2. Normalized IR snapshots (`src/middle/ir/tests/snapshots/`): strip `Span`, rename temporaries in
   order of appearance, relativize global slots, and sort predecessors; snapshots are checked in,
   and diffs are manually reviewed when updating them.
3. End-to-end corpus differential testing: compare diagnostic lists, exit codes, standard output,
   and standard error item by item.

Semantic corrections do not follow the equivalence criteria; instead, they use the routing defined
in [07 §Routing Criteria for Semantic Corrections](../../dev/architecture/07-equivalence-oracle.md):
A/B/C cases that can cite an RFC/SPEC section number and provide a minimal counterexample may be
fixed alongside the change; D/E/F cases must first be adjudicated by the user.

## Glossary

| Term                     | Definition                                                                                               |
| ------------------------ | -------------------------------------------------------------------------------------------------------- |
| Stage                    | An exhaustively enumerable step in a compilation; the set is an enum and cannot be registered at runtime |
| Orchestration Layer (L1) | The layer that determines which stages run, how many times they run, and how failures propagate          |
| Obligation               | A contract item produced by one stage that must be consumed downstream or the compilation fails          |
| Obligations              | A container for all obligations, centrally settled at the end of the stage table                         |
| Equivalence Oracle       | An executable check that proves behavior is unchanged, classified from C1–C6                             |
| Separation of Concerns   | Each module has only one kind of responsibility; no line-count or size gate is imposed                   |

## Associated Documents

| Document                                                                    | Layer       | Topic                                                                                                  |
| --------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------ |
| [01-routing.md](../../dev/architecture/01-routing.md)                       | Cross-layer | Dependency direction, directory responsibilities, feature routing, and extension checklists            |
| [02-stage-contract.md](../../dev/architecture/02-stage-contract.md)         | L1          | Stage contracts, obligation ledger, Driver, and ProgramKind                                            |
| [03-type-unification.md](../../dev/architecture/03-type-unification.md)     | L2/L3       | Division of labor for type representations, conversion boundaries, type identity, and type-table gates |
| [04-ssa.md](../../dev/architecture/04-ssa.md)                               | L3          | IR structure, SSA invariants, validation, snapshots, and register allocation                           |
| [05-frontend-paradigm.md](../../dev/architecture/05-frontend-paradigm.md)   | L2          | Lexical structure, Pratt grammar, precedence tables, and error recovery                                |
| [07-equivalence-oracle.md](../../dev/architecture/07-equivalence-oracle.md) | Cross-layer | Equivalence criteria C1–C6, three-tier validation, and semantic-correction routing                     |

## References

- [RFC-010 Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011 Generics Type System](011-generic-type-system.md)
- [RFC-013 Error Code Specification](013-error-code-specification.md)
- [RFC-027 Compile-Time Evaluation and Types](027-compile-time-evaluation-types.md)
- [RFC-029 Module Semantics](029-module-semantics.md)
- [RFC-030 Assertion Mechanism](030-assert-mechanism.md)
- [RFC-036 Testing Framework](036-test-framework.md)

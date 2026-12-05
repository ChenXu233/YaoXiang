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

The YaoXiang compiler is organized into four layers: orchestration (L1), frontend (L2), semantics and
intermediate representation (L3), and execution (L4). Dependencies point downward only. The single
`Driver` determines which stages run in a compilation, and the set of stages is exhaustively
enumerable; obligation fields produced by a stage must be consumed downstream, otherwise the
compilation is rejected with `W1090` (error severity); equivalence evidence for changes is graded
C1–C6, and semantic corrections are triaged by the criteria in 07. This RFC defines these contracts;
each layer is expanded in `01`–`08` under `docs/src/dev/architecture/`.

## Four-Layer Model

| Layer                | Directory                                                                              | Responsibilities                                                                                                                          |
| -------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| L1 Orchestration     | `src/driver/`                                                                          | Decides which stages run, how many times, and how failures propagate; aggregates cross-stage diagnostics and exit codes                     |
| L2 Frontend          | `src/frontend/core/lexer/`, `src/frontend/core/parser/`, `src/frontend/module/`        | Lexing, parsing, module discovery, and registration; produces the AST                                                                     |
| L3 Semantics and IR  | `src/frontend/core/sema/`, `src/middle/ir/`, `src/middle/lower/`, `src/middle/passes/` | Type checking, static analysis, monomorphization, AST → ModuleIR, and IR-level validation                                                 |
| L4 Execution         | `src/middle/bytecode/`, `src/middle/passes/codegen/`, `src/backends/`, `src/std/`      | Bytecode format and generation, interpreter, runtime, and standard library                                                                |
| Shared Data Domain   | `src/ast/`                                                                             | The single AST and type representation; constructed by L2 and consumed by L3                                                              |
| Peripheral Tooling   | `src/formatter/`, `src/lsp/`, `src/repl/`, `src/package/`, `src/util/`                 | Consumes only the `pub` APIs of L1–L4 and does not participate in compilation stages                                                      |

Layer rules:

- Dependencies point downward only. L2 does not `use` `sema`, `middle`, or `backends`; L3 does not
  `use` `lexer` or `parser`; L4 does not refer back to L1 or L2.
- The number of `include!` uses is zero.
- Opcode constants are defined only in `src/middle/bytecode/opcode.rs`; `backends/` only consumes the
  opcode table and does not define opcodes.
- Peripheral tooling does not access `pub(crate)`; the cross-layer `pub(crate)` leak count may only
  decrease.
- The rules above are checked by `scripts/ci/check-boundary.py`, `check-concepts.py`, and
  `check-fanout.py`.

## Stage Contracts

Compilation stages are an exhaustively enumerable set, not a list registered at runtime. A new stage
must add a `Stage` variant; the exhaustive `match` in `Driver::dispatch` enforces handling at
compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order of data
dependencies:

`VendorConsistency`, `Discovery`, `Parsing`, `Registry`, `RoleClassification`, `Typecheck`,
`DeadCodeAnalysis`, `ProofExecution`, `GlobalSlotAlloc`, `IrGeneration`, `Linking`,
`Monomorphization`.

The scope of each stage is declared by `StageScope`: `PerModule` (executed once per compilation unit)
or `Project` (executed once at project level). Project-level stages are structurally guaranteed to run
once by `dispatch`.

`src/driver/program.rs` describes a compilation as `Program`:

- `ProgramKind` has six variants: `SingleFile`, `MultiFile`, `Check`, `Lsp`, `Embedded`,
  `WasmPlayground`.
- A stage table can only take a predefined combination from `ProgramKind::stages()`; callers cannot
  pass arbitrary arrays.
- `Aggregation` decides diagnostic aggregation: `FailFast` for compilation paths, `CollectAll` for
  `check` and LSP.

`Driver` is the only place that interprets `Program`; cross-stage diagnostic aggregation and exit-code
decisions live in `src/driver/diagnostics.rs`.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two classes: cross-stage obligation fields, and
non-obligation fields that do not form a cross-stage contract. Their union must equal all fields of the
struct; `scripts/ci/check-obligations.py` reconciles both directions, so adding or removing a field
requires updating the registration in the same commit.

An obligation is delivered at its producer (`deliver`) and read at its consumer; `Driver::run` calls
`assert_drained` once at the end of the stage table. The following cases pass:

- The obligation set is empty.
- The consumer stage is not in the stage table of this `ProgramKind`.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation was delivered and the consumption ledger has no unconsumed keys.

All other cases produce `W1090`, emitted at `Severity::Error`. The code stays in the W family: one
fact does not get two codes, and the severity is stated explicitly at the settlement point.

`ReleasePlan` and `overload_resolutions` additionally carry a consumption ledger
(`ConsumptionLedger`): it is keyed by `PlanId`, and taking an entry records consumption; if unconsumed
keys remain after a compilation, `W1090` is produced. The audit surface `DriverOutcome.obligations`
reports the settlement details on every run.

## Equivalence Criteria

Changes are graded by equivalence strength; not every change needs the same criterion:

| Class | Change                                              | Criterion                                                        |
| ----- | --------------------------------------------------- | ---------------------------------------------------------------- |
| C1    | Pure move (split files, rename directories, extract) | Normalized IR snapshot has zero diff                             |
| C2    | Orchestration change (staging, unified Driver)      | Same diagnostic set per entry point + same corpus behavior       |
| C3    | Type representation convergence                     | Same diagnostic codes and messages (order may be normalized)     |
| C4    | IR shape change (SSA)                               | Behavior equivalence + IR structural invariants                  |
| C5    | Frontend paradigm change                            | AST snapshot + diagnostic code/span + behavior, all three        |
| C6    | Pure deletion                                       | Confirm no references; no equivalence criterion                  |

The criteria have three layers:

1. The IR static validator (`verify`, `verify_loose`, `verify_ssa` in
   `src/middle/ir/verify.rs`): dominance, single definition point, `Phi` predecessor consistency,
   jump-target existence, slot bounds, type consistency, and inner isolation.
2. Normalized IR snapshots (`src/middle/ir/tests/snapshots/`): strip `Span`, rename temporaries by
   occurrence order, relativize global slots, sort predecessors; snapshots are checked in, and updates
   are reviewed manually as diffs.
3. End-to-end corpus diff: compare diagnostics, exit codes, stdout, and stderr item by item.

Semantic corrections do not use the equivalence criteria; they are triaged by
[07 §Semantic-Correction Triage](../../dev/architecture/07-equivalence-oracle.md): A/B/C classes that
can point to an RFC/SPEC section and give a minimal counterexample may be fixed in the same change;
D/E/F classes require a user ruling first.

## Glossary

| Term                             | Definition                                                                 |
| -------------------------------- | -------------------------------------------------------------------------- |
| Stage                            | One exhaustively enumerable step in a compilation; the set is an enum, not runtime-registered |
| Orchestration layer (L1)         | The layer that decides which stages run, how many times, and how failures propagate |
| Obligation                       | A contract item produced by a stage that must be consumed downstream or compilation fails |
| Obligation ledger                | The container of all obligations, settled once at the end of the stage table |
| Equivalence Oracle               | Executable checks proving behavior is unchanged, graded C1–C6             |
| Separation of responsibilities   | One module carries one class of responsibility; no line-count or size gates |

## Companion Documents

| Document                                                                          | Layer | Topic                                                |
| --------------------------------------------------------------------------------- | ----- | ---------------------------------------------------- |
| [01-routing.md](../../dev/architecture/01-routing.md)                             | Cross | Feature routing, dependency direction, naming        |
| [02-stage-contract.md](../../dev/architecture/02-stage-contract.md)               | L1    | Stage contracts, obligation ledger, Driver/ProgramKind |
| [03-type-unification.md](../../dev/architecture/03-type-unification.md)           | L2/L3 | Type representation convergence and type-table gates |
| [04-ssa.md](../../dev/architecture/04-ssa.md)                                     | L3    | SSA discipline and validation criteria for the IR    |
| [05-frontend-paradigm.md](../../dev/architecture/05-frontend-paradigm.md)         | L2    | Lexer convergence and declarative precedence table   |
| [06-cleanup-inventory.md](../../dev/architecture/06-cleanup-inventory.md)         | All   | Dead-code and hollow-design cleanup                  |
| [07-equivalence-oracle.md](../../dev/architecture/07-equivalence-oracle.md)       | Cross | Equivalence criteria and regression gates            |
| [08-maintenance-mechanism.md](../../dev/architecture/08-maintenance-mechanism.md) | Cross | Repository maintenance and decision procedure        |

## References

- [RFC-010 Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011 Generic Type System](011-generic-type-system.md)
- [RFC-013 Error-Code Specification](013-error-code-specification.md)
- [RFC-027 Compile-Time Evaluation and Types](027-compile-time-evaluation-types.md)
- [RFC-029 Module Semantics](029-module-semantics.md)
- [RFC-030 Assertion Mechanism](030-assert-mechanism.md)
- [RFC-036 Test Framework](036-test-framework.md)

# Compiler Architecture · Supplementary Design Documents

> This directory contains the supplementary design documents for
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md), alongside
> `../check/` and `../formatter/`.
>
> **The review entry point is RFC-039 itself.** This directory expands the four-layer contract
> defined by the RFC—each document corresponds to one layer or one cross-cutting concern.

## Reading Order

| Order | Document                                                                  | What to read it to solve                                                                                                                       |
| ----- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | [RFC-039 Main Text](../../rfc/accepted/039-compiler-architecture.md)      | Four-layer model, stage contracts, criteria tiers, decision registry D1–D64                                                                    |
| 2     | [HOWTO.md](../HOWTO.md)                                                   | **Implementer's guide**: pre-work self-check checklist + "patch-style fix" determination (D3). The first document to open before changing code |
| 3     | [coding-rules.md](../coding-rules.md) + [08](08-maintenance-mechanism.md) | The authoritative rules (coding-rules, valid long term); 08 is the 2026-10 diagnostic record                                                   |
| 4     | [01-routing.md](01-routing.md)                                            | **Where to change when adding a feature**, dependency-direction rules, directory responsibilities (long-term reference)                        |
| 5     | [07-equivalence-oracle.md](07-equivalence-oracle.md)                      | What proves that each step has not broken anything                                                                                             |
| 6     | [02 ~ 05](02-stage-contract.md)                                           | The concrete design for each layer                                                                                                             |

## Document Inventory

| Document                                                   | Layer            | Topic                                                                                                                                                                                                                                      |
| ---------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [01-routing.md](01-routing.md)                             | Cross-layer      | Feature routing table A/B/C, dependency-direction rules, directory structure, current-state→target-state mapping, naming conventions, guidance for future extensions                                                                       |
| [02-stage-contract.md](02-stage-contract.md)               | L1 Orchestration | Compilation stage contract and obligations ledger: 11 stage inconsistencies, 8-step loophole evidence chain, 16 obligation fields, `Stage` enum, `Obligations` ledger, unified `Driver`, `ProgramKind` (including `WasmPlayground`)        |
| [03-type-unification.md](03-type-unification.md)           | L2/L3 Root Cause | Unification of type representation: item-by-item disposition of 26 `ast::Type` variants, 13 forward zero-construction variants, replacement of the handwritten synonym table with `NameKind`, generation-time type-table gates T1–T4       |
| [04-ssa.md](04-ssa.md)                                     | L3 IR            | SSA-ification of the intermediate representation: four categories of defects, SSA form definition, allocator evaluation, 38-item change checklist                                                                                          |
| [05-frontend-paradigm.md](05-frontend-paradigm.md)         | L2 Frontend      | Lexer convergence into a single implementation / unambiguous language surface + a single declarative precedence table, narrowing the change surface for operator changes, dead-rung handling, test reconstruction                          |
| [06-cleanup-inventory.md](06-cleanup-inventory.md)         | All Layers       | Dead code and paper-design cleanup: reachability analysis method, 1,081 orphaned lines across 23 files, 1,500+ lines of zero-call dead code, item-by-item disposition of paper designs                                                     |
| [07-equivalence-oracle.md](07-equivalence-oracle.md)       | Cross-layer      | Equivalence criteria: C1–C6 tiers, three criteria layers (IR validator / normalized snapshots / corpus differential testing), performance baseline, regression gates                                                                       |
| [08-maintenance-mechanism.md](08-maintenance-mechanism.md) | Cross-layer      | **Repository maintenance mechanism**: three prohibitions, D0–D4 decision procedure, machine-checkable rules checklist, code review checklist, references to external conventions (including a list of conventions that must not be copied) |

## Cross-Reference Conventions

- References within this document set: `[05-frontend-paradigm.md](05-frontend-paradigm.md)`
- References to the RFC main text: `[RFC-039](../../rfc/accepted/039-compiler-architecture.md)`
- References to other RFCs: `[RFC-013](../../rfc/accepted/013-error-code-specification.md)`

## About Numbering

These documents **are not RFCs**. They have no RFC numbers and do not participate in the status
tracking performed by `scripts/rfc/check_tracking.py`; they are constituent parts of RFC-039 and
live and die with the RFC. When RFC-039's status becomes `rejected` or `deprecated`, this directory
should be archived along with it.

`01-routing.md` is the sole exception: it records **facts about the current code** (which reverse
dependencies exist and which gates are missing), rather than the proposal content of RFC-039. Even
if RFC-039 is rejected, this routing table remains valid—it answers the question, "What needs to
change when adding a feature today?"

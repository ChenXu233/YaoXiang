# Compiler Architecture · Companion Design Documents

> This directory expands upon the four-layer contracts defined in
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). Each document
> covers **only specifications and code facts that are currently in effect**: it does not record the
> design process, implementation batches, historical defects, or deprecated approaches.

## Reading Order

| Order | Document                                                             | What It Addresses                                                                                          |
| ----- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| 1     | [RFC-039 Main Text](../../rfc/accepted/039-compiler-architecture.md) | Four-layer model, stage contracts, criteria tiers, glossary                                                |
| 2     | [HOWTO.md](../HOWTO.md)                                              | Implementer’s guide: pre-work checklist and patch decision criteria                                        |
| 3     | [coding-rules.md](../coding-rules.md)                                | Three prohibitions, D0–D4 decision procedure, red lines, and review checklist (rules proper)               |
| 4     | [01-routing.md](01-routing.md)                                       | Where to make changes for a feature: dependency directions, directory responsibilities, feature routing    |
| 5     | [07-equivalence-oracle.md](07-equivalence-oracle.md)                 | What proves that a change has not broken anything: C1–C6, three criteria tiers, semantic-correction triage |
| 6     | [02](02-stage-contract.md)–[05](05-frontend-paradigm.md)             | Structure, data flow, and invariants for each layer                                                        |

## Document List

| Document                                             | Layer            | Topic                                                                                                      |
| ---------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------- |
| [01-routing.md](01-routing.md)                       | Cross-layer      | Dependency directions, directory responsibilities, feature routing table, extension checklist              |
| [02-stage-contract.md](02-stage-contract.md)         | L1 orchestration | Stage set and order, Program/Driver, obligation ledger and settlement, diagnostic aggregation              |
| [03-type-unification.md](03-type-unification.md)     | L2/L3            | Division of labor between AST types and `MonoType`, conversion boundaries, type identity, type-table gates |
| [04-ssa.md](04-ssa.md)                               | L3 IR            | IR structure, SSA invariants, validators, snapshots, register allocation, `.42` format                     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md)   | L2 frontend      | Lexical structures, Pratt grammar, declarative precedence table, error recovery                            |
| [07-equivalence-oracle.md](07-equivalence-oracle.md) | Cross-layer      | Equivalence criteria C1–C6, three-tier verification, semantic-correction triage, regression gates          |

## Cross-Reference Conventions

- References within this document set: `[05-frontend-paradigm.md](05-frontend-paradigm.md)`
- References to the RFC main text: `[RFC-039](../../rfc/accepted/039-compiler-architecture.md)`
- References to other RFCs: `[RFC-013](../../rfc/accepted/013-error-code-specification.md)`

These documents are not RFCs and do not participate in status tracking through
`scripts/rfc/check_tracking.py`; they are constituent parts of RFC-039.

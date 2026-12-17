---
title: 'Development Documentation'
description:
  'Contributor and maintainer hub: changing code, changing documentation, architecture
  documentation, tool design specifications, and process standards'
---

# Development Documentation

For contributors and maintainers. All changes start from the same handbook; follow the rules for the
relevant type of change.

## Before You Start (Required Reading)

| What you want to do  | Entry point (unified self-check) | Rules                                |
| -------------------- | -------------------------------- | ------------------------------------ |
| Change code          | [HOWTO.md](./HOWTO.md) § 1       | [coding-rules.md](./coding-rules.md) |
| Change documentation | [HOWTO.md](./HOWTO.md) § 2       | [docs-rules.md](./docs-rules.md)     |

Not sure which category applies? Read Step 0 of HOWTO first; it will determine the category for you.

## Compiler Architecture

[architecture/](./architecture/) Collects supplementary design documents for the RFC-039
refactoring: 01 Feature Routing, 02 Phase Contracts, 03 Type Representation, 04 SSA, 05 Frontend
Paradigms, 06 Cleanup Checklist, 07 Equivalence Criteria, and 08 Maintenance Mechanisms.

- [design/verification.md](./design/verification.md): Design and implementation outline for the
  verification core (Π/Σ, path-sensitive Hoare, certificate kernel, and program equivalence).
- [design/numeric-widths.md](./design/numeric-widths.md): Coordinated design for numeric widths,
  conversions, T2+ overflow, and refinement types in the standard library.
- [Standard Library Sharing and Structured Concurrency Refactoring Plan](./design/shared-ownership-and-structured-concurrency.md):
  Migration DAG, acceptance criteria, and net reduction metrics for #640.

## Performance and Benchmarks

- [Performance Trends](./perf/index.md): Overnight trends for nightly benchmarks, with data from
  `benches/history/*.jsonl`

- [LLVM AOT Backend Integration Execution Plan](./design/llvm-aot-execution.md): Integration points,
  shared IR prerequisites, and implementation dashboard

## Tool Design Specifications

- [design/check/](./design/check/): Design specifications for yx check static analysis (zero false
  positives principle, cross-file analysis, incremental checking)
- [design/formatter/](./design/formatter/): Behavioral specifications for the yx format formatting
  tool

> For user-facing command usage, see the reference directory:
> [check](../reference/check-command.md), [format](../reference/format-command.md), and
> [test](../reference/test-command.md).

## Processes and Standards

- [Contributing Guide](./contributing.md): How to participate in development
- [Commit Convention](./commit-convention.md): Git commit message format
- [Branch Maintenance Guide](./branch-maintenance-guide.md): Branch management strategy
- [Release Process](./release.md): Version releases and artifact distribution
- [Test Specification](./test-specification.md): Test layering, corpus organization, and quality
  gates

## What Does Not Belong Here

- Proposals and final decisions on language features → [rfc/](../rfc/)
- Language philosophy and manifesto → [explanation/](../explanation/)
- User-facing command documentation → [reference/](../reference/)

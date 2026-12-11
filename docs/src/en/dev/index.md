---
title: 'Development Documentation'
description:
  'Entry point for contributors and maintainers: code changes, documentation changes, architecture
  documentation, tool design specifications, and process standards'
---

# Development Documentation

For contributors and maintainers. All changes enter through this manual, with each change type
governed by its own set of rules.

## Before You Start (Required Reading)

| What you want to do  | Entry point (unified self-check) | Rules                                |
| -------------------- | -------------------------------- | ------------------------------------ |
| Change code          | [HOWTO.md](./HOWTO.md) §1        | [coding-rules.md](./coding-rules.md) |
| Change documentation | [HOWTO.md](./HOWTO.md) §2        | [docs-rules.md](./docs-rules.md)     |

Not sure which category applies? Read Step 0 of HOWTO first; it will help you determine the correct
category.

## Compiler Architecture

[architecture/](./architecture/) Contains the companion design documents for the RFC-039
refactoring: 01 Feature Routing, 02 Stage Contracts, 03 Type Representation, 04 SSA, 05 Frontend
Paradigms, 06 Cleanup Checklist, 07 Equivalence Criteria, and 08 Maintenance Mechanisms.

- [design/verification.md](./design/verification.md): Design and implementation outline for the
  verification core (Π/Σ, path-sensitive Hoare logic, certificate kernel, and program equivalence).
- [design/numeric-widths.md](./design/numeric-widths.md): Coordinated design for numeric widths,
  conversions, T2+ overflow, and refined standard library types.

## Performance and Benchmarks

- [Performance Trends](./perf/index.md): Cross-night trends for nightly benchmarks, with data from
  `benches/history/*.jsonl`

- [LLVM AOT Backend Integration Execution Plan](./design/llvm-aot-execution.md): Integration points,
  shared IR prerequisites, and construction dashboard

## Tool Design Specifications

- [design/check/](./design/check/): Design specifications for `yx check` static analysis
  (zero-false-positive principle, cross-file analysis, incremental checking)
- [design/formatter/](./design/formatter/): Behavioral specifications for the `yx format` formatting
  tool

> User-facing command usage is available in the reference directory:
> [check](../reference/check-command.md), [format](../reference/format-command.md),
> [test](../reference/test-command.md).

## Processes and Standards

- [Contributing Guide](./contributing.md): How to participate in development
- [Commit Convention](./commit-convention.md): Git commit message format
- [Branch Maintenance Guide](./branch-maintenance-guide.md): Branch management strategy
- [Release Process](./release.md): Version releases and artifact distribution
- [Test Specification](./test-specification.md): Test layering, corpus organization, and gating

## What Does Not Belong Here

- Proposals and final decisions on language features → [rfc/](../rfc/)
- Language philosophy and manifesto → [explanation/](../explanation/)
- User documentation for commands → [reference/](../reference/)

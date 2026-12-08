---
title: 'Developer Documentation'
description:
  'Entry point for contributors and maintainers: code changes, documentation changes, architecture
  documentation, tool design specifications, and process standards'
---

# Developer Documentation

For contributors and maintainers. All changes begin with the same handbook, and each type of change
follows its own set of rules.

## Before You Start (Required Reading)

| What you want to do  | Entry point (unified self-check) | The rules                            |
| -------------------- | -------------------------------- | ------------------------------------ |
| Change code          | [HOWTO.md](./HOWTO.md) § 1       | [coding-rules.md](./coding-rules.md) |
| Change documentation | [HOWTO.md](./HOWTO.md) § 2       | [docs-rules.md](./docs-rules.md)     |

Not sure which category your change falls into? Read Step 0 of HOWTO first; it will determine the
category for you.

## Compiler Architecture

[architecture/](./architecture/) Contains the companion design documents for the RFC-039
refactoring: 01 Feature Routing, 02 Phase Contracts, 03 Type Representation, 04 SSA, 05 Frontend
Paradigms, 06 Cleanup Checklist, 07 Equivalence Criteria, 08 Maintenance Mechanisms.

- [design/verification.md](./design/verification.md): Design and implementation outline for the
  verification core (Π/Σ, path-sensitive Hoare, certificate kernel, program equivalence).

## Performance and Benchmarks

- [Performance Trends](./perf/index.md): Cross-night trends for nightly benchmarks, with data from
  `benches/history/*.jsonl`

- [LLVM AOT Backend Integration Execution Plan](./design/llvm-aot-execution.md): Integration points,
  shared IR prerequisites, and implementation dashboard

## Tool Design Specifications

- [design/check/](./design/check/): Design specifications for yx check static analysis
  (zero-false-positive principle, cross-file analysis, incremental checking)
- [design/formatter/](./design/formatter/): Behavioral specifications for the yx format formatter

> User-facing command usage is covered in the reference directory:
> [check](../reference/check-command.md), [format](../reference/format-command.md),
> [test](../reference/test-command.md).

## Processes and Standards

- [Contribution Guide](./contributing.md): How to participate in development
- [Commit Convention](./commit-convention.md): Git commit message format
- [Branch Maintenance Guide](./branch-maintenance-guide.md): Branch management strategy
- [Release Process](./release.md): Version releases and artifact distribution
- [Test Specification](./test-specification.md): Test layering, corpus organization, and quality
  gates

## What Does Not Belong Here

- Language feature proposals and decisions → [rfc/](../rfc/)
- Language philosophy and manifesto → [explanation/](../explanation/)
- User documentation for commands → [reference/](../reference/)

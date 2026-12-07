---
title: 'RFC Index'
---

# YaoXiang RFC (Request for Comments) Index

> RFC (Request for Comments) is the official submission format for YaoXiang language feature design
> proposals.

## Contents

- [Template](#template)
- [Draft RFCs](#draft-rfcs)
- [RFCs Under Review](#rfcs-under-review)
- [Accepted RFCs](#accepted-rfcs)
- [Deprecated RFCs](#deprecated-rfcs)
- [Rejected RFCs](#rejected-rfcs)
- [Documentation Revision Rules](#documentation-revision-rules)

---

## Template

| File                                                                 | Description                                      |
| -------------------------------------------------------------------- | ------------------------------------------------ |
| [RFC_TEMPLATE.md](RFC_TEMPLATE.md)                                   | Standard RFC template                            |
| [EXAMPLE_full_feature_proposal.md](EXAMPLE_full_feature_proposal.md) | Complete example (pattern matching enhancements) |

---

## Draft RFCs

| Number   | Title                                                                                                                                                    | Author | Created    | Status |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ | ---------- | ------ |
| RFC-002  | [RFC-002: Resource-Type IO Implementation Layer Based on libuv](draft/002-cross-platform-io-libuv.md)                                                    | 晨煦   | 2026-01-05 | Draft  |
| RFC-028  | [RFC-028: JIT Compiler — Multi-Level Execution Engine Inside the VM](draft/028-jit-compiler.md)                                                          | 晨煦   | 2026-06-11 | Draft  |
| RFC-031  | [RFC-031: Optimization Levels and Pass Manager](draft/031-optimization-levels.md)                                                                        | 晨煦   | 2026-06-16 | Draft  |
| RFC-033  | [RFC-033: `^^` Reflection Operator](draft/033-reflection-operator.md)                                                                                    | 晨煦   | 2026-06-16 | Draft  |
| RFC-034  | [RFC-034: Unified Debugging Toolchain](draft/034-debug-toolchain.md)                                                                                     | 晨煦   | 2026-07-06 | Draft  |
| RFC-035  | [RFC-035: MCP Server Support (AI Agent Integration)](draft/035-mcp-server.md)                                                                            | 晨煦   | 2026-07-11 | Draft  |
| RFC-029a | [RFC-029a: Module Cache and Incremental Recompilation](draft/029a-module-cache-incremental.md)                                                           | 晨煦   | 2026-09-07 | Draft  |
| RFC-027b | [RFC-027b: Certificate and Logical Signature Interchange Format and Kernel::check Verification Surface](draft/027b-certificate-exchange-kernel-check.md) | 晨煦   | 2026-11-30 | Draft  |

---

## RFCs Under Review

| Number  | Title                                                                                                                            | Author | Created    | Status       |
| ------- | -------------------------------------------------------------------------------------------------------------------------------- | ------ | ---------- | ------------ |
| RFC-032 | [RFC-032: Unified spawn Expression Modifier — Eliminating the Special Case of spawn for](review/032-spawn-unified-expression.md) | 晨煦   | 2026-06-16 | Under Review |

---

## Accepted RFCs

| Number     | Title                                                                                                                                | Author    | Created    | Status       |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------ | --------- | ---------- | ------------ |
| RFC-004    | [RFC-004: Multi-Position Joint Binding Design for Curried Methods](accepted/004-curry-multi-position-binding.md)                     | 晨煦      | 2025-01-05 | Accepted     |
| RFC-006    | [RFC-006: Documentation Site Construction](accepted/006-documentation-site-optimization.md)                                          | 晨煦      | 2025-01-05 | Accepted     |
| RFC-007    | [RFC-007: Unified Function Definition Syntax Proposal](accepted/007-function-syntax-unification.md)                                  | 沫郁酱    | 2025-01-05 | Accepted     |
| RFC-008    | [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](accepted/008-runtime-concurrency-model.md)                      | 晨煦      | 2025-01-05 | Accepted     |
| RFC-009    | [RFC-009: Ownership Model Design](accepted/009-ownership-model.md)                                                                   | 晨煦      | 2025-01-08 | Accepted     |
| ↳ RFC-009a | [RFC-009a: Token Lifetime Analysis — Hoare Proof Pipeline](accepted/009a-borrow-proof-pipeline.md)                                   | 晨煦      | 2026-06-13 | Accepted     |
| RFC-010    | [RFC-010: Unified Type Syntax - name: type = value Model](accepted/010-unified-type-syntax.md)                                       | 晨煦      | 2026-02-14 | Accepted     |
| ↳ RFC-010a | [RFC-010a: Tail Expression Evaluation and return Semantics](accepted/010a-tail-expression-and-return.md)                             | 晨煦      | 2026-09-15 | Accepted     |
| RFC-011    | [RFC-011: Generics System Design - Zero-Cost Abstractions and Macro Alternatives](accepted/011-generic-type-system.md)               | 晨煦      | 2026-02-14 | Accepted     |
| ↳ RFC-011a | [RFC-011a: Interface Implementation and Dynamic Dispatch](accepted/011a-interface-implementation.md)                                 | 晨煦      | 2026-06-14 | Accepted     |
| ↳ RFC-011b | [RFC-011b: Operator Overloading and Interface-Driven Operators](accepted/011b-operator-overloading.md)                               | 晨煦      | 2026-09-15 | Accepted     |
| RFC-012    | [RFC 012: F-String Template Strings](accepted/012-f-string-template-strings.md)                                                      | Chen Xu   | 2025-01-27 | Accepted     |
| RFC-013    | [RFC 013: Error Code Specification](accepted/013-error-code-specification.md)                                                        | 晨煦      | 2026-02-02 | Accepted     |
| RFC-014    | [RFC-014: Package Management System Design](accepted/014-package-manager.md)                                                         | 晨煦      | 2026-02-12 | Accepted     |
| ↳ RFC-014a | [RFC-014a: Registry Protocol Specification](accepted/014a-registry-protocol.md)                                                      | 晨煦      | 2026-06-11 | Accepted     |
| ↳ RFC-014b | [RFC-014b: Build System and Binary Distribution](accepted/014b-build-system.md)                                                      | 晨煦      | 2026-06-11 | Accepted     |
| ↳ RFC-014c | [RFC-014c: Workspace Support](accepted/014c-workspace.md)                                                                            | 晨煦      | 2026-06-11 | Accepted     |
| RFC-015    | [RFC-015: YaoXiang Configuration System Design](accepted/015-configuration-system.md)                                                | 晨煦      | 2026-02-12 | Accepted     |
| RFC-017    | [RFC-017: Language Server Protocol (LSP) Support Design](accepted/017-lsp-support.md)                                                | 晨煦      | 2026-02-15 | Draft        |
| RFC-018    | [RFC-018: LLVM AOT Compiler Design](draft/018-llvm-aot-compiler.md)                                                                  | 晨煦      | 2026-02-15 | Draft        |
| RFC-024    | [RFC-024: Concurrency Runtime Semantics Based on spawn](accepted/024-concurrency-model.md)                                           | 晨煦      | 2026-06-05 | Accepted     |
| RFC-026    | [RFC-026: Core FFI Mechanism](accepted/026-ffi-core-mechanism.md)                                                                    | 晨煦      | 2026-07-03 | Accepted     |
| ↳ RFC-026a | [RFC-026a: Extensible FFI Mechanism System](review/026a-extensible-ffi-system.md)                                                    | 晨煦      | 2026-06-05 | Under Review |
| ↳ RFC-026b | [RFC-026b: yx-bindgen Toolchain](draft/026b-yx-bindgen.md)                                                                           | 晨煦      | 2026-06-05 | Draft        |
| RFC-027    | [RFC-027: Compile-Time Predicates and Unified Static Verification](accepted/027-compile-time-evaluation-types.md)                    | 晨煦      | 2026-06-07 | Accepted     |
| ↳ RFC-027a | [RFC-027a: Explicit Measure for Termination Checking](accepted/027a-termination-explicit-measure.md)                                 | 晨煦      | 2026-09-14 | Accepted     |
| RFC-029    | [RFC-029: Module Semantics System](accepted/029-module-semantics.md)                                                                 | 晨煦      | 2026-06-13 | Accepted     |
| RFC-030    | [RFC-030: assert Assertion Mechanism](accepted/030-assert-mechanism.md)                                                              | 晨煦      | 2026-06-15 | Accepted     |
| RFC-036    | [RFC-036: std.test Testing Framework and yaoxiang test Command](accepted/036-test-framework.md)                                      | 晨煦      | 2026-07-26 | Accepted     |
| RFC-037    | [RFC-037: Industrial Distribution Scheme — Compiler/Toolchain Packaging Based on cargo-dist](accepted/037-industrial-packaging.md)   | ChenXu233 | 2026-07-26 | Accepted     |
| RFC-038    | [RFC-038: Statement Termination and Newline Rules (Statement Termination & Newline Rules)](accepted/038-statement-termination.md)    | ChenXu233 | 2026-08-05 | Accepted     |
| RFC-010b   | [RFC-010b: Pattern Matching Completeness (Variant Decomposition and Exhaustiveness)](accepted/010b-pattern-matching-completeness.md) | 晨煦      | 2026-09-03 | Accepted     |
| RFC-029f   | [RFC-029f: Compilation Target Roles and Import Surface Semantics](accepted/029f-target-semantics.md)                                 | 晨煦      | 2026-09-12 | Accepted     |
| RFC-029g   | [RFC-029g: Removal of the pub Keyword and Automatic Binding](accepted/029g-remove-pub-and-auto-bind.md)                              | 晨煦      | 2026-10-02 | Accepted     |
| RFC-039    | [RFC-039: Compiler Architecture](accepted/039-compiler-architecture.md)                                                              | ChenXu233 | 2026-10-03 | Accepted     |

---

## Deprecated RFCs

| Number  | Title                                                                                                                                                  | Author | Created    | Status     |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------ | ---------- | ---------- |
| RFC-001 | [RFC-001: spawn Model and Error Handling System](deprecated/001-concurrent-model-error-handling.md)                                                    | 晨煦   | 2025-01-05 | Deprecated |
| RFC-019 | [RFC-019: Type-Level Homoiconicity (Typed Homoiconicity) - Syntax Is Type](deprecated/019-typed-homoiconicity.md)                                      | 晨煦   | 2026-02-20 | Deprecated |
| RFC-020 | [RFC-020: Dynamic Modules and FFI Integration](deprecated/020-dynamic-modules-ffi.md)                                                                  | 晨煦   | 2026-03-14 | Deprecated |
| RFC-021 | [RFC-021: Library-Driven FFI Extensions and Cross-Language Call Support](deprecated/021-library-driven-ffi-extension.md)                               | 晨煦   | 2026-03-14 | Deprecated |
| RFC-022 | [RFC 022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](deprecated/022-hoare-logic-static-verification.md) | 晨煦   | 2026-03-16 | Deprecated |
| RFC-023 | [RFC-023: Closure Capture Model](deprecated/023-closure-capture-model.md)                                                                              | 晨煦   | 2026-05-29 | Deprecated |

---

## Rejected RFCs

| Number  | Title                                                                                                   | Author | Created    | Status   |
| ------- | ------------------------------------------------------------------------------------------------------- | ------ | ---------- | -------- |
| RFC-003 | [RFC-003: Version Planning](rejected/003-version-planning.md)                                           | 晨煦   | 2025-01-05 | Rejected |
| RFC-005 | [RFC-005: Automated CVE Security Checking System](rejected/005-automated-cve-scanning.md)               | 晨煦   | 2025-01-05 | Rejected |
| RFC-016 | [RFC 016: Quantum-Native Support and Multi-Backend Integration](rejected/016-quantum-native-support.md) | 晨煦   | 2026-02-13 | Rejected |
| RFC-025 | [RFC-025: Extensible Primitive Type Mechanism](rejected/025-primitive-extension.md)                     | 晨煦   | 2026-06-05 | Rejected |

---

## RFC Lifecycle

```
草案 → 审核中 → 已接受 → 已废弃（被取代）
                  ↓
               已拒绝（不通过）
```

### Status Descriptions

| Status           | Location          | Description                                                             |
| ---------------- | ----------------- | ----------------------------------------------------------------------- |
| **Draft**        | `rfc/draft/`      | Author draft, awaiting submission for review                            |
| **Under Review** | `rfc/review/`     | Open community discussion and feedback                                  |
| **Accepted**     | `rfc/accepted/`   | Becomes an official design document and enters the implementation phase |
| **Deprecated**   | `rfc/deprecated/` | Previously accepted but superseded by a new design                      |
| **Rejected**     | `rfc/rejected/`   | An RFC document that was rejected                                       |

---

## Documentation Revision Rules

**RFC documents must contain only correct information.** When a design changes, directly revise the
original text so that it expresses the currently correct semantics; **do not retain incorrect
content and then add an "Erratum" block to correct it**.

Keeping the "original text + erratum" is the worst possible approach: readers only discover halfway
through that everything before it is obsolete, their previous reading effort has been wasted, and
they may easily mistake obsolete passages for references to current semantics. An erratum block may
appear prudent, but in practice it shifts the burden of cleanup onto readers.

### Correct Approach

| Situation                                                                                   | What to Do                                                                                                                                        |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| The implementation differs from the original text, or the original text has been overturned | Directly rewrite the paragraph with the correct content and delete the original wording                                                           |
| The example code no longer runs                                                             | Change it directly to a runnable form; do not retain the old example                                                                              |
| Readers need to know "what it used to be like"                                              | Only retain incorrect content when making a deliberate error comparison, and immediately annotate it with "This form is incorrect" and the reason |
| The evolution of a design needs to be traced                                                | Record it in Git commit messages or issues, not in the RFC body                                                                                   |

### Exceptions

The following incorrect information may be retained:

- **Deliberate comparative teaching**: explicitly marked as a correct-versus-incorrect comparison,
  with an explanation of "why it is wrong" immediately adjacent to the incorrect side
- **Deprecated RFCs** (`rfc/deprecated/`): retained as historical records, but should identify what
  superseded them

### Auxiliary Measures

- The `status` / `updated` fields at the top of an RFC reflect the latest revision time; there is no
  need to state "what changed in this revision" in the body
- Use ✅ / ❌ in a table to indicate implementation status, avoiding status narratives interspersed
  throughout the body
- Use `git log -- <file>` to view the complete revision history

---

---

## Submitting an RFC

1. Read [RFC_TEMPLATE.md](RFC_TEMPLATE.md) to understand the format requirements
2. Refer to [EXAMPLE_full_feature_proposal.md](EXAMPLE_full_feature_proposal.md) to learn how to
   write an RFC
3. Create a new file named `序号-描述性标题.md`
4. Place the file in the `docs/src/rfc/draft/` directory
5. Update this index file and add an entry for the new RFC
6. Submit a PR to begin the review process

---

## Contribution Guidelines

Please refer to `CONTRIBUTING.md` in the repository root and the site's
[Contribution Guidelines](/dev/contributing) to learn about the contribution process.

> Before submitting an RFC, first read the [Submission Conventions](/dev/commit-convention): the
> frontmatter in the RFC directory will be validated by `scripts/rfc/check_tracking.py`, and
> non-compliant fields will cause CI to fail.

---
title: 'Shared Ownership and Structured Concurrency Refactoring Plan for the Standard Library'
description:
  'Implementation work breakdown for Issue #640: moving shared ownership into the standard library,
  making spawn structured, retiring AOT/IR-specific machinery, and measuring compatibility and net
  reductions'
---

# Shared Ownership and Structured Concurrency Refactoring Plan for the Standard Library

> **Status**: The direction has been decided; implementation has not begun.  
> **Overall decision and evidence**:
> [Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640).  
> **Baseline revision**: `9469a257d7d68dffec7ab0e04bd30c05786238ba`.

This is an implementation plan for contributors. It defines only the work breakdown, dependencies,
acceptance criteria, and metrics. Language semantics remain the responsibility of the respective
existing RFCs through in-place revisions; this document is not a second source of authority for
ownership or concurrency.

## 1. Goals

This plan migrates shared ownership and task policies from language-specific mechanisms into
ordinary standard-library types while retaining intuitive syntax:

- Remove language-level `ref`, while retaining phase-one `&T`/`&mut T`;
- Confirm the sharing policy once at the type or construction site, after which Dup/Drop proceeds
  automatically according to the type;
- Have the standard library provide sharing, Weak, region, and cycle policies;
- Let type signatures directly carry resource, access, and cross-task capabilities;
- Retain sugar such as `spawn {}` and `spawn for`, backed by a unified task-scope and result
  protocol;
- Remove variable-name-based scheduling DAGs, automatic serialization by resource name, and
  language-specific RC channels;
- Have AOT consume generic type, proof, call, and Drop facts rather than reconstructing ownership
  semantics.

## 2. Non-Goals

This round does not include the following:

- Immediately converting `&T`/`&mut T` into ordinary library types;
- Requiring a complete Π/Σ kernel before permitting the first shared-library prototype;
- Removing the proof kernel, generic Drop, the borrow-liveness graph, or memory-safety tests;
- Substituting bare `Unsat`, `Unproven`, or automatic runtime checks for proofs;
- Conflating the internal RCs of String/Bytes, closure environments, and Vec/Dict with
  language-level ref as a single deletion item;
- Requiring users to rewrite `spawn for` as par_map. A library entry point may serve as a fallback
  target, but it does not replace the intuitive sugar;
- Promising that all sharing and cycles can be statically reclaimed at compile time;
- Using “30% net reduction” as a reason to remove correct mechanisms or tests.

## 3. Terminology and Authority Boundaries

- **Shared handle**: An ownership handle in the standard library with a public contract for copying,
  access, and destruction. `Shared` is only a working name.
- **Task scope**: A library protocol that ensures child tasks remain within the agreed scope and
  performs a join when closed. `TaskScope` is only a name for this protocol responsibility.
- **Task result**: A library type representing task readiness, reading, results, and errors.
  `Future` is only a name for this protocol responsibility.
- **Cross-task capability**: A generic type constraint that determines whether a value can cross a
  task boundary. Its formal name will be determined by the type-system work item.
- **Access path**: A compile-time fact used to distinguish variables, fields, and the origins of
  derived borrows.

The formal modules, type names, and function names for TaskScope, Future, and Shared are not
language-core decisions covered by this plan.

The order of semantic changes is fixed as follows:

1. RFC-009 and RFC-024;
2. RFC-009a, RFC-011, and RFC-027;
3. RFC-008, RFC-032, RFC-010, RFC-026, and RFC-018;
4. SPEC, development contracts, the standard-library reference, and user documentation;
5. Generators, the translation workflow, and tracking tables.

If any implementation document conflicts with an RFC, stop implementation and verify the authority
chain. Do not invent separate semantics in the backend.

## 4. Overall Work Breakdown

| Work Item | Contents                                                                 | Dependencies       | Exit Criteria                                                                                                               |
| --------- | ------------------------------------------------------------------------ | ------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| A0        | Decisions, documentation mapping, and metrics baseline                   | This plan and #640 | Scope, deletion/replacement/retention ledgers, and compatibility criteria are complete                                      |
| B0        | Independent safety fixes for ordinary Call, CallDyn, and owned dead defs | None               | Red criterion on the unfixed revision, green criterion on the current revision, and O0/O2-versus-VM comparison are complete |
| C1        | Generic types, Dup/Drop lowering, and trusted resource ABI               | A0                 | No special casing for concrete shared type names; proof failures fail closed; ABI has positive and negative cases           |
| C2        | Local Shared/Weak vertical slice                                         | C1                 | The complete type→IR→VM/AOT chain passes; unknown shapes are rejected                                                       |
| D1        | Generic capture facts, task scope, and result protocol                   | C1                 | The capture matrix, join, errors, and task capabilities all have positive and negative cases                                |
| E1        | Legacy corpus migration and removal of language-level ref                | C2, D1             | Migration coverage is complete; no legacy syntax or escaped_refs producers remain                                           |
| E2        | Removal of legacy RC/Weak IR, bytecode, and VM surfaces                  | E1                 | Bytecode version is bumped, old artifacts are rejected, and opcodes and obligation gates are reconciled                     |
| F1        | Retirement of implicit scheduling DAGs and resource-name serialization   | D1                 | Future/result dependencies have a single source; no language-specific ExecutionPlan or ResourceKey paths remain             |
| F2        | AOT support for generic library calls and structured tasks               | C2, D1, B0         | VM/O0/O2 are equivalent within the declared support set; unsupported shapes are rejected with a location                    |
| G0        | Closure of documentation, compatibility, and net reduction               | E2, F1, F2         | All work items are complete, with no outstanding work in the ledgers or documentation                                       |

B0 and A0 may proceed in parallel. The VM and AOT adaptations for C2 may be implemented separately,
but Shared must not be claimed to support both backends until C2 passes overall acceptance. D1 does
not need to wait for the AOT portion of C2.

## 5. A0: Decisions, Evidence, and Baseline

A0 establishes only the plan and reconciliation; it does not change language behavior.

### Inputs

- The adjudicated principles of #640;
- The baseline revision;
- Uncommitted changes in the current worktree that run in parallel with the type-system work;
- A complete reference inventory of RFCs, SPEC, implementation, tests, and generated artifacts.

### Deliverables

- A table of affected documentation;
- A table of user-visible breaking migrations;
- A table of producers and consumers for legacy mechanisms;
- Initial versions of the deletion, replacement, and retention ledgers;
- Independent measurement criteria for production code, tests, and documentation.

Documentation containing uncommitted changes must be merged against the current worktree. Checkout,
formatters, and generators must not be used to overwrite parallel work.

## 6. B0: Independent Memory-Safety Fixes

B0 addresses existing AOT ownership-consumption defects and does not undertake migration to the new
architecture.

### Paths That Must Be Investigated

- Ordinary direct Call with `dst=None`;
- Owned dead SSA results from ordinary direct Call;
- Equivalent paths in CallDyn;
- Owned dead defs outside Call;
- Combined paths where an input undergoes an FBIP transfer and the returned result is discarded.

### Acceptance Criteria

- Each defect must first be made red on the unfixed revision;
- A discarded result from an ordinary function or closure returning String/Vec must be released
  exactly once;
- O0/O2 results must agree with VM results;
- No dedicated backdoor may be reserved for Shared;
- This work item must be committed separately and remain independently revertible.

## 7. C1: Generic Types and Trusted Resource ABI

### Types and Lowering

C1 must separate usage counts and resource operations into two orthogonal dimensions:

- Move/Dup/ValueCopy determine how a value is used;
- Copy, retain, release, and destroy determine how a resource is accounted for.

The concrete behavior of Dup is provided by the type implementation. The compiler invokes only
generic Dup/Drop lowering routines and does not recognize concrete names such as Shared, Rc, or Arc.

The observable side effects, failure behavior, and termination constraints of Dup must be specified
in the type contract. Ordinary copying must not perform arbitrary business side effects.

### Proof and Call Contract

- A returned borrow must record which parameter it was derived from;
- Writes must invalidate stale assumptions along affected access paths;
- Branch joins must retain only facts that hold on every path;
- Loops and early returns must settle the same ownership fact;
- Cross-module calls must rely only on exported type signatures and must not inspect implementation
  bodies.

New resource paths accept only structural proofs or certificates checked by the kernel. Migration of
the behavior of the existing legacy proof path will be handled separately and will not be changed
opportunistically as part of this plan.

### Trusted ABI

The minimum ABI required by the standard library covers only:

- Allocation and deallocation;
- Construction, copying, reading, and destruction of shared handles;
- Atomic shared operations;
- Weak downgrade and upgrade;
- Task creation, waiting, result handling, and error propagation.

The native/unsafe implementations form a trust boundary. Caller-side proofs do not replace auditing
and testing of the ABI implementations.

## 8. C2: Local Shared/Weak Vertical Slice

The first slice covers only non-escaping local sharing. Cross-task use, strong cycles, escaping
borrows, and optional region allocation are expanded separately.

### Positive Coverage

- Construction, assignment, argument passing, return, and Phi;
- Closure environments and struct fields;
- Branches, loops, and early returns;
- Destruction of the last holder exactly once;
- Successful Weak upgrade while the target is alive, and None after release;
- Breaking an executable bidirectional-reference example with Weak.

### Negative Coverage

- Continued use of a borrow after its owner has moved or been released;
- Accessing the value in Weak's None branch;
- Unsupported cross-task, escaping, or region shapes;
- Mismatched copy, release, and destruction counts.

The VM's no-op Drop cannot serve as evidence of reclamation. At least one criterion must trace
through AOT allocation, release, and final destruction.

## 9. D1: Structured Tasks and Capture Proofs

### Retained Syntax Responsibilities

- `spawn {}` creates a structured task scope;
- `spawn for` expresses parallel iteration;
- The sugar emits an explicit task environment;
- A join is performed when the scope closes;
- The sugar may eliminate common waiting and result boilerplate.

Ordinary Lambda continues to prohibit implicit capture. The spawn sugar and the library task API
must share the same environment and task-capability proof.

### Capture Matrix

| Form                   | Acceptance Requirement                                                                          |
| ---------------------- | ----------------------------------------------------------------------------------------------- |
| Move value             | Ownership moves into the task, after which the source path is unreadable                        |
| Library shared value   | The type has the required Dup and cross-task capabilities; each holder performs a separate Drop |
| Read-only scope borrow | It does not outlive the task scope and has ended before the parent task resumes writing         |
| Mutable scope borrow   | Access paths do not overlap; it remains rejected until the proof capability is implemented      |
| Task result            | Readiness, reading, errors, and escape behavior are represented by the result type              |
| Unprovable form        | Rejected with a location; no automatic conversion to a shared type or serialization             |

Ordinary Struct/List/Dict must not be used through spawn to form an implicit language-core shared
write-back. When shared write-back is required, a library type with a public contract must be used.

### Join and Errors

- All child tasks must be awaited before the task scope is closed;
- Error precedence follows the public rules as revised by RFC-024;
- Failure paths must likewise join the remaining tasks and destroy the scope;
- Nested scopes inherit capture facts and do not create mutually invisible independent resource
  blind spots.

## 10. E1/E2: Migration and Removal of Legacy Channels

### Migrate First

- `tests/yaoxiang/05-ownership/ref_shared.yx`;
- `tests/yaoxiang/04-concurrency/spawn_ref.yx`;
- `src/std/tests/weak_ops.yx`;
- Corpora that use ref to construct Option/Result;
- Ownership, parser, formatter, VM Weak, and spawn capture tests;
- Executable examples in tutorials, README files, and current specifications.

When migrating `spawn_ref`, the task must actually capture the shared value. Merely constructing a
shared value without capturing it does not constitute evidence for the new path.

### Then Remove

- `KwRef` and `Expr::Ref`;
- Parser, formatter, semantic-traversal, and completion branches for ref;
- `ref_vars`, `escaped_refs`, `spawn_ref_graph`, and their corresponding cross-stage obligations;
- IR and execution paths for `RcNew`, `ArcNew`, `ArcClone`, and `ArcDrop`;
- Weak-specific bytecode paths that no longer have producers.

`Type::Ref`, `MonoType::Ref`, `PtrFromRef`, and ordinary borrowing/Release are retained.

The old RC instructions still have real producers. The bytecode version must be bumped, and the
reader must issue a rebuild diagnostic for older versions; old opcodes must not be silently
interpreted.

## 11. F1/F2: Final Cleanup for Parallelism and AOT

### Parallelism

- Remove the static scheduling DAG that generates RAW/WAW edges from sets of variable names;
- Remove ExecutionPlan's authority over scheduling in the shared IR;
- Unify the dynamic sources of task-result dependencies;
- Remove the dedicated SpawnFromList path;
- Remove the ResourceKey path that generates control dependencies based on variable names;
- Keep scheduler worker counts, work stealing, and queue implementations outside language semantics.

### AOT

- Shared library calls go through ordinary Call/CallDyn;
- All call families share result adoption;
- Generic Drop and typed destruction replace ref-specific instructions;
- The spawn sugar and library task API share a minimal task ABI;
- Unsupported dynamic shapes are rejected with a location at build time and do not fall back to the
  VM.

Retirement or retention of the internal RCs for String/Bytes, closure environments, and Vec/Dict
must be established separately by later work items and must not be counted as inflated code savings
from “deleting ref.”

## 12. Documentation Change Checklist

| Category              | Required Changes                                                                           | Review Only or Modify if Needed                                                  |
| --------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------- |
| Ownership             | RFC-009, RFC-011                                                                           | RFC-039                                                                          |
| Borrowing and Proofs  | RFC-009a, RFC-027                                                                          | 011c, 027b, 027c                                                                 |
| Parallelism           | RFC-024, RFC-032, RFC-008, RFC-010                                                         | Active resource/debugging drafts                                                 |
| Execution             | RFC-018, RFC-026                                                                           | RFC-039's phase model                                                            |
| Diagnostics           | RFC-013's E2029 lifetime                                                                   | Other ownership diagnostics                                                      |
| SPEC                  | syntax, type-system, concurrency, ffi, stdlib                                              | modules and index links                                                          |
| Development Contracts | architecture/01, architecture/03, llvm-aot-execution, verification                         | General rule files remain unchanged                                              |
| User Documentation    | std.weak, the ownership tutorial, the language overview, README, and the current manifesto | Historical articles and cold repositories remain unchanged                       |
| Generated Artifacts   | Obligation tables, opcodes, snapshots, corpora, and the test census                        | TRACKING, the English mirror, and error-code pages follow the generator/workflow |

Specific paragraphs and current evidence are governed by #640 and the individual implementation
Issues. The plan table does not reproduce the normative text of the RFCs.

## 13. Testing, Baseline, and Compatibility Gates

Every implementation work item must answer at least the following:

1. What is the governing clause or defect history?
2. What is the red criterion on the unfixed revision?
3. Which correct replacement implementation still passes?
4. Are both the producer and consumer paths directly driven?
5. Is there a probe for similar unfixed paths?
6. Are unsupported forms rejected with a location?
7. Does the change alter the externally visible behavior of previously conforming programs?

The following must be reconciled in the same commit:

- IR snapshots;
- Corpus differential baselines;
- TypeCheckResult and Driver obligation inventories;
- Single-source opcodes, bytecode versions, and boundary inventories;
- Diagnostic-code tables and locales;
- Test resource profiles and the test census;
- AOT equivalence ledgers.

Red tests must not be deleted to make them green. Legacy tests may be retired through the
test-retirement process only after the relevant clause has been rescinded and replacement coverage
has been established.

## 14. Three Net-Reduction Ledgers

The 30% figure is only a hypothesis to be validated. The final metric must cover the entire
predeclared subsystem closure, including every new destination.

### Deletion Ledger D

Record pure deletions that have no successor. Each item must include evidence of zero producers,
zero consumers, or rescission of the governing clause.

### Replacement Ledger R

Record both the old and new implementations. Moving code, renaming it, or shifting its logic to
another layer does not count as a net deletion. Every newly added file counts toward the new
implementation's line count.

### Retention Ledger K

Record the reason for retention and the guard tests. Borrowing Ref, generic Drop, the proof kernel,
runtime primitives, and safety tests must not be removed merely to reach the target ratio.

### Reporting Basis

- Production code uses a consistent count of nonblank, non-comment lines;
- Tests and documentation are reported separately;
- Reconcile the results with `git diff --numstat`;
- Also publish the net change across all production code in `src/`;
- Publish the final conclusion only after the replacement implementation, migration, and removal of
  legacy paths are all complete.

If 30% is not reached, the conclusion is that the hypothesis has not held; the deletion scope must
not be expanded.

## 15. Current Board

- [x] The overall architecture Issue and coordinated revision scope have been established: #640;
- [x] The implementation plan and documentation authority boundary have been established;
- [ ] A0: Complete the producer/consumer inventory and metrics baseline;
- [ ] B0: Complete independent memory-safety red/green evidence;
- [x] RFC-009 and RFC-024 have completed their in-place revisions;
- [ ] C1: Generic types, proofs, and the resource ABI pass review;
- [ ] C2: The local Shared/Weak vertical slice passes;
- [ ] D1: The task scope and capture matrix pass;
- [ ] E1/E2: Complete the removal of ref and legacy execution channels;
- [ ] F1/F2: Complete the final cleanup of parallelism and AOT;
- [ ] G0: Complete the closure of documentation, compatibility, and net reduction.

## 16. Follow-Up Library Design Work Items

The following matters will be decided in their corresponding implementation Issues and do not block
the start of this plan:

- Formal modules and type names for shared ownership, atomic sharing, and Weak;
- Observable side effects, failure behavior, and termination constraints for Dup;
- Intuitive forms for reading a Future, wait sugar, and expressing error precedence;
- Access-path splitting for mutable scope borrows and join resumption;
- Ownership, escape promotion, and centralized destruction of optional scoped regions;
- Bytecode version migration and diagnostics for legacy artifacts;
- Library export boundaries for wasm, targets without OS threads, and targets without AOT.

## References

- [Issue #640: Overall Decision, Evidence, and Alternatives](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009: Ownership Model](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024: Parallelism Model](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018: LLVM AOT Compiler](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT Execution Plan](./llvm-aot-execution.md)
- [Verification Core Design](./verification.md)

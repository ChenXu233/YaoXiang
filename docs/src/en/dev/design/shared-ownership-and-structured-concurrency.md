---
title: 'Standard-Library Shared Ownership and Structured Concurrency Refactoring Plan'
description:
  'Implementation work breakdown for Issue #640: library-izing shared ownership, structured spawn,
  retiring AOT/IR, compatibility, and net-reduction metrics'
---

# Standard-Library Shared Ownership and Structured Concurrency Refactoring Plan

> **Status**: RFC-009 and RFC-024 have been revised; A0 and B0 are complete; C1 is in progress.
> **Overall decision and evidence**:
> [Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640).  
> **Baseline revision**: `6471ef9461615110734aad300f6dfbd85bba151b`.

This document is an implementation plan for contributors. It specifies only the work breakdown,
dependencies, acceptance criteria, and metrics. Language semantics are carried by revisions to the
existing RFCs, revised in place and applied separately. This document is not a second authority on
ownership or concurrency.

## 1. Objectives

This plan migrates shared ownership and task policy from language-specific mechanisms to ordinary
standard-library types while retaining ergonomic syntax:

- Remove language-level `ref`, while retaining first-phase `&T`/`&mut T`;
- Confirm the sharing policy once at the type or construction site, then automatically perform
  Dup/Drop according to the type;
- Provide sharing, Weak, region, and cycle-handling strategies in the standard library;
- Have type signatures directly carry resource, access, and cross-task capabilities;
- Retain sugar such as `spawn {}` and `spawn for`, while unifying task scopes and the result
  protocol underneath;
- Remove variable-name scheduling DAGs, automatic serialization by resource name, and language-level
  RC-specific channels;
- Make AOT consume generic types, proofs, calls, and Drop facts without reconstructing ownership
  semantics.

## 2. Non-Goals

This round does not include the following:

- Immediately changing `&T`/`&mut T` into ordinary library types;
- Waiting for a complete Π/Σ kernel before allowing the first shared-library prototype;
- Removing the proof kernel, generic Drop, borrow liveness graphs, or memory-safety tests;
- Replacing proofs with bare `Unsat`, `Unproven`, or automatic runtime checks;
- Conflating the internal RC of String/Bytes, closure environments, and Vec/Dict with language-level
  ref as a single deletion item;
- Requiring users to rewrite `spawn for` as par_map. A library entry point may be a fallback target,
  but it does not replace ergonomic sugar;
- Promising that all sharing and cycles can be reclaimed statically at compile time;
- Using “30% net reduction” as a reason to remove correct mechanisms or tests.

## 3. Terminology and Authority Boundaries

- **Shared handle**: An ownership handle in the standard library with public copy, access, and
  destruction contracts. `Shared` is only a working name.
- **Task scope**: A library protocol that ensures child tasks do not exceed the agreed scope and
  performs a join when closed. `TaskScope` is only the name of this protocol responsibility.
- **Task result**: A library type representing task readiness, reading, results, and errors.
  `Future` is only the name of this protocol responsibility.
- **Cross-task capability**: A generic type constraint that determines whether a value may cross a
  task boundary. Its formal name will be determined by the type-system work item.
- **Access path**: A compile-time fact used to distinguish variables, fields, and derived borrow
  sources.

The formal module and function names for TaskScope and Future will be determined by the subsequent
library design. Public naming for the shared type is covered in §7.

The order of semantic changes is fixed as follows:

1. RFC-009 and RFC-024;
2. RFC-009a, RFC-011, and RFC-027;
3. RFC-008, RFC-032, RFC-010, RFC-026, and RFC-018;
4. SPEC, development contracts, standard-library reference, and user documentation;
5. Generators, translation workflows, and tracking tables.

If an implementation document conflicts with an RFC, stop implementation and verify the authority
chain. Do not invent a separate semantics in a backend.

## 4. Overall Work Breakdown

| Work Item | Content                                                                         | Dependencies       | Exit Criteria                                                                                                       |
| --------- | ------------------------------------------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------- |
| A0        | Decisions, document mapping, and metrics baseline                               | This plan and #640 | Scope and the deletion/replacement/retention ledger and compatibility criteria are complete                         |
| B0        | Independent safety fixes for ordinary Call, CallDyn, and owned dead definitions | None               | Red criteria on the pre-fix revision, green criteria on the current revision, and complete O0/O2 and VM comparisons |
| C1        | Generic types, Dup/Drop lowering, and trusted resource ABI                      | A0                 | No special-casing of concrete shared type names; proof failures fail closed; positive and negative ABI cases exist  |
| C2        | Local Shared/Weak vertical slice                                                | C1                 | The complete type→IR→VM/AOT chain passes; unknown shapes are rejected                                               |
| D1        | Generic capture facts, task scope, and result protocol                          | C1                 | The capture matrix, join, errors, and task capabilities all have positive and negative cases                        |
| E1        | Legacy corpus migration and language-level ref removal                          | C2, D1             | Migration coverage is complete; there are no legacy syntaxes or `escaped_refs` producers                            |
| E2        | Removal of legacy RC/Weak IR, bytecode, and VM surfaces                         | E1                 | Bytecode version bump, rejection of old artifacts, and reconciliation of the opcode and obligation inventories      |
| F1        | Retirement of implicit scheduling DAGs and resource-name serialization          | D1                 | Future/result dependencies have a single source; there are no language-specific ExecutionPlan or ResourceKey paths  |
| F2        | AOT generic library calls and structured task support                           | C2, D1, B0         | VM/O0/O2 equivalence within the declared support set; unsupported shapes are rejected with a source location        |
| G0        | Documentation, compatibility, and net-reduction closeout                        | E2, F1, F2         | All work items have reached their terminal state, with no outstanding ledger or documentation debt                  |

B0 and A0 may proceed in parallel. C2's VM and AOT adaptations may be implemented separately, but
Shared must not be claimed as supported by both backends until C2's overall acceptance is complete.
D1 does not need to wait for C2's AOT portion.

## 5. A0: Decisions, Evidence, and Baseline

A0 establishes only the plan and reconciliation; it does not change language behavior.

### 5.1 Baseline and Measurement Criteria

The baseline is `6471ef9461615110734aad300f6dfbd85bba151b`. Measurements read only Git-tracked files
at that revision. Code metrics count nonempty, non-comment lines; Markdown metrics count nonempty
lines.

| Category                        | File Count | Line Count | Paths and Rules                                                                                                                                     |
| ------------------------------- | ---------: | ---------: | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Production code                 |        398 |    132,666 | Rust, C, C headers, and YX under `src/`, excluding `src/**/tests/`                                                                                  |
| Tests                           |        974 |     92,910 | `tests/` and `src/**/tests/`; all test code under `src/` accounts for 68,499 lines, and standalone tests in the repository account for 24,411 lines |
| All `src/` code                 |          — |    201,165 | All production and test code under the above extensions, serving as a secondary anti-relocation metric                                              |
| Markdown source                 |        193 |     47,810 | Tracked Markdown, excluding English mirrors and generated artifacts                                                                                 |
| Generated artifacts and mirrors |        450 |     90,407 | `docs/src/en/`, IR snapshots, corpus baselines, and generated obligation and census tables                                                          |

Symbol and keyword scans provide the following candidate capacities. The groups share files, so
final settlement uses D/R/K and the actual diff from §14 to avoid double-counting.

| Scan Group                             | File Count | Host-File Capacity (Lines) | Purpose                                                                                                           |
| -------------------------------------- | ---------: | -------------------------: | ----------------------------------------------------------------------------------------------------------------- |
| `ref` frontend and escape channels     |         32 |                     19,409 | Locating syntax, semantics, formatting, and LSP wiring                                                            |
| RC/Weak IR, bytecode, and VM           |         22 |                      8,648 | Locating dedicated instructions, opcodes, execution, and tests                                                    |
| spawn scheduling and resource channels |         40 |                     14,296 | Locating task decomposition, ExecutionPlan, ResourceKey, and corpus material                                      |
| AOT ownership and reclamation          |          6 |                     28,362 | Locating analyses, code generation, runtime.c, and native integration tests                                       |
| Union of migration candidates          |         82 |                     60,640 | The file list for subsequent symbol-level review                                                                  |
| Retained borrowing and proof surfaces  |        117 |                     71,226 | Identifying retained surfaces such as `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `evidence_ref`, and `refined_*` |

### 5.2 User-Visible Migration Map

| Current Form                                                                                                                            | Target Form                                                                                                                                                                                                                                                                                                                     | Migration and Acceptance                                                                                                                                                                                                                                                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `value = ref input`, with the compiler selecting Rc/Arc                                                                                 | Select a standard-library sharing strategy at construction or in the type declaration                                                                                                                                                                                                                                           | C2 verifies that construction, assignment, argument passing, return, and aggregation all execute Dup/Drop according to the type                                                                                                                                                                                                                                 |
| `Arc(T)` and `Option(Arc(T))` type annotations                                                                                          | Use the selected shared handle and its upgraded result type                                                                                                                                                                                                                                                                     | Migrate `option.yx`, `option_annotation_mismatch_err.yx`, and `ref_shared.yx`, retaining positive and negative generic matching cases                                                                                                                                                                                                                           |
| `weak.new` / `weak.upgrade`                                                                                                             | Weak observes the shared handle, and upgrade returns Some/None                                                                                                                                                                                                                                                                  | `weak_ops.yx` covers live upgrade, None after release, a live control block, and atomic-upgrade races                                                                                                                                                                                                                                                           |
| `shared = ref data`, followed by capture in spawn                                                                                       | Construct a shared handle with the required cross-task capability and capture that handle binding                                                                                                                                                                                                                               | Rewrite `spawn_ref.yx` so the task actually captures `shared`; add result-value assertions to `compare_concurrency.yx`                                                                                                                                                                                                                                          |
| Ordinary Struct/List/Dict implicitly written back through spawn                                                                         | Use a library type with public mutable-access and synchronization contracts                                                                                                                                                                                                                                                     | Add a positive Move-capture case, a positive shared-write-back case, and a negative ordinary-container conflict case                                                                                                                                                                                                                                            |
| FilePath, HttpUrl, DBUrl, and Console automatically serialized by resource name                                                         | Use sequential evaluation, Future dependencies, Mutex, Channel, or a library synchronization contract                                                                                                                                                                                                                           | Cover mutually exclusive path release, read/write conflict diagnostics, and explicit synchronization result ordering                                                                                                                                                                                                                                            |
| Results of `spawn for`                                                                                                                  | TaskScope collects Future results in input order                                                                                                                                                                                                                                                                                | Add non-Void result and partial-failure cases; replace the current VM path that discards results with the new protocol                                                                                                                                                                                                                                          |
| `spawn while`                                                                                                                           | New form introduced by RFC-032; collect results in iteration order, including zero iterations; evaluate the condition sequentially in the parent scope; close waits for all submitted tasks and propagates the first error in submission order; read the corresponding Future when a previous round's result or error is needed | Add cross-round submission, explicit waiting, condition-error, and close tests; result collection was undefined in the old RFC 9469, `?` stopped subsequent iterations, and an error without `?` was swallowed while execution continued; during migration, express these respectively through condition Future read/`?` and explicit handling in the task body |
| Errors in spawn blocks/iterations                                                                                                       | Close waits for all tasks and propagates the first error in submission order                                                                                                                                                                                                                                                    | Cover joins of remaining tasks after failure, result Drop, condition errors, and early return                                                                                                                                                                                                                                                                   |
| `ref` as a reserved keyword                                                                                                             | `ref` becomes an ordinary identifier                                                                                                                                                                                                                                                                                            | Retire the old diagnostic criterion in `ref_keyword_bug.yx`, and cover the new behavior with an ordinary-binding case                                                                                                                                                                                                                                           |
| Task-local silence and cross-task lint in type-system, RFC-008's cycle strategy, and the old “will not leak” narrative in manifesto-wtf | Use Weak, a region satisfying ownership and escape contracts, or a dedicated cycle-handling strategy                                                                                                                                                                                                                            | Cover strong-cycle lifetime, Weak breaking a cycle, and centralized destruction when the region closes                                                                                                                                                                                                                                                          |
| Bytecode containing legacy RC/Weak opcodes                                                                                              | Use the new bytecode version and ordinary library-call encoding                                                                                                                                                                                                                                                                 | E2 raises VERSION from 5 to 6 and verifies diagnostics for old artifacts, the 79→73 opcode inventory, and codec boundaries                                                                                                                                                                                                                                      |
| Task instructions containing legacy Spawn/SpawnFromList                                                                                 | After TaskScope/Future lands, remove legacy Spawn and SpawnFromList and let ordinary Call/CallDyn and the minimal task ABI take over                                                                                                                                                                                            | For each instruction change, separately bump the version and register the opcode inventory, codec, old-artifact diagnostics, and execution tests                                                                                                                                                                                                                |

Affected documentation is listed in §12, and the initial deletion, replacement, and retention ledger
is in §14. The producer/consumer tables identify the path and symbol containing each item of
evidence.

### 5.3 Ownership Mechanism Producers/Consumers

| Mechanism                                     | Producer                                                                                                                                  | Consumer and Current Evidence                                                                                                                                                                                                                                                      | Migration Destination                                                                                                                                                                                                                     |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ref` lexing, syntax, and AST                 | `KwRef` in `lexer/state.rs` and `tokens.rs`; `parser/pratt/nud.rs` produces `Expr::Ref`                                                   | `ast/mod.rs`, formatter, sema inference/refinement/ownership/termination/dead_code/semantic_tokens, spawn placement, and lower query/expr all consume dedicated variants                                                                                                           | E1 removes dedicated branches; replace the criterion in `ref_keyword_bug.yx` with the ordinary-identifier rule                                                                                                                            |
| ref types and escape facts                    | Inference generates `MonoType::Generic Arc`; `layers/ownership.rs` maintains `ref_vars`, `escaped_refs`, and `spawn_ref_graph`            | `checker/orchestration.rs` writes `TypeCheckResult.escaped_refs`; `driver/obligations.rs` registers obligations; `lower/expr/reference.rs` selects RcNew/ArcNew. Escaped records store shared binding names, lowering queries source names, and all 5 existing snapshots use RcNew | C1/C2 replace these with typed capture; E1 synchronizes obligations, diagnostics, and corpus material                                                                                                                                     |
| RC IR and execution                           | `lower/expr/reference.rs` produces `RcNew`/`ArcNew`; `middle/ir/ir.rs` defines four RC variants                                           | `codegen/translator.rs`, bytecode mod/opcode/decode, and the VM's `exec_arc` consume them. Both VM New forms call `RuntimeValue::into_arc`. `ArcClone` and `ArcDrop` have no IR producers                                                                                          | C2 replaces them with library types and ordinary calls; E2 removes the dedicated channels                                                                                                                                                 |
| Live Weak path and dead opcodes               | The `std.weak` native implementation directly produces `RuntimeValue::Weak` and Arc results                                               | `WeakNew`/`WeakUpgrade` exist only in BytecodeInstr/opcode/decode/VM, are listed in `EXPECTED_UNENCODED`, and have no IR variants or translator encoders. The native corpus does not depend on these two opcodes                                                                   | C2 migrates the native library path and all Weak tests; E2 reclaims the unencoded opcodes without treating the native path as having zero producers                                                                                       |
| Obligations, diagnostics, and tooling         | `Obligation::EscapedRefs`, E2029's proof verdicts/code table/locales; bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage     | Driver has 17 obligations, LSP has 17 keywords and 24 completions in total; opcode and documentation tables also require mechanical reconciliation                                                                                                                                 | E1/E2 change these to 16, 16, and 23 respectively; obligation tests use other examples, E0018 continues to serve other keywords, bindgen permits ordinary `ref` identifiers, and the grammar follows the synchronized generation workflow |
| Arc/Weak type special cases and serialization | `mono.rs::is_arc/is_weak/type_name`, `TraitData::satisfies`, and `ownership.rs::classify_mono`; in `.42`, type numbers Arc=45 and Weak=46 | Dup is currently assigned by type name. Borrowed `MonoType::Ref=49` belongs to a separate channel. `is_weak`, `ValueType::Ref`, and `RuntimeValue::is_arc` are zero-consumer candidates                                                                                            | C1 replaces these with ordinary generic library types and generic Dup registration; the new serialization contract determines 45/46, while 49 is retained; recheck public API before deleting zero-consumer candidates                    |
| Borrowing and existing internal RC            | `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, and the RC of String/Bytes, closure environments, and Vec/Dict                | These belong to production chains separate from `Expr::Ref` and RcNew/ArcNew                                                                                                                                                                                                       | All enter K; review by symbol rather than deleting by textual occurrence                                                                                                                                                                  |

`spawn_ref_graph` is reset at the start of every function but checked for cycles at the end of the
module, so the current graph retains only the last checked function. SpawnFor does not build a
graph, and field writes cover only specific assignment shapes. These paths enter R's capture and
cycle-strategy migration, E2029 is retired under D, and generic borrow proofs are retained.

### 5.4 Parallel Mechanism Producers/Consumers

| Mechanism                       | Producer                                                                                                                                                         | Consumer and Current Evidence                                                                                                                                                                                                                                                                                              | Migration Destination                                                                                                                                                                                               |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dedicated spawn AST             | `parse_spawn` accepts only block/for and produces `Expr::Spawn{body:Block}` and `Expr::SpawnFor`                                                                 | Formatter, placement, inference, refinement, ownership, dead_code, termination, semantic_tokens, existential, and lower free-var/query/expr consume them. `spawn while/if/expr` currently have no entry point                                                                                                              | RFC-032 unifies these as `Spawn{body:Expr}`, retains block/for source syntax, and adds the new forms; first revoke the clauses containing ExecutionPlan, reads/writes/resource_vars, and the retained SpawnFromList |
| Static scheduling analysis      | `spawn/analysis.rs` collects reads/writes/resource_vars by variable name, and `build_execution_plan` generates RAW/WAW and same-name resource edges              | `lower/expr/spawn.rs` and `lower/loops.rs` consume them. `ExecutionPlan.groups` is used only by normalization and analysis tests, while the runtime builds a separate graph from TaskMeta                                                                                                                                  | F1 removes the scheduling DAG; generic environments, Future, and explicit dependencies take over                                                                                                                    |
| Capture and results             | `lower/expr/spawn.rs` uses reads to construct SynthEnv; `lower/loops.rs` collects closures in order; `dispatch.rs` lowers spawn for to List(T)                   | Both VM SpawnFromList branches discard results; ordinary Spawn writes back the closure register. `spawn_for.yx` does not read results, and the snapshot also has a disconnect between the result type and closure return type                                                                                              | D1 unifies typed environments and Future results; add non-Void, input-order, partial-failure, and result-Drop tests                                                                                                 |
| Static and dynamic dependencies | `ExecutionPlan.task_deps` passes through translator/decode to the VM; `executor.rs::deps_from_args` then discovers dependencies from Async arguments/environment | `ops/call.rs` merges the two kinds of TaskId; internal Async currently forces immediately. `Frame::push_spawn_group` has no production callers, records do not form nonempty groups, Return joins are usually empty, and actual waiting occurs in the Spawn arm                                                            | D1/F1 unify these into Future reads and close; library APIs, spawn sugar, and nested returns share one proof                                                                                                        |
| Resource control edges          | `resource_vars`/`task_resources` produce ResourceKey; Standard `CallNative` also produces a fixed `ffi` key                                                      | `TaskMeta.resources` forms control edges through `resource_last`, `control_deps`, `dependents_control`, and `remaining_control`, driving cancellation and ready/reachability; Embedded rejects deps/resources. Spawn for builds a table for only one item, so the second and subsequent tasks cannot read a resource entry | F1 removes resource-name control edges and migrates FFI and runtime resource tests; library synchronization and explicit result dependencies take over                                                              |
| Generic runtime substrate       | The VM creates TaskId/TaskOutcome, TaskMeta.hard deps, workers, and queues                                                                                       | The runtime provides explicit dependencies, errors, cancellation, cycle and fairness checks, fixed workers, a shared ready queue, and cooperative time slices                                                                                                                                                              | K retains the generic capabilities; TaskScope determines language-level joins, error selection, and result release                                                                                                  |

### 5.5 VM/AOT Divergence and Trusted ABI Baseline

| Topic               | Baseline Facts                                                                                                                                                                                                            | A0 Conclusion                                                                                                                                                                            |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Objects and layout  | `runtime.c::YxObjectHeader` is 32B and contains refcount/kind/size/destroy; retain/release are non-atomic. In the current AOT support set, Tuple/Enum are flat values, while Struct layout is determined by `layout.flat` | The existing object header enters K; correct the layout description in `llvm-aot-execution.md` according to the current `ScalarType`/`llvm_type`                                         |
| AOT ownership facts | `OwnedValueRule` special-cases ScalarType; Perceus/FBIP cover only restricted shapes; ordinary call-result adoption is distributed. `OwnedValueRule::Shared` is an internal classification, not the library Shared        | R replaces these with generic type contracts and unified call-result adoption; the underlying RC, reuse/CoW, and `YX_RC_TRACE` enter K                                                   |
| ref and Spawn       | LLVM analysis rejects unsupported instructions with a source location. There are no RcNew/ArcNew or Spawn emission arms and no VM fallback                                                                                | Removing ref does not remove existing AOT capabilities; native Shared and structured-task support enter R in full                                                                        |
| Drop criteria       | VM Drop/Release/ArcDrop are all NOPs, with Rust value lifetimes responsible for reclamation; AOT Drop corresponds to actual RC settlement                                                                                 | At least one C2 criterion must traverse AOT allocation, release, and final destruction, with VM results used for behavioral comparison                                                   |
| Binary contract     | The VM uses boxed RuntimeValue/Rust Arc; AOT uses `{ptr,len}`, `{fnptr,envptr}`, and `payload-32`; CallDyn with `dst=None` also degrades to Void                                                                          | The new ABI explicitly declares environment ownership, return types, results, errors, and task dependencies; the existing extern-C marshaling does not constitute a Shared/Task contract |

Documents with uncommitted changes must be merged against the current working tree. Do not overwrite
concurrent work through checkout, a formatter, or a generator.

## 6. B0: Independent Memory-Safety Fixes

B0 addresses existing AOT ownership-consumption defects and does not carry the new architectural
migration.

### Baseline Gaps and Independent Criteria

The following are the results of the baseline static review. When B0 is implemented, first run the
red criteria on the pre-fix revision. `tests/integration/native_aot.rs` uses O0/O2 and VM
comparisons; a synthetic case with exactly one owned allocation requires
`(alloc, free, live) = (1, 1, 0)`.

| Path                                    | Current Gap                                                                                           | Independent Fixture                                                                                                                 |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Direct Call `dst=None`                  | The direct-call branch in `codegen.rs` bypasses `write_call_result`                                   | Ordinary functions return String/Vec respectively, verifying the return ABI and exactly one release                                 |
| Direct Call owned dead SSA              | `analysis.rs` records `dead_owned_call_results`, but the direct-emission branch does not consume them | Cover `make()` as an expression statement and synthetic `dst=Some`, zero-use, no-Drop cases with String/Vec respectively            |
| CallDyn `dst=None`                      | `destination_scalar_type(None)` is fixed to Void, and result release is not connected                 | A closure returns String/Vec through a function value; assert the indirect ABI preserves the return type in `llvm/tests/codegen.rs` |
| CallDyn owned dead SSA                  | The analysis arm does not record them, and the emission arm does not invoke unified result adoption   | Cover closure-call expression statements and synthetic zero-use/no-Drop cases with String/Vec respectively                          |
| Non-Call owned dead definitions         | `lower/release.rs` explicitly excludes dead definitions with no users                                 | Separately drive String Add, AllocArray, MakeClosure, NewTuple, and CreateVariant, checking recursive release counts                |
| Borrowing and non-owning negative cases | Identical types do not imply identical ownership                                                      | Cover LoadIndex, `borrowed_values`, and dead VariantPayload to prevent over-release                                                 |

Existing fixes remain in place: dictionary self-reference overwrite and result adoption for
list.get/list.set/list.pop/append.
`test_native_dict_overwrite_from_own_string_value_is_memory_safe`,
`test_native_discarded_list_get_string_is_released`,
`test_native_discarded_list_vec_results_are_released`, and
`test_native_discarded_list_append_vec_result_is_released` already cover the corresponding paths.
Set/pop may receive equivalent guards, but they must not be reported as newly verified defects
without evidence.

### Acceptance Criteria

- Every defect first turns red on the pre-fix revision;
- Discarded results from ordinary functions and closures returning String/Vec are released exactly
  once;
- O0/O2 and VM results agree;
- No dedicated backdoor is reserved for Shared;
- This work item is committed and rolled back independently.

### Review Conclusion and Residual Boundaries

An independent second review passed: 15 B0 regressions, 17 guards, 121 LLVM unit tests, fmt, clippy,
fast, and B0-only census all passed. An owning Phi with an unknown incoming value is rejected with a
source location. Discarded results from multiple Void Ret instructions and cross-block mutations are
settled separately according to Ret instruction sequence. Both the Vec(String) container and its
elements have evidence of recursive release under O0/O2.

The following forms are not covered by this batch of evidence and require separate decisions in
subsequent work:

- Discarded FBIP concatenation chains, VariantPayload leading to dead Tuple/Enum, and dead
  NewDict/CreateStruct;
- `dst=None` for a generic Struct is still explicitly unsupported;
- after-mutation currently guarantees only same-block behavior; cross-block mutation-only forms
  without a discarded Ret are not covered;
- `dropped_values` remains a whole-function conservative gate; the path-sensitive combination of an
  explicit Drop on one branch and a discarded Ret on another is not covered.

## 7. C1: Generic Types and Trusted Resource ABI

### Types and Lowering

C1 must separate usage count and resource operations into two orthogonal dimensions:

- Move/Dup/ValueCopy determines how a value may be used;
- Copy, retain, release, and destroy determine how a resource is settled.

The type implementation provides the concrete Dup behavior. The compiler invokes only generic
Dup/Drop lowering routines and does not recognize concrete names such as Shared, Rc, or Arc. The
baseline IR `Dup` is translated by the translator to NOP; C1 must establish real library-copy calls
and release wiring.

Dup/Drop may be ordinary YX functions or native implementations. Implicit calls follow public
signature, effect, failure, and termination contracts and use the ordinary function's type-checking
and proof entry points. There is no Dup-specific pure-function checker. When required facts are
missing, the result is `Unproven`.

### Adjudicated Public Contracts

- The public type names are `std.ownership.LocalShared(T)`, `std.ownership.AtomicShared(T)`, and
  `std.ownership.Weak(S)`; Weak upgrade returns `Option(S)`;
- The cross-task capability is named `TaskSafe` and is derived recursively for primitives, aggregate
  payloads, and closure environments. LocalShared cannot cross tasks. AtomicShared requires a
  TaskSafe payload and either read-only access or a synchronization contract;
- Implicit Dup does not return Result. OOM during safe construction is a fatal failure, Weak uses
  None to indicate release, and task creation uses a separate SpawnError;
- The VM's LocalShared uses a genuinely non-atomic Rc control block, separate from AtomicShared. The
  task boundary is protected by both type and runtime checks.

### Proof and Call Contracts

- A returned borrow must record which parameter it derives from;
- A write must invalidate old assumptions on affected access paths;
- A branch join retains only facts that hold on every path;
- Loops and early returns must settle the same ownership fact;
- Cross-module calls depend only on exported type signatures and do not inspect implementation
  bodies.

New resource paths accept only structural proofs or kernel-checked certificates. Behavior migration
for existing legacy proof paths is handled separately and is not changed opportunistically in this
plan.

### Trusted ABI

The minimal ABI required by the standard library covers only:

- Allocation and release;
- Construction, copying, reading, and destruction of shared handles;
- Atomic shared operations;
- Weak downgrade and upgrade;
- Task creation, waiting, result delivery, and error propagation.

native/unsafe implementations form a trust boundary. Caller proofs do not replace auditing and
testing of the ABI implementation.

### Implementation Slices and Integration

- C1A has used internal test handles to verify type contracts, cross-module exports, ordinary Call,
  and Consume/Borrow facts, and has passed independent review. The generic lifetime core and
  execution chain, and discarded direct Call dead results, now have lowering and VM direct-drive
  coverage. Closure upvalues, globals, non-Call dead SSA, and user Drop on wrapped/liveness back
  edges still lack dedicated direct-drive coverage;
- C1B has delivered the genuinely non-atomic Rc/Weak substrate for `std.ownership.LocalShared` and
  task-value isolation, and has passed independent review. A root-live Weak has no strong owner in
  the graph, a strong Arc back edge during construction is still explicitly rejected, Heap uses
  per-node snapshots, and production task wiring remains D1's responsibility. Its TypeVar snapshots
  and test census are regenerated with integration;
- C1C's AtomicShared/Atomic Weak VM-native substrate has been delivered and has passed independent
  review. Task/Future primitives and AOT integration are implemented after C1A closes. Synchronized
  mutable payloads, a root-live Weak without a strong owner in the graph, and a strong Arc back edge
  during construction remain explicitly rejected;
- B0 exclusively owns result adoption and dead-result release for the legacy call families. C1 adds
  only parameter consumption and new type call facts, avoiding two result-release mechanisms in the
  same function;
- C1 is complete only after type contracts, direct and dynamic calls, Rc/Weak, task ABI, fail-closed
  behavior, and cross-backend evidence are all in place. Passing the first test handle represents
  only completion of one slice.

## 8. C2: Shared/Weak Vertical Slice

The first slice covers only non-escaping local sharing. Cross-task use, strong cycles, escaping
borrows, and optional region allocation are expanded separately.

### Positive Coverage

- Construction, assignment, argument passing, return, and Phi;
- Closure environments and struct fields;
- Branches, loops, and early returns;
- Destruction of the last holder exactly once;
- Successful Weak upgrade while live and None after release;
- Breaking one executable bidirectional-reference example with Weak.

### Negative Coverage

- Continued use of a borrow after its owner is moved or released;
- Access through Weak's None branch;
- Unsupported cross-task, escaping, or region forms;
- Mismatched copy, release, and destruction counts.

The VM's no-op Drop cannot serve as reclamation evidence. At least one criterion must traverse AOT
allocation, release, and final destruction.

## 9. D1: Structured Tasks and Capture Proofs

### Retained Syntax Responsibilities

- `spawn {}` creates a structured task scope;
- `spawn for` expresses parallel iteration;
- Sugar generates an explicit task environment;
- Closing the scope performs a join;
- Sugar may eliminate common waiting and result boilerplate.

Ordinary Lambda continues to prohibit implicit capture. Spawn sugar and the library task API must
share one environment and task-capability proof.

### Capture Matrix

| Form                    | Acceptance Requirement                                                                     |
| ----------------------- | ------------------------------------------------------------------------------------------ |
| Move value              | Ownership moves into the task, and the source path becomes unreadable afterward            |
| Library shared value    | The type has the required Dup and cross-task capability; each holder is dropped separately |
| Read-only scoped borrow | It does not exceed the task scope and has ended before the parent task resumes writing     |
| Mutable scoped borrow   | Access paths do not overlap; it remains rejected until the proof capability is implemented |
| Task result             | Readiness, reading, errors, and escaping are represented by the result type                |
| Unprovable form         | Rejected with a source location; no automatic conversion to a shared type or serialization |

Ordinary Struct/List/Dict must not form an implicit shared write-back in the language core through
spawn. Shared write-back requires a library type with a public contract.

### Join and Errors

- All child tasks must be awaited before the task scope is closed;
- Error priority follows the public rules revised by RFC-024;
- Failure paths still join the remaining tasks and destroy the scope;
- Nested scopes inherit capture facts and do not create mutually invisible independent resource
  blind spots.

## 10. E1/E2: Migration and Removal of Legacy Channels

### Migrate First

- `tests/yaoxiang/05-ownership/ref_shared.yx`;
- `tests/yaoxiang/04-concurrency/spawn_ref.yx`;
- `src/std/tests/weak_ops.yx`;
- `tests/yaoxiang/02-type-system/sum-types/option.yx`;
- `tests/yaoxiang/06-compile-errors/patterns/option_annotation_mismatch_err.yx`;
- `tests/yaoxiang/06-compile-errors/types/ref_keyword_bug.yx`;
- `tests/yaoxiang/99-demos/compare_concurrency.yx`;
- Ownership, parser, formatter, VM Weak, and spawn-capture tests;
- Unsafe fixtures that use ref to construct pointers, W1003 fixtures that use ref to construct
  shared values, and escaped_refs examples in Driver obligation tests;
- bindgen `sanitize_ident`, LSP completion, and VSCode tmLanguage;
- Executable examples in tutorials, README files, and current specifications.

When migrating `spawn_ref`, the task must actually capture the shared value. Merely constructing a
shared value without capturing it does not constitute evidence for the new path.
`compare_concurrency` must strengthen `assert(true)` into a result-value assertion. E1 reconciles
`Obligation::ALL` from 17 items to 16, LSP keywords from 17 to 16, and total completions from 24
to 23.

### Then Delete

- `KwRef` and `Expr::Ref`;
- ref-specific parser, formatter, semantic-traversal, and completion branches;
- `ref_vars`, `escaped_refs`, `spawn_ref_graph`, and their corresponding cross-stage obligations;
- The IR and execution channels for `RcNew`, `ArcNew`, `ArcClone`, and `ArcDrop`;
- Weak-specific bytecode paths that no longer have producers.

`Type::Ref`, `MonoType::Ref`, `PtrFromRef`, and ordinary Borrow/Release are retained.

The legacy RC instructions have real producers. E2 reclaims the six opcodes `RcNew`, `ArcNew`,
`ArcClone`, `ArcDrop`, `WeakNew`, and `WeakUpgrade`; the `check-boundary.py` inventory changes from
79 items to 73; and `file::VERSION` in `.42` changes from 5 to 6. Remove the two Weak entries from
`EXPECTED_UNENCODED`, change version tests from 4/5 to 5/6, and make readers provide a rebuild
diagnostic for old versions. Legacy opcodes must not be interpreted silently. The `std.weak` native
implementation and corresponding runtime tests are retained under the new library path.

## 11. F1/F2: Final Parallel and AOT Cleanup

### Parallel

- Remove the static scheduling DAG that generates RAW/WAW edges from sets of variable names;
- Remove ExecutionPlan's authority over scheduling in the shared IR;
- Unify the dynamic sources of task-result dependencies;
- After TaskScope/Future lands, remove legacy `Instruction::Spawn`/`BytecodeInstr::Spawn` and
  `SpawnFromList`; ordinary Call/CallDyn and the minimal task ABI take over;
- For each group of Spawn instruction changes, separately perform the `.42` version bump, opcode
  inventory reconciliation, codec checks, old-artifact diagnostics, and execution-test
  reconciliation;
- Remove the path in which ResourceKey generates control dependencies from variable names;
- Scheduler worker count, shared ready queue, and cooperative time slices do not enter language
  semantics.

### AOT

- Shared-library calls use ordinary Call/CallDyn;
- All call families share result adoption;
- Generic Drop and typed destruction replace ref-specific instructions;
- Spawn sugar and the library task API share the minimal task ABI;
- Unsupported dynamic shapes are rejected with a source location at build time and do not fall back
  to the VM.

Retirement or retention of the RC in String/Bytes, closure environments, and Vec/Dict must be proven
by subsequent work items and must not be counted as artificial savings from “removing ref.”

## 12. Documentation Refactoring Checklist

| Category                      | Paths and Current Evidence                                                                                                                                                                                                              | Work Item and Objective                                                                                                                                                                                                   |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ownership and type RFCs       | `accepted/009a`'s borrow DAG, `ref default_str`, and old spawn links; `accepted/011`'s ref Dup, automatic Rc/Arc, and reasons for omitting Send/Sync; `accepted/027`'s ref terminology                                                  | C1/D1 add TaskScope provenance, path mutual exclusion, and close; switch to generic Dup/Drop and cross-task capability. The borrow DAG enters K                                                                           |
| Parallel RFCs                 | `accepted/008`'s static DAG, Rc/Arc, and cycle strategy; `accepted/010`'s ordinary-block dependency ordering; `review/032`'s ExecutionPlan, reads/writes/resource_vars, and SpawnFromList                                               | D1/F1 switch to ordinary evaluation, a unified spawn shape, and TaskScope/Future; verify the runtime against the current fixed worker/ready queue/cooperative yield and do not retain unimplemented scheduling promises   |
| Execution and FFI RFCs        | `accepted/018`'s ref fat pointers, RC instructions, static spawn, and resource serialization; `accepted/026`'s use of `.drop` to identify resources and automatically serialize them                                                    | E1/E2/F1/F2 switch to ordinary Call/CallDyn, generic Dup/Drop, typed access, and the minimal ABI; borrowed Ref and internal RC are retained                                                                               |
| Diagnostic RFCs and text      | `accepted/013`'s E2029; `proof/verdict.rs`, `util/diagnostic/codes/e2xxx.rs`, and spawn-ref cycle entries in six locales                                                                                                                | After the producer is withdrawn, retain the code number and never reuse it; in the same commit, reconcile the code table, six locales, tests, and RFC lifecycle. Error-code pages are generated at build time             |
| Conditional RFCs              | `010a`'s upstream wording; draft `002`'s resource serialization; `034`'s ref presentation; `011c`/`027b`/`027c`'s q/certificate/relation specifications; `039` and `architecture/02`'s phase model                                      | Update wiring only when the corresponding work advances; `impl ≡ ref`, `total_ref`, the reference implementation, and borrowed Ref retain their original meaning                                                          |
| SPEC concurrency              | `reference/language-spec/concurrency.md` still contains ordinary-block dependency ordering, non-cross-task borrows, automatic Rc/Arc, denial of spawn while, resource-name serialization, and the old runtime grammar                   | D1/F1/E1/G0 rewrite the entire document around a unified spawn shape, the capture matrix, scoped borrows, TaskScope/Future, submission-order results/first error, and close                                               |
| SPEC types, syntax, and FFI   | `syntax.md`'s RefExpr/keyword and shared write-back; `type-system.md`'s ref Dup, cycle strategy, and borrowing restrictions; `ffi.md`'s automatic resource serialization                                                                | C1/D1/E1/F1 rewrite these around ValueCopy/Move/Dup/scoped borrows and typed access; top-level initialization dependency order and the `ref_data = &value` borrow are retained                                            |
| Standard-library reference    | `reference/stdlib/weak.md`'s ref/Arc and upgrade gaps; the module overviews in `stdlib/index.md` and `language-spec/stdlib.md`; task links in `concurrent.md`/`net.md`                                                                  | C2 documents formal strong/weak handles, Some/None, control blocks, and atomic upgrade; after D1, update the task API to match actual exports. Handle generated and hand-written sections separately                      |
| Development contracts         | `architecture/01`'s 17 obligations; `architecture/03`'s version and equivalence criteria; `llvm-aot-execution.md`'s old layout/RC/ExecutionPlan; `verification.md`'s ref/spawn resources; formatter `types.md`'s ref rules              | C1/D1/E2/F2/G0 synchronize obligation fields, versions, layout, ordinary calls, task ABI, result/error ordering, Drop counts, and parent-path restoration; retain Γ isolation negative cases                              |
| Tutorials and guides          | `tutorial/advanced/ownership`, `getting-started`, and `tutorial/index.md`; `guide/language-overview.md`'s ref/spawn; the keyword table in `reference/index.md`                                                                          | C2/D1/G0 use the formal library API and real capture, result, and close examples; distinguish the absence of global GC pauses from concrete reclamation costs                                                             |
| Current narrative             | `explanation/manifesto.md`, `manifesto-wtf.md`, and `2006-born-language-design.md`; `docs/src/index.md`'s DAG/compile-time safety promises; the ref replacement and synchronization concepts in `tests/yaoxiang/99-demos/COMPARISON.md` | G0 updates library sharing, generic cross-task capability, Future, and explicit synchronization; preserve the style and historical generational narrative while removing unverifiable cost and cognitive promises         |
| README                        | The root `README.md`'s ref/automatic Rc-Arc; the corresponding English content in `docs/gh/README.en.md`                                                                                                                                | C2/G0 synchronize library sharing and accurate cost terminology separately; `docs/gh` is not covered by docs auto-translate                                                                                               |
| Corpus and direct-drive tests | Seven ref corpus cases, `spawn_capture_standard.yx` implicit write-back, and spawn environment/VM/runtime/bytecode/driver/ownership/unsafe/W1003 tests                                                                                  | Migrate according to test intent; split into positive Move/library-sharing cases and negative ordinary-container conflict cases; retain unsafe, W1003, hard dependency, Γ isolation, and generic opcode criteria          |
| Tooling and generation chain  | `src/std/gen_docs.rs`/`gen_interfaces.rs`, code-tables, `check-obligations.py`, `test-gate-census.py`, and `check-docs-truth.py` ref word lists, LSP, bindgen, and VSCode tmLanguage                                                    | C1/C2/E1/E2 update authoritative sources before generation; checker word lists follow lexer updates; generated sections, census tables, TRACKING, English mirrors, and error-code pages follow their respective workflows |

The retention whitelist includes `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, the
RFC-009a DAG, generic Drop/ReleasePlan, the internal RC of String/Bytes and containers, git ref, the
`ref_data` borrowing variable, `impl ≡ ref`, `total_ref`, `refactor`, LSP references, and module
cycle references. Generic rule files and historical text under deprecated/rejected/archive/blog are
not rewritten.

## 13. Testing, Baselines, and Compatibility Gates

Every implementation work item must answer at least the following:

1. What clause or failure history provides the basis?
2. What is the red criterion on the pre-fix revision?
3. Which correct replacement implementation still passes?
4. Are both the producer and consumer directly driven?
5. Are there probes for similar unfixed paths?
6. Are unsupported shapes rejected with a source location?
7. Does the external behavior of a previously compliant program change?

There are 18 directly affected baseline snapshots: 12 spawn cases under
`src/middle/ir/tests/snapshots/` for `tests/yaoxiang/04-concurrency/`; `closure_concurrency`,
`compare_concurrency`, and `spawn_pipeline` under `99-demos/`; `05-ownership/ref_shared` and
`02-type-system/sum-types/option`; and `src/std/tests/weak_ops.snap`. Five contain RcNew. The
remaining borrowed Ref snapshots are retained.

`tests/baselines/corpus-parity.jsonl` and `examples/corpus_probe.rs` contain concurrent
modifications and must be merged against the current working tree and manually reviewed before
regeneration.

The following must be reconciled in the same commit:

- IR snapshots;
- Corpus-difference baselines;
- The TypeCheckResult and Driver obligation inventories;
- The opcode single source, bytecode version, and boundary inventory;
- Diagnostic code tables and locales;
- Test resource profiles and test census;
- The AOT equivalence ledger.

Red tests must not be deleted merely to turn them green. Legacy tests may be retired only after the
relevant clause has been revoked and replacement coverage has been established, according to the
test-retirement process.

## 14. Three Ledgers for Net Reduction

The 30% figure is only a hypothesis to be verified. Final measurement must cover the entire declared
subsystem closure, including every new destination.

### Deletion Ledger D

Record pure deletions with no successor. Each item must include evidence of zero producers, zero
consumers, or clause revocation.

### Replacement Ledger R

Record both the old and new implementations. Moving, renaming, or shifting logic to another layer
does not count as a net deletion. Every new file is included in the new-implementation line count.

### Retention Ledger K

Record the reason for retention and its guard tests. Borrowed Ref, generic Drop, the proof kernel,
runtime primitives, and safety tests must not be removed to reach the target ratio.

### Initial Ledger

The initial ledger registers items by symbol and responsibility. D records implementation fragments
with no successor. Both ends of a replacement capability enter R. A single host file may place
different fragments under D, R, and K. Corresponding commits use a unified count and
`git diff --numstat` to settle line counts. Each legacy hunk is assigned to only one primary ledger;
cross-item references indicate dependencies only. New lines are counted once under R, and R items
are not directly added to D.

| Ledger | Item                                           | Current Evidence and Carrier                                                                                                                                                                                                                                                                                               | Settlement Condition or Retention Rationale                                                                                                                                                                     | Work Item  |
| ------ | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| D      | Language-level `ref` syntax and AST shapes     | `KwRef`, `Expr::Ref`, dedicated parser/formatter/sema branches, and ref entries in bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage                                                                                                                                                                         | After clause revocation, the old syntax has no successor; ordinary-identifier use of `ref` is covered separately                                                                                                | E1         |
| D      | Zero-production RC/Weak channels               | `ArcClone`/`ArcDrop` have no IR producers; `WeakNew`/`WeakUpgrade` have no IR or translator encoders                                                                                                                                                                                                                       | Delete the relevant IR/opcode/codec/VM fragments using zero-production evidence; active RcNew/ArcNew and native Weak enter R separately                                                                         | E2         |
| D      | Scheduling groups with no execution consumer   | `ExecutionPlan.groups`, `TaskGroup`, and static topological grouping                                                                                                                                                                                                                                                       | groups appear only in normalization and analysis tests, and the Future protocol has no successor for this data structure                                                                                        | F1         |
| D      | Legacy cycle promises and diagnostics          | Type-system task-local silence, cross-task lint, RFC-008's cycle strategy, the old “will not leak” narrative in manifesto-wtf, and the E2029 lifecycle                                                                                                                                                                     | Revoke the old promises and retire their producers, text, and locales; retain the code number permanently without reuse. The graph code is settled under R's capture and cycle-strategy migration               | E1, G0     |
| R      | Ref construction and active RC channels        | `generate_ref_expr_ir`, the IR/opcode/codec/VM paths for `RcNew`/`ArcNew`, `Arc(T)`, `MonoType::is_arc`/`classify_mono`, and `RuntimeValue::Arc`, `ValueType::Arc`, `into_arc`, plus Arc's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumption arms                                       | The standard-library shared handle, generic Dup/Drop, and trusted ABI are all included on both the old and new sides                                                                                            | C1, C2, E2 |
| R      | Ref escape and cycle graph                     | `ref_vars`, `inside_spawn`, `current_spawn_refs`, `field_assignments`, `escaped_refs`, `spawn_ref_graph`, `ref_holds_ref`, `detect_spawn_cycle`, `detect_cycle_dfs`, the return bits of `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt`, and the wiring from orchestration to TypeCheckResult | Generic capture facts, Weak/region cycle strategies, and the new obligation table all enter the ledger                                                                                                          | C2, D1, E1 |
| R      | Active Weak library path                       | The `std.weak` native implementation, `RuntimeValue::Weak`, `ValueType::Weak`, `from_arc_into_weak`, `upgrade`, `Option(Arc(T))`, plus Weak's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumption arms; Arc appears only as a dependency reference                                        | The new library Weak, Some/None, control-block lifecycle, and atomic-upgrade protocol all enter the ledger; unencoded opcodes are settled only under D                                                          | C2, E2     |
| R      | Variable-name dependency edges                 | `build_execution_plan`, `ExecutionPlan.task_deps`, and the bytecode dependency table                                                                                                                                                                                                                                       | Future reads, ordinary evaluation, and explicit synchronization all enter both sides of the ledger; groups are settled only under D                                                                             | D1, F1     |
| R      | Resource markers and resource control edges    | Resource trait, `ResourceKey`, `TaskMeta.resources`, `resource_last`, `control_deps`, `dependents_control`, `remaining_control`, `CallNative::ffi`, plus `TaskStatus::Cancelling` and cancellation/ready/reachability branches                                                                                             | Library access, mutual exclusion, synchronization, and explicit result dependencies all enter the ledger; cover Embedded rejection, ready/reachability, and resource tests                                      | D1, F1     |
| R      | Dedicated `SpawnFromList` channel              | The lower, IR, bytecode, and VM list-closure paths                                                                                                                                                                                                                                                                         | Ordered TaskScope/Future results replace the old implementation; F1 separately settles the opcodes, version, old artifacts, and tests                                                                           | F1         |
| R      | Async representation and dependency sources    | `RuntimeValue::Async`, `AsyncState`, `make_async_pending`, `force_value_in_place/clone`, and `deps_from_args`                                                                                                                                                                                                              | Migrate uniformly to Future state, reading, and result protocols; proof dependencies arise only from Future reads                                                                                               | D1, F1     |
| R      | Spawn syntax and execution                     | `Expr::Spawn`, `Expr::SpawnFor`, lowering, and VM task closures                                                                                                                                                                                                                                                            | RFC-032's unified syntax, explicit environment, TaskScope/Future, and close all enter the ledger; legacy `Instruction::Spawn`/`SPAWN` are removed after TaskScope/Future lands and are separately settled by F1 | D1, F1     |
| R      | AOT ownership-fact sources                     | `OwnedValueRule`, distributed call-result adoption, and ScalarType special cases                                                                                                                                                                                                                                           | Type-driven Dup/Drop and unified result adoption across all call families replace these; B0 is settled independently                                                                                            | B0, C1, F2 |
| R      | Native structured tasks                        | LLVM currently rejects Spawn with a source location                                                                                                                                                                                                                                                                        | The task ABI, environment ownership, return and error encoding constitute the new replacement surface                                                                                                           | F2         |
| R      | Documentation, corpus, and generated artifacts | RFC/SPEC material, seven `ref` keyword corpus cases, spawn snapshots, and obligation and opcode tables                                                                                                                                                                                                                     | Record both migration and regeneration; English mirrors and generated tables follow their workflows                                                                                                             | E1, G0     |
| K      | Borrowing and liveness proofs                  | `&T`, `&mut T`, `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `ref_bindings`, `last_created_token`, the ordinary-borrow branch of `classify_var`, and the RFC-009a DAG                                                                                                                                                       | Add provenance, TaskScope, and close wiring while retaining borrowing-proof capabilities                                                                                                                        | C1, D1     |
| K      | Proof kernel and refinement evidence           | `evidence_ref`, `refined_*`, and the Kernel/certificate pipeline                                                                                                                                                                                                                                                           | Continue to provide fail-closed verifiable proofs and do not participate in textual deletion                                                                                                                    | C1         |
| K      | Generic destruction and RAII                   | Drop, Release, liveness analysis, scope exits, and recursive field destruction                                                                                                                                                                                                                                             | Serve as the common foundation for library-type resource settlement                                                                                                                                             | C1, C2     |
| K      | AOT local-reclamation representation           | The 32B object header, non-atomic RC, destroy slot, and `YX_RC_TRACE`                                                                                                                                                                                                                                                      | Serve String, closure environments, Vec/Dict, and heap Struct; cross-task atomic capability is built separately                                                                                                 | C1, F2     |
| K      | VM local representation                        | String=`Arc<str>`, Bytes=`Arc<[u8]>`, and `Handle=Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                                   | Measure separately from AOT layout; continue to serve VM String, Bytes, List/Dict, and other runtime values                                                                                                     | C1, C2     |
| K      | Layout and optimization                        | Flat Tuple/Enum values in the current AOT support set, Struct `layout.flat`, Perceus/FBIP, and reuse/CoW                                                                                                                                                                                                                   | Retain existing layout and optimization objectives; correct documentation according to the current ScalarType/llvm_type                                                                                         | F2, G0     |
| K      | Generic closure environments                   | `SynthEnv`, `capture_operand`, MakeClosure/LoadUpvalue, and creation-point upvalue types                                                                                                                                                                                                                                   | Expand into typed capture facts shared by ordinary Lambda, spawn sugar, and the library task API                                                                                                                | C1, D1     |
| K      | Scheduler implementation                       | TaskId/TaskOutcome, explicit hard dependencies, fixed workers, shared ready queue, cooperative time slices, and cycle/fairness checks                                                                                                                                                                                      | Contract only language semantics; generic runtime capabilities continue to serve TaskScope                                                                                                                      | D1, F1     |
| K      | Format-safety checks                           | The `.42` same-version check and old-version rejection mechanism                                                                                                                                                                                                                                                           | Retain version-boundary checks; each opcode change gets a separate version bump and an old-artifact rebuild diagnostic                                                                                          | E2, F1     |
| K      | Generic diagnostics and serialization          | E0018 for other keywords, the permanent non-reuse record for E2029, borrowed `MonoType::Ref=49`, Borrow/Release type round trips, and the opcode single-source and decode gates                                                                                                                                            | Retire only ref-specific expectations; generic diagnostics and format checks remain effective                                                                                                                   | E1, E2     |
| K      | Safety criteria                                | Borrowing, Drop, dictionary/list reclamation, VM/AOT equivalence, and negative tests                                                                                                                                                                                                                                       | Migrate or add guards according to the relevant clause; do not delete them to reduce the line count                                                                                                             | All        |

### Reporting Basis

- Production code uses a unified count of nonempty, non-comment lines;
- Tests and documentation are reported separately;
- Counts are reconciled with `git diff --numstat`;
- The net change in all production code under `src/` is also published;
- A final conclusion is issued only after replacement implementations, migrations, and removal of
  old paths are all complete.

If the result is below 30%, the hypothesis has not been established, and the deletion scope must not
be expanded.

## 15. Current Dashboard

- [x] The overall architecture Issue and joint revision scope have been established: #640;
- [x] The implementation plan and documentation authority boundary have been established;
- [x] A0 has completed the producer/consumer and metrics baseline;
- [x] B0 has completed independent memory-safety red/green evidence;
- [x] RFC-009 and RFC-024 have been revised in place;
- [ ] C1 generic types, proofs, and resource ABI have passed review;
- [ ] C2 local Shared/Weak vertical slice has passed;
- [ ] D1 task scope and capture matrix have passed;
- [ ] E1/E2 removal of ref and legacy execution channels is complete;
- [ ] F1/F2 final parallel and AOT cleanup is complete;
- [ ] G0 documentation, compatibility, and net-reduction closeout is complete.

## 16. Follow-Up Library-Design Work Items

The following matters are decided in their corresponding implementation Issues and do not block the
start of this plan:

- Ergonomic syntax for Future reads and waiting;
- Path splitting for scoped mutable borrows and restoration after join;
- Ownership of optional scoped regions, escape promotion, and centralized destruction;
- Bytecode version migration and diagnostics for old artifacts;
- Library export boundaries for wasm, targets without OS threads, and targets without AOT.

## References

- [Issue #640: Overall Decision, Evidence, and Alternatives](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009: Ownership Model](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024: Concurrency Model](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Evaluation and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018: LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT Execution Plan](./llvm-aot-execution.md)
- [Verification Core Design](./verification.md)

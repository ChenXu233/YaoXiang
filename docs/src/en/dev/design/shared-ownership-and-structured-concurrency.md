---
title: 'Standard Library Shared Ownership and Structured Concurrency Migration Plan'
description:
  'Work breakdown for Issue #640: standard-library shared ownership, structured spawn, AOT/IR
  retirement, compatibility, and net-reduction metrics'
---

# Standard Library Shared Ownership and Structured Concurrency Migration Plan

> **Status**: RFC-009 and RFC-024 have been revised, A0 and B0 are complete, and C1 is under
> implementation. **Overarching decision and evidence**:
> [Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640).  
> **Baseline revision**: `6471ef9461615110734aad300f6dfbd85bba151b`.

This is an implementation plan for contributors. It specifies only the work breakdown, dependencies,
acceptance criteria, and metrics. Language semantics are carried by the existing RFCs after in-place
revision; this document is not a second authority on ownership or concurrency.

## 1. Goals

This plan migrates shared ownership and task strategy from language-specific mechanisms to ordinary
standard-library types while retaining intuitive syntax:

- Remove language-level `ref` while retaining phase-one `&T`/`&mut T`;
- Confirm the sharing strategy once at the type or construction site, then perform Dup/Drop
  automatically according to the type;
- Provide sharing, Weak, regions, and cycle strategies through the standard library;
- Have type signatures directly carry resource, access, and cross-task capabilities;
- Retain syntax sugar such as `spawn {}` and `spawn for`, while unifying the underlying task scope
  and result protocol;
- Remove variable-name-based scheduling DAGs, automatic serial execution by resource name, and
  dedicated language-level RC channels;
- Allow AOT to consume generic types, proofs, calls, and Drop facts without reconstructing ownership
  semantics.

## 2. Non-Goals

This round does not include the following:

- Immediately turning `&T`/`&mut T` into ordinary library types;
- Requiring a complete Π/Σ kernel before permitting the first shared-library prototype;
- Removing the proof kernel, generic Drop, borrow liveness graph, or memory-safety tests;
- Replacing proofs with bare `Unsat`, `Unproven`, or automatic runtime checks;
- Treating the internal RC of String/Bytes, closure environments, and Vec/Dict as the same removal
  item as language-level ref;
- Requiring users to rewrite `spawn for` as par_map. Library entry points may be fallback targets,
  but they do not replace the intuitive sugar;
- Promising that all sharing and cycles can be statically reclaimed at compile time;
- Using “net reduction of 30%” as a reason to remove correct mechanisms or tests.

## 3. Terminology and Authority Boundaries

- **Shared handle**: An ownership handle in the standard library with public copy, access, and
  destruction contracts. `Shared` is only a working name.
- **Task scope**: A library protocol that guarantees child tasks do not exceed an agreed scope and
  performs join when closed. `TaskScope` is only the name of this protocol responsibility.
- **Task result**: A library type representing task readiness, reading, results, and errors.
  `Future` is only the name of this protocol responsibility.
- **Cross-task capability**: A generic type constraint that determines whether a value can cross a
  task boundary. The type-system work item will determine its formal name.
- **Access path**: A compile-time fact used to distinguish variables, fields, and derived borrow
  sources.

The formal module and function names for TaskScope and Future will be determined by the subsequent
library design; the public naming of the shared types is covered in §7.

The order of semantic changes is fixed as follows:

1. RFC-009 and RFC-024;
2. RFC-009a, RFC-011, and RFC-027;
3. RFC-008, RFC-032, RFC-010, RFC-026, and RFC-018;
4. SPEC, development contracts, standard-library reference, and user documentation;
5. Generators, translation workflows, and tracking tables.

If an implementation document conflicts with an RFC, stop implementation and verify the authority
chain. Do not invent separate semantics in a backend.

## 4. Overall Work Breakdown

| Work Item | Content                                                                   | Dependencies       | Exit Criteria                                                                                                           |
| --------- | ------------------------------------------------------------------------- | ------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| A0        | Decisions, documentation mapping, and metrics baseline                    | This plan and #640 | Scope and the delete/replace/retain ledgers and compatibility criteria are complete                                     |
| B0        | Independent safety fixes for ordinary Call, CallDyn, and owned dead defs  | None               | Red criteria on the unfixed revision, green criteria on the current revision, and O0/O2 and VM comparisons are complete |
| C1        | Generic types, Dup/Drop lowering, and trusted resource ABI                | A0                 | No special cases for concrete shared type names; proof failures fail closed; the ABI has positive and negative cases    |
| C2        | End-to-end local Shared/Weak vertical slice                               | C1                 | The complete type→IR→VM/AOT path passes; unknown forms are rejected                                                     |
| D1        | Generic capture facts, task scope, and result protocol                    | C1                 | The capture matrix, join, errors, and task capabilities all have positive and negative cases                            |
| E1        | Legacy corpus migration and language-level ref removal                    | C2, D1             | Migration coverage is complete; there are no producers of the old syntax or `escaped_refs`                              |
| E2        | Removal of legacy RC/Weak IR, bytecode, and VM surfaces                   | E1                 | The bytecode version is bumped, old artifacts are rejected, and opcode and obligation gates are reconciled              |
| F1        | Retirement of implicit scheduling DAGs and resource-name serial execution | D1                 | Future/result dependencies have a single source; there are no language-specific ExecutionPlan or ResourceKey paths      |
| F2        | AOT support for generic library calls and structured tasks                | C2, D1, B0         | VM/O0/O2 are equivalent within the declared support set; unsupported forms are rejected with source locations           |
| G0        | Closure of documentation, compatibility, and net-reduction work           | E2, F1, F2         | All work items are finalized, with no outstanding ledger or documentation debt                                          |

B0 and A0 may proceed in parallel. The VM and AOT adaptations for C2 may be constructed separately,
but Shared must not be claimed to have dual-backend support before C2 passes overall acceptance. D1
need not wait for the AOT portion of C2.

## 5. A0: Decisions, Evidence, and Baseline

A0 establishes only the plan and reconciliation. It does not change language behavior.

### 5.1 Baseline and Measurement Scope

The baseline is `6471ef9461615110734aad300f6dfbd85bba151b`. Measurement reads only Git-tracked files
at that revision. Code statistics count nonblank, noncomment lines; Markdown statistics count
nonblank lines.

| Category              | File Count |   Lines | Paths and Rules                                                                                                                                     |
| --------------------- | ---------: | ------: | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Production code       |        398 | 132,666 | Rust, C, C headers, and YX under `src/`, excluding `src/**/tests/`                                                                                  |
| Tests                 |        974 |  92,910 | `tests/` and `src/**/tests/`; all test code under `src/` accounts for 68,499 lines, and standalone tests in the repository account for 24,411 lines |
| All `src/` code       |          — | 201,165 | All production and test code under the above extensions, as a secondary metric against relocation                                                   |
| Markdown source       |        193 |  47,810 | Tracked Markdown, excluding English mirrors and generated artifacts                                                                                 |
| Artifacts and mirrors |        450 |  90,407 | `docs/src/en/`, IR snapshots, corpus baselines, and generated obligation and census tables                                                          |

Legacy inline tests in production code are measured with their host file and ultimately attributed
by diff. Tests and documentation are not included in the denominator for production-code net
reduction.

Symbol and keyword scans provide the following candidate capacities. Some groups share files, so
final settlement uses the D/R/K ledgers in §14 and the actual diff to avoid double-counting.

| Scan Group                             | File Count | Host-File Capacity (Lines) | Purpose                                                                                                        |
| -------------------------------------- | ---------: | -------------------------: | -------------------------------------------------------------------------------------------------------------- |
| `ref` frontend and escape channels     |         32 |                     19,409 | Locate syntax, semantics, formatting, and LSP wiring                                                           |
| RC/Weak IR, bytecode, and VM           |         22 |                      8,648 | Locate dedicated instructions, opcodes, execution, and tests                                                   |
| spawn scheduling and resource channels |         40 |                     14,296 | Locate task decomposition, ExecutionPlan, ResourceKey, and corpora                                             |
| AOT ownership and reclamation          |          6 |                     28,362 | Locate analysis, code generation, runtime.c, and native integration tests                                      |
| Union of migration candidates          |         82 |                     60,640 | Serve as the file list for subsequent symbol-level review                                                      |
| Borrowing and proof retention scan     |        117 |                     71,226 | Identify retained surfaces such as `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `evidence_ref`, and `refined_*` |

### 5.2 User-Visible Migration Table

| Current Form                                                                                                              | Target Form                                                                                                                                                                                                                                                                                                 | Migration and Acceptance                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `value = ref input`, with the compiler selecting Rc/Arc                                                                   | Select a standard-library sharing strategy at construction or in the type declaration                                                                                                                                                                                                                       | C2 verifies that construction, assignment, argument passing, return, and aggregation all perform Dup/Drop according to the type                                                                                                                                                                                                                    |
| `Arc(T)` and `Option(Arc(T))` type annotations                                                                            | Use the selected shared handle and its upgrade-result type                                                                                                                                                                                                                                                  | Migrate `option.yx`, `option_annotation_mismatch_err.yx`, and `ref_shared.yx`, retaining positive and negative generic-matching cases                                                                                                                                                                                                              |
| `weak.new` / `weak.upgrade`                                                                                               | Weak observes a shared handle; upgrade returns Some/None                                                                                                                                                                                                                                                    | `weak_ops.yx` covers live upgrade, None after release, a live control block, and atomic-upgrade races                                                                                                                                                                                                                                              |
| `shared = ref data`, followed by capture in spawn                                                                         | Construct a shared handle with the required cross-task capability and capture that handle binding                                                                                                                                                                                                           | Rewrite `spawn_ref.yx` so the task actually captures `shared`; add result-value assertions to `compare_concurrency.yx`                                                                                                                                                                                                                             |
| Ordinary Struct/List/Dict implicitly written back through spawn                                                           | Use a library type with a public mutable-access and synchronization contract                                                                                                                                                                                                                                | Add a positive Move-capture case, a positive shared-write-back case, and a negative ordinary-container conflict case                                                                                                                                                                                                                               |
| FilePath, HttpUrl, DBUrl, and Console subject to automatic serial execution by resource name                              | Use sequential evaluation, Future dependencies, Mutex, Channel, or a library synchronization contract                                                                                                                                                                                                       | Cover mutually exclusive path admission, read/write conflict diagnostics, and explicit synchronization result ordering                                                                                                                                                                                                                             |
| Results of `spawn for`                                                                                                    | TaskScope collects Future results in input order                                                                                                                                                                                                                                                            | Add non-Void result and partial-failure cases; replace the current VM path that discards results with the new protocol                                                                                                                                                                                                                             |
| `spawn while`                                                                                                             | New form from RFC-032; collect results in iteration order, including zero iterations; evaluate the condition sequentially in the parent scope; close waits for all submitted tasks and propagates the first error in submission order; read the corresponding Future when a prior result or error is needed | Add cross-iteration submission, explicit waiting, condition-error, and close tests; result collection in old RFC 9469 is undefined, `?` stops subsequent iterations, and errors without `?` are swallowed while execution continues, so migration expresses these separately through a conditional Future read/`?` and explicit task-body handling |
| Errors in spawn blocks/iterations                                                                                         | Close waits for all tasks and propagates the first error in submission order                                                                                                                                                                                                                                | Cover joining remaining tasks after a failure, result Drop, condition errors, and early returns                                                                                                                                                                                                                                                    |
| `ref` used as a reserved keyword                                                                                          | `ref` becomes an ordinary identifier                                                                                                                                                                                                                                                                        | Retire the old diagnostic criterion in `ref_keyword_bug.yx` and cover the new behavior with an ordinary binding case                                                                                                                                                                                                                               |
| type-system task silence, cross-task lint, RFC-008 cycle strategy, and the old “will not leak” narrative in manifesto-wtf | Use Weak, a region satisfying ownership and escape contracts, or a dedicated cycle strategy                                                                                                                                                                                                                 | Cover strong-cycle lifetimes, Weak breaking a cycle, and centralized destruction when the region closes                                                                                                                                                                                                                                            |
| Bytecode containing legacy RC/Weak opcodes                                                                                | Use the new bytecode version and ordinary library-call encoding                                                                                                                                                                                                                                             | E2 raises VERSION from 5 to 6 and verifies diagnostics for old artifacts, the 79→73 opcode inventory, and codec boundaries                                                                                                                                                                                                                         |
| Task instructions containing legacy Spawn/SpawnFromList                                                                   | After TaskScope/Future lands, remove legacy Spawn and SpawnFromList and transfer responsibility to ordinary Call/CallDyn and the minimal task ABI                                                                                                                                                           | Bump the version and register the opcode inventory, codec, old-artifact diagnostics, and execution tests separately for each instruction change                                                                                                                                                                                                    |

Affected documentation is listed in §12, and the initial delete, replace, and retain ledgers are in
§14. The producer/consumer tables identify the path and symbols where each item of evidence resides.

### 5.3 Ownership-Mechanism Producers/Consumers

| Mechanism                                      | Producer                                                                                                                                 | Consumer and Current Evidence                                                                                                                                                                                                                                                               | Migration Destination                                                                                                                                                                                                             |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ref` lexical structure, syntax, and AST       | `KwRef` in `lexer/state.rs` and `tokens.rs`; `Expr::Ref` produced by `parser/pratt/nud.rs`                                               | `ast/mod.rs`, formatter, sema inference/refinement/ownership/termination/dead_code/semantic_tokens, spawn placement, and lower query/expr all consume the dedicated variant                                                                                                                 | E1 removes the dedicated branches; `ref_keyword_bug.yx` switches to the ordinary-identifier criterion                                                                                                                             |
| ref types and escape facts                     | inference generates `MonoType::Generic Arc`; `layers/ownership.rs` maintains `ref_vars`, `escaped_refs`, and `spawn_ref_graph`           | `checker/orchestration.rs` writes `TypeCheckResult.escaped_refs`, `driver/obligations.rs` records obligations, and `lower/expr/reference.rs` selects RcNew/ArcNew. Escaped records contain shared binding names, lowering queries the source name, and all five current snapshots use RcNew | C1/C2 replace this with typed capture; E1 synchronizes obligations, diagnostics, and corpora                                                                                                                                      |
| RC IR and execution                            | `lower/expr/reference.rs` produces `RcNew`/`ArcNew`; `middle/ir/ir.rs` defines four RC variants                                          | `codegen/translator.rs`, bytecode mod/opcode/decode, and VM `exec_arc` consume them. Both VM New forms call `RuntimeValue::into_arc`. `ArcClone` and `ArcDrop` have no IR producers                                                                                                         | C2 replaces them with library types and ordinary calls; E2 removes the dedicated channels                                                                                                                                         |
| Weak live paths and dead opcodes               | The `std.weak` native directly produces `RuntimeValue::Weak` and Arc results                                                             | `WeakNew`/`WeakUpgrade` exist only in BytecodeInstr/opcode/decode/VM, are listed in `EXPECTED_UNENCODED`, and have no IR variants or translator encoders. The native corpus does not depend on these two opcodes                                                                            | C2 migrates the native library path and all Weak tests; E2 reclaims unencoded opcodes. The native path cannot be treated as a zero-producer deletion                                                                              |
| Obligations, diagnostics, and tooling surfaces | `Obligation::EscapedRefs`, E2029 proof verdicts/code tables/locales; bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage     | Driver has 17 obligations, LSP has 17 keywords and 24 total completions; opcodes and documentation tables also require mechanical reconciliation                                                                                                                                            | E1/E2 reduce these to 16, 16, and 23 respectively. Obligation tests use other samples; E0018 continues to serve other keywords. Bindgen permits ordinary `ref` identifiers, and the grammar is synchronously generated            |
| Arc/Weak type special cases and serialization  | `mono.rs::is_arc/is_weak/type_name`, `TraitData::satisfies`, and `ownership.rs::classify_mono`; in `.42`, type number Arc=45 and Weak=46 | Dup is currently assigned by type name. Borrowed `MonoType::Ref=49` belongs to a separate channel. `is_weak`, `ValueType::Ref`, and `RuntimeValue::is_arc` are zero-consumer candidates                                                                                                     | C1 switches to an ordinary generic library type and generic Dup registration. The new serialization contract determines 45/46, while 49 is retained. Zero-consumer candidates are rechecked against the public API before removal |
| Borrowing and existing internal RC             | `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, and the RC of String/Bytes, closure environments, and Vec/Dict               | These belong to a different production chain from `Expr::Ref` and RcNew/ArcNew                                                                                                                                                                                                              | All enter K. Review them by symbol without lexical deletion                                                                                                                                                                       |

`spawn_ref_graph` is reset at the start of every function but checked at the end of the module, so
the current graph retains only the last checked function. SpawnFor does not build a graph, and field
writes cover only specific assignment shapes. These paths enter R under capture and cycle-strategy
migration. E2029 is retired under D, while generic borrowing proofs remain in place.

### 5.4 Parallel-Mechanism Producers/Consumers

| Mechanism                       | Producer                                                                                                                                                           | Consumer and Current Evidence                                                                                                                                                                                                                                                                                                      | Migration Destination                                                                                                                                                                                      |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dedicated spawn AST             | `parse_spawn` accepts only block/for and produces `Expr::Spawn{body:Block}` and `Expr::SpawnFor`                                                                   | formatter, placement, inference, refinement, ownership, dead_code, termination, semantic_tokens, existential, and lower free-var/query/expr consume them. `spawn while/if/expr` currently have no entry point                                                                                                                      | RFC-032 unifies these as `Spawn{body:Expr}`, retains block/for source forms, and adds the new forms. First revoke its legacy ExecutionPlan, reads/writes/resource_vars, and retained SpawnFromList clauses |
| Static scheduling analysis      | `spawn/analysis.rs` collects reads/writes/resource_vars by variable name, and `build_execution_plan` generates RAW/WAW and same-name resource edges                | `lower/expr/spawn.rs` and `lower/loops.rs` consume them. `ExecutionPlan.groups` is used only for normalization and analysis tests; at runtime, a separate graph is built from TaskMeta                                                                                                                                             | F1 removes the scheduling DAG. The generic environment, Future, and explicit dependencies take over                                                                                                        |
| Capture and results             | `lower/expr/spawn.rs` constructs SynthEnv from reads; `lower/loops.rs` collects closures sequentially; `dispatch.rs` lowers spawn for to List(T)                   | Both VM SpawnFromList branches discard results. Ordinary Spawn writes back to the closure register. `spawn_for.yx` does not read results, and the snapshot still has a disconnect between result type and closure return type                                                                                                      | D1 unifies the typed environment and Future results; add non-Void, input-order, partial-failure, and result-Drop tests                                                                                     |
| Static and dynamic dependencies | `ExecutionPlan.task_deps` passes through translator/decode into the VM; `executor.rs::deps_from_args` then discovers dependencies from Async arguments/environment | `ops/call.rs` merges the two kinds of TaskId. Internal Async is currently forced immediately. `Frame::push_spawn_group` has no production callers, records do not form nonempty groups, Return joins are usually empty, and actual waiting occurs in the Spawn arm                                                                 | D1/F1 unify these into Future reads and close. The library API, spawn sugar, and nested returns share one set of proofs                                                                                    |
| Resource control edges          | `resource_vars`/`task_resources` produce ResourceKey; Standard `CallNative` also produces a fixed `ffi` key                                                        | `TaskMeta.resources` forms control edges through `resource_last`, `control_deps`, `dependents_control`, and `remaining_control`, driving cancellation, readiness, and reachability. Embedded rejects deps/resources. Spawn for creates a table only for one item, so the second and subsequent tasks cannot read the resource item | F1 removes resource-name control edges and migrates FFI and runtime resource tests. Library synchronization and explicit result dependencies take over                                                     |
| Generic runtime foundation      | The VM creates TaskId/TaskOutcome, TaskMeta.hard deps, workers, and a queue                                                                                        | The runtime provides explicit dependencies, errors, cancellation, cycle detection, fairness, fixed workers, a shared ready queue, and cooperative time slices                                                                                                                                                                      | K retains these generic capabilities. TaskScope determines language-level join, error selection, and result release                                                                                        |

### 5.5 VM/AOT Differences and Trusted-ABI Baseline

| Topic               | Baseline Facts                                                                                                                                                                                                            | A0 Conclusion                                                                                                                                                                            |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Objects and layout  | `runtime.c::YxObjectHeader` is 32B and contains refcount/kind/size/destroy; retain/release are non-atomic. In the current AOT support set, Tuple/Enum are flat values, while Struct layout is determined by `layout.flat` | The existing object header enters K; `llvm-aot-execution.md` corrects the layout description according to the current `ScalarType`/`llvm_type`                                           |
| AOT ownership facts | `OwnedValueRule` special-cases ScalarType; Perceus/FBIP cover only restricted forms; ordinary call-result ownership adoption is scattered. `OwnedValueRule::Shared` is an internal category, not the library Shared       | R replaces this with generic type contracts and unified call-result ownership adoption; the underlying RC, reuse/CoW, and `YX_RC_TRACE` enter K                                          |
| ref and Spawn       | LLVM analysis rejects unsupported instructions with source locations. There are no RcNew/ArcNew or Spawn emission arms and no VM fallback                                                                                 | Removing ref does not remove ready-made AOT capabilities. Native support for Shared and structured tasks enters R in full                                                                |
| Drop criteria       | VM Drop/Release/ArcDrop are all NOPs, and Rust value lifetimes handle reclamation; AOT Drop corresponds to actual RC settlement                                                                                           | At least one C2 criterion must penetrate AOT allocation, release, and final destruction, with VM results used for behavioral comparison                                                  |
| Binary contract     | The VM uses boxed RuntimeValue/Rust Arc, while AOT uses `{ptr,len}`, `{fnptr,envptr}`, and `payload-32`; CallDyn with `dst=None` also degrades to Void                                                                    | The new ABI explicitly declares environment ownership, return types, results, errors, and task dependencies. The existing extern-C marshaling does not constitute a Shared/Task contract |

Documentation containing uncommitted modifications must be merged from the current working tree. Do
not overwrite concurrent work through checkout, formatters, or generators.

## 6. B0: Independent Memory-Safety Fixes

B0 addresses existing AOT ownership-consumption defects and does not undertake new-architecture
migration.

### Baseline Gaps and Independent Criteria

The following are the results of a baseline static audit. When B0 is implemented, first run the red
criteria on the unfixed revision. `tests/integration/native_aot.rs` uses O0/O2 and VM comparisons. A
synthetic case with exactly one owned allocation requires `(alloc, free, live) = (1, 1, 0)`.

| Path                                    | Current Gap                                                                                                            | Independent Fixture                                                                                                                    |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| direct Call `dst=None`                  | The direct-call branch in `codegen.rs` bypasses `write_call_result`                                                    | Ordinary functions return String/Vec respectively; verify the return ABI and exactly one release                                       |
| direct Call owned dead SSA              | `analysis.rs` records `dead_owned_call_results`, but the direct-emission branch does not consume them                  | The `make()` expression statement and synthetic `dst=Some`, zero-use, no-Drop cases each cover String/Vec                              |
| CallDyn `dst=None`                      | `destination_scalar_type(None)` is fixed to Void, and result release is not integrated                                 | A closure returns String/Vec through a function value; `llvm/tests/codegen.rs` asserts that the indirect ABI preserves the return type |
| CallDyn owned dead SSA                  | The analysis arm does not record these results, and the emission arm does not invoke unified result ownership adoption | The closure-call expression statement and synthetic zero-use/no-Drop cases each cover String/Vec                                       |
| Non-Call owned dead def                 | `lower/release.rs` explicitly excludes dead defs with no users                                                         | Directly drive String Add, AllocArray, MakeClosure, NewTuple, and CreateVariant, checking recursive release counts                     |
| Borrowing and non-owning negative cases | Identical types do not imply identical ownership                                                                       | Cover LoadIndex, `borrowed_values`, and dead VariantPayload to prevent over-release                                                    |

Existing fixes remain in place: dictionary self-reference overwrite and result ownership adoption
for list.get/list.set/list.pop/append.
`test_native_dict_overwrite_from_own_string_value_is_memory_safe`,
`test_native_discarded_list_get_string_is_released`,
`test_native_discarded_list_vec_results_are_released`, and
`test_native_discarded_list_append_vec_result_is_released` already cover the corresponding paths.
Equivalent guards may be added for set/pop, but these must not be reported as new unverified
defects.

### Acceptance

- Every defect first turns red on the unfixed revision;
- A discarded result from an ordinary function or closure returning String/Vec is released exactly
  once;
- O0/O2 and VM results agree;
- No dedicated backdoor is reserved for Shared;
- This work item is committed and reverted independently.

### Review Conclusion and Residual Boundaries

An independent second review passed: 15 B0 regressions, 17 guards, 121 LLVM unit tests, fmt, clippy,
fast, and the B0-only census. Unknown incoming edges for an owning Phi are rejected with a source
location. Multiple Void Ret instructions and discarded results from cross-block mutation are settled
separately by Ret instruction index. Recursive release of a Vec(String) container and its elements
has O0/O2 evidence.

The current batch of evidence does not cover the following forms, which require separate decisions
in subsequent work:

- Discarded FBIP concatenation chains, VariantPayload flowing into dead Tuple/Enum, and dead
  NewDict/CreateStruct;
- Generic Struct with `dst=None`, which remains explicitly unsupported;
- After-mutation, for which only same-block definitions are currently guaranteed, while cross-block
  mutation-only forms without a discarded Ret are not covered;
- `dropped_values`, which remains a whole-function conservative gate and does not cover the
  path-sensitive combination of an explicit Drop on one branch and a discarded Ret on another.

## 7. C1: Generic Types and Trusted Resource ABI

### Types and Lowering

C1 must separate value-use count and resource operations into two orthogonal dimensions:

- Move/Dup/ValueCopy determines how a value is used;
- Copy, retain, release, and destroy determine how resources are settled.

A type implementation provides the specific Dup behavior. The compiler invokes only generic Dup/Drop
lowering routines and does not recognize concrete names such as Shared, Rc, or Arc. In the baseline,
IR `Dup` is translated to a NOP; C1 must establish real library copy calls and release wiring.

Dup/Drop may be ordinary YX functions or native implementations. Implicit invocation follows public
signature, effect, failure, and termination contracts and uses the ordinary function type-checking
and proof entry points. There is no Dup-specific pure-function checker. When necessary facts are
missing, it returns `Unproven`.

### Decided Public Contracts

- The public type names are `std.ownership.LocalShared(T)`, `std.ownership.AtomicShared(T)`, and
  `std.ownership.Weak(S)`, with Weak upgrade returning `Option(S)`;
- The cross-task capability is named `TaskSafe` and is derived recursively from primitives,
  aggregate payloads, and closure environments. LocalShared cannot cross tasks; AtomicShared
  requires a TaskSafe payload and either read-only access or a synchronization contract;
- Implicit Dup does not return Result. OOM during safe construction is a fatal failure, Weak uses
  None to indicate that the value has been released, and task creation uses a separate SpawnError;
- The VM's LocalShared uses a genuine non-atomic Rc control block, separate from AtomicShared. Task
  boundaries are protected by both type and runtime checks.

### Proof and Call Contracts

- A returned borrow must record which parameter it derives from;
- A write must invalidate old assumptions along the affected access paths;
- A branch merge retains only facts that hold on every path;
- Loops and early returns must settle the same ownership facts;
- Cross-module calls depend only on exported type signatures and do not inspect implementation
  bodies.

New resource paths accept only structural proofs or certificates checked by the kernel. Migration of
the behavior of existing legacy proof paths is handled separately and is not changed
opportunistically in this plan.

### Trusted ABI

The minimum ABI required by the standard library covers only:

- Allocation and release;
- Construction, copying, reading, and destruction of shared handles;
- Atomic shared operations;
- Weak downgrade and upgrade;
- Task creation, waiting, result delivery, and error propagation.

Native/unsafe implementations are trust boundaries. Caller-side proofs do not replace auditing and
testing of ABI implementations.

### Implementation Slices and Integration

- C1A has used internal test handles to validate type contracts, cross-module exports, ordinary
  Call, and Consume/Borrow facts, and has passed independent review. The generic lifetime proper and
  execution chain, closure upvalue, global, dead SSA, and user Drop at wrapped/liveness back edges
  still lack dedicated direct-drive tests;
- C1B has delivered the genuine non-atomic Rc/Weak foundation for `std.ownership.LocalShared` and
  task-value isolation, and has passed independent review. A root-live Weak has no strong owner in
  the graph, and a construction-time strong Arc back edge remains explicitly rejected. Heap uses
  per-node snapshots, and production task wiring remains under D1. Its TypeVar snapshots and test
  census are regenerated together during integration;
- C1C has delivered the AtomicShared/Atomic Weak VM native foundation and passed independent review.
  Task/Future primitives and AOT integration are implemented after C1A is closed. Synchronized
  mutable payloads, root-live Weak without a strong owner in the graph, and construction-time strong
  Arc back edges remain explicitly rejected;
- B0 exclusively owns return ownership adoption and dead-result release for the legacy call
  families. C1 adds only parameter consumption and new-type call facts, avoiding two result-release
  systems in the same function;
- C1 is complete only when type contracts, direct and dynamic calls, Rc/Weak, the task ABI,
  fail-closed behavior, and cross-backend evidence are all in place. Passing the first test handle
  represents only completion of a slice.

## 8. C2: Shared/Weak Vertical Slice

The first slice covers only non-escaping local sharing. Cross-task sharing, strong cycles, escaping
borrows, and optional region allocation are expanded in later slices.

### Positive Coverage

- Construction, assignment, argument passing, return, and Phi;
- Closure environments and Struct fields;
- Branches, loops, and early returns;
- Destruction of the last holder exactly once;
- Weak upgrades successfully while live and returns None after release;
- Weak breaks an executable bidirectional-reference example.

### Negative Coverage

- Continued use of a borrow after its owner is moved or released;
- Accessing the value in Weak's None branch;
- Unsupported cross-task, escaping, or region forms;
- Mismatched copy, release, and destruction counts.

The VM's no-op Drop cannot serve as reclamation evidence. At least one criterion must penetrate AOT
allocation, release, and final destruction.

## 9. D1: Structured Tasks and Capture Proofs

### Retained Syntax Responsibilities

- `spawn {}` creates a structured task scope;
- `spawn for` expresses parallel iteration;
- The syntax sugar generates an explicit task environment;
- Joining occurs when the scope closes;
- Common waiting and result boilerplate can be eliminated by the sugar.

Ordinary Lambdas continue to prohibit implicit capture. The spawn sugar and the library task API
must share one environment and task-capability proof.

### Capture Matrix

| Form                    | Acceptance Requirement                                                                           |
| ----------------------- | ------------------------------------------------------------------------------------------------ |
| Move value              | Ownership moves into the task, and the source path becomes unreadable afterward                  |
| Library shared value    | The type has the required Dup and cross-task capabilities; each holder performs Drop separately  |
| Read-only scoped borrow | It does not outlive the task scope, and the parent task has ended before writing again           |
| Mutable scoped borrow   | Access paths do not overlap; the form remains rejected until proof support lands                 |
| Task result             | Readiness, reading, errors, and escape are represented by the result type                        |
| Unprovable form         | Rejection includes a source location; no automatic shared type or serial execution is introduced |

Ordinary Struct/List/Dict must not form language-core implicit shared write-back through spawn.
Shared write-back requires a library type with a public contract.

### Join and Errors

- All child tasks must be awaited before closing the task scope;
- Error priority follows the public rules revised by RFC-024;
- Failure paths still join remaining tasks and destroy the scope;
- Nested scopes inherit capture facts and do not create mutually invisible resource blind spots.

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
  shared values, and escaped_refs samples in Driver obligation tests;
- Bindgen `sanitize_ident`, LSP completion, and VSCode tmLanguage;
- Executable examples in tutorials, README files, and the current specification.

When migrating `spawn_ref`, the task must actually capture the shared value. Merely constructing a
shared value without capturing it does not provide evidence for the new path. `compare_concurrency`
must strengthen `assert(true)` into result-value assertions. E1 reconciles `Obligation::ALL` from 17
items to 16, LSP keywords from 17 to 16, and total completions from 24 to 23.

### Then Remove

- `KwRef` and `Expr::Ref`;
- ref-specific parser, formatter, semantic-traversal, and completion branches;
- `ref_vars`, `escaped_refs`, `spawn_ref_graph`, and their corresponding cross-stage obligations;
- The IR and execution channels for `RcNew`, `ArcNew`, `ArcClone`, and `ArcDrop`;
- Weak-specific bytecode paths that no longer have producers.

`Type::Ref`, `MonoType::Ref`, `PtrFromRef`, and ordinary borrowing/Release remain.

The legacy RC instructions have real producers. E2 reclaims the six `RcNew`, `ArcNew`, `ArcClone`,
`ArcDrop`, `WeakNew`, and `WeakUpgrade` opcodes. The `check-boundary.py` inventory changes from 79
to 73, and `file::VERSION` in `.42` changes from 5 to 6. The two Weak entries in
`EXPECTED_UNENCODED` are removed synchronously, version tests change from 4/5 to 5/6, and readers
diagnose old versions as requiring a rebuild. Legacy opcodes must not be interpreted silently. The
`std.weak` native path and corresponding runtime tests are retained under the new library path.

## 11. F1/F2: Final Parallelism and AOT Cleanup

### Parallelism

- Remove the static scheduling DAG that generates RAW/WAW edges from variable-name sets;
- Remove ExecutionPlan's authority over scheduling in shared IR;
- Unify the dynamic sources of task-result dependencies;
- After TaskScope/Future lands, remove the legacy `Instruction::Spawn`/`BytecodeInstr::Spawn` and
  `SpawnFromList`, with ordinary Call/CallDyn and the minimal task ABI taking over;
- For each group of Spawn instruction changes, separately perform the `.42` version bump, opcode
  inventory reconciliation, codec verification, old-artifact diagnostics, and execution tests;
- Remove the path in which ResourceKey generates control dependencies from variable names;
- Scheduler worker count, shared ready queue, and cooperative time slices do not become language
  semantics.

### AOT

- Shared-library calls use ordinary Call/CallDyn;
- All call families share result ownership adoption;
- Generic Drop and type-specific destruction replace ref-specific instructions;
- Spawn sugar and the library task API share the minimal task ABI;
- Unsupported dynamic forms are rejected at build time with source locations and do not fall back to
  the VM.

Retirement or retention of the RC of String/Bytes, closure environments, and Vec/Dict must be proved
by separate work items and must not be counted as false code savings from “removing ref.”

## 12. Documentation Migration Checklist

| Category                       | Paths and Current Evidence                                                                                                                                                                                                                          | Work Item and Goal                                                                                                                                                                                                        |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ownership and type RFCs        | The borrow DAG, `ref default_str`, and legacy spawn links in `accepted/009a`; ref Dup, automatic Rc/Arc, and the rationale for omitting Send/Sync in `accepted/011`; ref terminology in `accepted/027`                                              | C1/D1 add the TaskScope source, path exclusion, and close. Replace with generic Dup/Drop and cross-task capabilities. The borrow DAG enters K                                                                             |
| Parallelism RFCs               | The static DAG, Rc/Arc, and cycle strategy in `accepted/008`; ordinary-block dependency ordering in `accepted/010`; ExecutionPlan, reads/writes/resource_vars, and SpawnFromList in `review/032`                                                    | D1/F1 switch to ordinary evaluation, a unified spawn shape, and TaskScope/Future. Verify the runtime against the current fixed worker/ready queue/coop yield behavior and do not retain unimplemented scheduling promises |
| Execution and FFI RFCs         | The ref fat pointer, RC instructions, static spawn, and resource serialization in `accepted/018`; resource identification by `.drop` and automatic serialization in `accepted/026`                                                                  | E1/E2/F1/F2 switch to ordinary Call/CallDyn, generic Dup/Drop, typed access, and the minimal ABI. Borrowed Ref and internal RC remain                                                                                     |
| Diagnostic RFCs and copy       | E2029 in `accepted/013`; spawn-ref cycle entries in `proof/verdict.rs`, `util/diagnostic/codes/e2xxx.rs`, and six locales                                                                                                                           | After revoking the producer, retain the code number permanently and never reuse it. In the same commit, reconcile the code tables, six locales, tests, and RFC lifecycle. The error-code page is generated at build time  |
| Conditional RFCs               | Upstream wording in `010a`; resource serialization and ref presentation in draft `002` and `034`; q/certificate/relation specifications in `011c`/`027b`/`027c`; phase models in `039` and `architecture/02`                                        | Update wiring only when the corresponding work advances. `impl ≡ ref`, `total_ref`, the reference implementation, and borrowed Ref retain their original meaning                                                          |
| SPEC concurrency               | The entire `reference/language-spec/concurrency.md` still contains ordinary-block dependency ordering, restrictions on borrowing across tasks, automatic Rc/Arc, denial of spawn while, resource-name serialization, and the legacy runtime grammar | D1/F1/E1/G0 rewrite the entire document around a unified spawn shape, capture matrix, scoped borrowing, TaskScope/Future, submission-order results/first error, and close                                                 |
| SPEC types, syntax, and FFI    | RefExpr/keywords and shared write-back in `syntax.md`; ref Dup, cycle strategy, and borrowing restrictions in `type-system.md`; automatic resource serialization in `ffi.md`                                                                        | C1/D1/E1/F1 rewrite these around ValueCopy/Move/Dup/scoped borrowing and typed access. Top-level initialization dependency ordering and the `ref_data = &value` borrowing form remain                                     |
| Standard-library reference     | ref/Arc and upgrade gaps in `reference/stdlib/weak.md`; module overviews in `stdlib/index.md` and `language-spec/stdlib.md`; task links in `concurrent.md`/`net.md`                                                                                 | C2 defines formal strong and weak handles, Some/None, control blocks, and atomic upgrade. After D1, update the task API to match actual exports. Process generated and handwritten sections separately                    |
| Development contracts          | The 17 obligations in `architecture/01`; version and equivalence criteria in `architecture/03`; legacy layout/RC/ExecutionPlan in `llvm-aot-execution.md`; ref/spawn resources in `verification.md`; ref rules in formatter `types.md`              | C1/D1/E2/F2/G0 synchronize obligation fields, versions, layout, ordinary calls, task ABI, result/error order, Drop counts, and parent-path restoration. Γ-isolation negative cases remain                                 |
| Tutorials and guides           | `tutorial/advanced/ownership`, `getting-started`, and `tutorial/index.md`; ref/spawn in `guide/language-overview.md`; the keyword table in `reference/index.md`                                                                                     | C2/D1/G0 use the formal library API, real capture, and result/close examples. Distinguish the absence of global GC pauses from specific reclamation costs                                                                 |
| Current narrative              | `explanation/manifesto.md`, `manifesto-wtf.md`, and `2006-born-language-design.md`; DAG/compile-time safety promises in `docs/src/index.md`; the ref-replacement synchronization concept in `tests/yaoxiang/99-demos/COMPARISON.md`                 | G0 updates library sharing, generic cross-task capabilities, Future, and explicit synchronization. Preserve the style and historical-generation narrative while removing unprovable cost and cognitive-load promises      |
| README                         | ref/automatic Rc-Arc in the root `README.md`; corresponding content in `docs/gh/README.en.md`                                                                                                                                                       | C2/G0 synchronize library sharing and accurate cost claims respectively. `docs/gh` is outside the docs auto-translation coverage                                                                                          |
| Corpora and direct-drive tests | Seven ref corpora, implicit write-back in `spawn_capture_standard.yx`, and spawn env/VM/runtime/bytecode/driver/ownership/unsafe/W1003 tests                                                                                                        | Migrate according to test intent. Split into Move/library-shared positive cases and ordinary-container conflict negative cases. Preserve unsafe, W1003, hard dependency, Γ isolation, and generic opcode criteria         |
| Tooling and generation chain   | `src/std/gen_docs.rs`/`gen_interfaces.rs`, code-tables, `check-obligations.py`, `test-gate-census.py`, and the ref vocabulary, LSP, bindgen, and VSCode tmLanguage references in `check-docs-truth.py`                                              | C1/C2/E1/E2 change authoritative sources before generation. Checker vocabularies follow the lexer. Generated sections, census tables, TRACKING, English mirrors, and error-code pages each follow their own workflow      |

The retention whitelist includes `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, the
RFC-009a DAG, generic Drop/ReleasePlan, String/Bytes and container-internal RC, as well as git ref,
the `ref_data` borrowing variable, `impl ≡ ref`, `total_ref`, `refactor`, LSP references, and module
cycle references. Generic rule files and historical text in deprecated/rejected/archive/blog are not
rewritten.

## 13. Testing, Baseline, and Compatibility Gates

Every implementation work item must answer at least the following:

1. What clause or pathology is the basis?
2. What is the red criterion on the unfixed revision?
3. Which correct replacement implementation still passes?
4. Are both the producer and consumer driven directly?
5. Is there a probe for analogous unfixed paths?
6. Are unsupported forms rejected with source locations?
7. Does this change the externally observable behavior of previously compliant programs?

There are 18 directly affected baseline snapshots: 12 spawn cases under
`src/middle/ir/tests/snapshots/` and `tests/yaoxiang/04-concurrency/`; `closure_concurrency`,
`compare_concurrency`, and `spawn_pipeline` under `99-demos/`; and `05-ownership/ref_shared`,
`02-type-system/sum-types/option`, and `src/std/tests/weak_ops.snap`. Five contain RcNew. The
remaining borrowed Ref snapshots remain in place.

`tests/baselines/corpus-parity.jsonl` and `examples/corpus_probe.rs` contain concurrent
modifications and must be merged from the current working tree and manually reviewed before
regeneration.

The following must be reconciled in the same commit:

- IR snapshots;
- Corpus differential baselines;
- TypeCheckResult and Driver obligation inventories;
- The opcode single source, bytecode version, and boundary inventory;
- Diagnostic code tables and locales;
- Test resource profiles and the test census;
- The AOT equivalence ledger.

Red tests must not be deleted to make the suite green. Legacy tests may be retired only after their
clauses are revoked and replacement coverage is in place, following the test-retirement process.

## 14. Three Net-Reduction Ledgers

The 30% figure is a hypothesis to be validated. Final measurement must cover the entire declared
subsystem closure, including every new destination.

### Deletion Ledger D

Record pure deletions with no successor. Attach zero-producer, zero-consumer, or clause-revocation
evidence to every item.

### Replacement Ledger R

Record both the old and new implementations. Moving, renaming, or relocating logic to another layer
does not count as a net deletion. Every new file enters the new-implementation line count.

### Retention Ledger K

Record the reason for retention and the guarding tests. Borrowing Ref, generic Drop, the proof
kernel, runtime primitives, and safety tests must not be removed to reach the target ratio.

### Initial Ledger

The initial ledger registers items by symbol and responsibility. D records implementation fragments
with no successor. Both ends of replacement capabilities enter R. A single host file may contain
different fragments classified as D, R, or K. Corresponding commits use a unified count and settle
line counts with `git diff --numstat`. Each old hunk is assigned to only one primary ledger; a
cross-item reference indicates only a dependency. New lines are counted only once in R, and R items
are not directly added to D.

| Ledger | Item                                         | Current Evidence and Carrier                                                                                                                                                                                                                                                                                         | Settlement Condition or Retention Reason                                                                                                                                                                  | Work Item  |
| ------ | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| D      | Language-level `ref` syntax and AST shape    | `KwRef`, `Expr::Ref`, parser/formatter/sema-specific branches, and ref entries in bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage                                                                                                                                                                    | After the clause is revoked, the legacy syntax has no successor. Ordinary-identifier cases cover `ref` separately                                                                                         | E1         |
| D      | Zero-production RC/Weak channels             | `ArcClone`/`ArcDrop` have no IR producers; `WeakNew`/`WeakUpgrade` have no IR or translator encoder                                                                                                                                                                                                                  | Delete the corresponding IR/opcode/codec/VM fragments using zero-producer evidence. Active RcNew/ArcNew and native Weak enter R separately                                                                | E2         |
| D      | Scheduling groups with no execution consumer | `ExecutionPlan.groups`, `TaskGroup`, and static topological grouping                                                                                                                                                                                                                                                 | Groups appear only in normalization and analysis tests, and the Future protocol has no successor data structure                                                                                           | F1         |
| D      | Legacy cycle promises and diagnostics        | Task silence in type-system, cross-task lint, RFC-008 cycle strategy, the old “will not leak” narrative in manifesto-wtf, and the E2029 lifecycle                                                                                                                                                                    | Revoke legacy promises and retire their producers, copy, and locales. Retain the code number permanently without reuse. Graph code is settled under R's capture and cycle-strategy migration              | E1, G0     |
| R      | ref construction and active RC channels      | `generate_ref_expr_ir`, the IR/opcode/codec/VM for `RcNew`/`ArcNew`, `Arc(T)`, `MonoType::is_arc`/`classify_mono`, `RuntimeValue::Arc`, `ValueType::Arc`, `into_arc`, and Arc's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms                                               | Standard-library shared handles, generic Dup/Drop, and the trusted ABI are counted on both the old and new sides                                                                                          | C1, C2, E2 |
| R      | ref escape and cycle graphs                  | `ref_vars`, `inside_spawn`, `current_spawn_refs`, `field_assignments`, `escaped_refs`, `spawn_ref_graph`, `ref_holds_ref`, `detect_spawn_cycle`, `detect_cycle_dfs`, and the return bits and orchestration-to-TypeCheckResult wiring in `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt` | Generic capture facts, Weak/region cycle strategies, and the new obligation table are all recorded                                                                                                        | C2, D1, E1 |
| R      | Active Weak library path                     | The `std.weak` native, `RuntimeValue::Weak`, `ValueType::Weak`, `from_arc_into_weak`, `upgrade`, `Option(Arc(T))`, and Weak's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms; Arc appears only as a dependency reference                                                     | The new library Weak, Some/None, control-block lifetime, and atomic-upgrade protocol are all recorded. Unencoded opcodes are settled only under D                                                         | C2, E2     |
| R      | Variable-name dependency edges               | `build_execution_plan`, `ExecutionPlan.task_deps`, and the bytecode dependency table                                                                                                                                                                                                                                 | Future reads, ordinary evaluation, and explicit synchronization are counted on both the old and new sides. Groups are settled only under D                                                                | D1, F1     |
| R      | Resource markers and resource control edges  | The Resource trait, `ResourceKey`, `TaskMeta.resources`, `resource_last`, `control_deps`, `dependents_control`, `remaining_control`, `CallNative::ffi`, and `TaskStatus::Cancelling` with its cancellation/ready/reachability branches                                                                               | Library access, mutual exclusion, synchronization, and explicit result dependencies are all recorded. Cover Embedded rejection, ready/reachability, and resource tests                                    | D1, F1     |
| R      | Dedicated `SpawnFromList` channel            | The list-closure path in lower, IR, bytecode, and VM                                                                                                                                                                                                                                                                 | Ordered results from TaskScope/Future replace the legacy implementation. F1 separately settles opcodes, versions, old artifacts, and tests                                                                | F1         |
| R      | Async representation and dependency sources  | `RuntimeValue::Async`, `AsyncState`, `make_async_pending`, `force_value_in_place/clone`, and `deps_from_args`                                                                                                                                                                                                        | Migrate uniformly to Future state, reading, and result protocols. Proof dependencies arise only from Future reads                                                                                         | D1, F1     |
| R      | spawn syntax and execution                   | `Expr::Spawn`, `Expr::SpawnFor`, lowering, and VM task closures                                                                                                                                                                                                                                                      | RFC-032 syntax, explicit environments, TaskScope/Future, and close are all recorded. Legacy `Instruction::Spawn`/`SPAWN` are removed after TaskScope/Future lands, with F1 separately settling the format | D1, F1     |
| R      | Sources of AOT ownership facts               | `OwnedValueRule`, scattered call-result ownership adoption, and ScalarType special cases                                                                                                                                                                                                                             | Type-driven Dup/Drop and unified result ownership adoption across all call families are used. B0 is settled separately                                                                                    | B0, C1, F2 |
| R      | Native structured tasks                      | LLVM currently rejects Spawn with a source location                                                                                                                                                                                                                                                                  | The Task ABI, environment ownership, and return/error encoding constitute the new replacement surface                                                                                                     | F2         |
| R      | Documentation, corpora, and artifacts        | RFC/SPEC documents, seven `ref` keyword corpora, spawn snapshots, and obligation and opcode tables                                                                                                                                                                                                                   | Record both migration and regeneration. English mirrors and generated tables follow their own workflows                                                                                                   | E1, G0     |
| K      | Borrowing and liveness proofs                | `&T`, `&mut T`, `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `ref_bindings`, `last_created_token`, the ordinary-borrow branch of `classify_var`, and the RFC-009a DAG                                                                                                                                                 | Add source, TaskScope, and close wiring while retaining borrowing-proof capabilities                                                                                                                      | C1, D1     |
| K      | Proof kernel and refinement evidence         | `evidence_ref`, `refined_*`, and the Kernel/certificate pipeline                                                                                                                                                                                                                                                     | Continue to provide fail-closed verifiable proofs and do not participate in lexical deletion                                                                                                              | C1         |
| K      | Generic destruction and RAII                 | Drop, Release, liveness analysis, scope exits, and recursive field destruction                                                                                                                                                                                                                                       | Serve as the common foundation for library-type resource settlement                                                                                                                                       | C1, C2     |
| K      | AOT local reclamation representation         | The 32B object header, non-atomic RC, destroy slots, and `YX_RC_TRACE`                                                                                                                                                                                                                                               | Serve String, closure environments, Vec/Dict, and heap Structs. Cross-task atomic capabilities are built separately                                                                                       | C1, F2     |
| K      | VM local representation                      | String=`Arc<str>`, Bytes=`Arc<[u8]>`, Handle=`Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                                 | Measure separately from AOT layout and continue serving VM String, Bytes, List/Dict, and other runtime values                                                                                             | C1, C2     |
| K      | Layout and optimization                      | Flat Tuple/Enum values in the current AOT support set, Struct `layout.flat`, Perceus/FBIP, and reuse/CoW                                                                                                                                                                                                             | Retain existing layout and optimization goals while correcting documentation according to the current ScalarType/llvm_type                                                                                | F2, G0     |
| K      | Generic closure environments                 | `SynthEnv`, `capture_operand`, MakeClosure/LoadUpvalue, and the upvalue type at the creation point                                                                                                                                                                                                                   | Expand into typed capture facts shared by ordinary Lambdas, spawn sugar, and the library task API                                                                                                         | C1, D1     |
| K      | Scheduler implementation                     | TaskId/TaskOutcome, explicit hard dependencies, fixed workers, a shared ready queue, cooperative time slices, and cycle/fairness checks                                                                                                                                                                              | Contract only the language semantics while generic runtime capabilities continue serving TaskScope                                                                                                        | D1, F1     |
| K      | Format-safety checks                         | Same-version validation and old-version rejection in `.42`                                                                                                                                                                                                                                                           | Retain version-boundary checks. Each opcode change is versioned separately and provides an old-artifact rebuild diagnostic                                                                                | E2, F1     |
| K      | Generic diagnostics and serialization        | E0018 for other keywords, the permanent non-reuse record for E2029, borrowed `MonoType::Ref=49`, Borrow/Release type round trips, and the opcode single source and decode gate                                                                                                                                       | Retire only ref-specific expectations while generic diagnostics and format checks remain in force                                                                                                         | E1, E2     |
| K      | Safety criteria                              | Borrowing, Drop, dictionary/list reclamation, VM/AOT equivalence, and negative tests                                                                                                                                                                                                                                 | Migrate or add guards according to the relevant clauses; do not remove them to reduce line counts                                                                                                         | All        |

### Reporting Scope

- Production code uses a unified count of nonblank, noncomment lines;
- Tests and documentation are reported separately;
- Counts are reconciled against `git diff --numstat`;
- The net change to all production code under `src/` is also published;
- A final conclusion is issued only after replacement implementations, migrations, and legacy-path
  removals are complete.

If the 30% target is not reached, the conclusion is that the hypothesis has not held. The deletion
scope is not expanded.

## 15. Current Dashboard

- [x] The overarching architecture Issue and joint revision scope have been established: #640;
- [x] The implementation plan and documentation authority boundaries have been established;
- [x] A0 has completed the producer/consumer analysis and metrics baseline;
- [x] B0 has completed independent memory-safety red/green evidence;
- [x] RFC-009 and RFC-024 have completed in-place revisions;
- [ ] C1 generic types, proofs, and resource ABI have passed review;
- [ ] C2 local Shared/Weak vertical slice has passed;
- [ ] D1 task scope and capture matrix have passed;
- [ ] E1/E2 have completed ref and legacy execution-channel removal;
- [ ] F1/F2 have completed final parallelism and AOT cleanup;
- [ ] G0 has completed documentation, compatibility, and net-reduction closure.

## 16. Subsequent Library-Design Work Items

The following items are decided in their corresponding implementation Issues and do not block the
start of this plan:

- Intuitive syntax for Future reads and waiting sugar;
- Path splitting and join restoration for mutable scoped borrows;
- Ownership, escape promotion, and centralized destruction for optional scoped regions;
- Bytecode version migration and diagnostics for old artifacts;
- Library-export boundaries for wasm, OS-thread-free, and AOT-free targets.

## References

- [Issue #640: Overarching Decision, Evidence, and Alternatives](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009: Ownership Model](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024: Concurrency Model](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018: LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT Execution Plan](./llvm-aot-execution.md)
- [Verification Core Design](./verification.md)

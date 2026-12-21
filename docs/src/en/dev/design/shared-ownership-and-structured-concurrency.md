---
title: 'Standard Library Shared Ownership and Structured Concurrency Migration Plan'
description:
  'Implementation breakdown for Issue #640: libraryization of shared ownership, structured spawn,
  AOT/IR retirement, compatibility, and net-reduction metrics'
---

# Standard Library Shared Ownership and Structured Concurrency Migration Plan

> **Status**: RFC-009 and RFC-024 have been revised, A0 and B0 are complete, and C1 is under
> implementation. **Overall decision and evidence**:
> [Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640).  
> **Baseline revision**: `6471ef9461615110734aad300f6dfbd85bba151b`.

This is an implementation plan for contributors. It defines only the work breakdown, dependencies,
acceptance criteria, and measurements. Language semantics are governed by in-place revisions to the
existing RFCs and are handled separately; this document is not a second source of authority for
ownership or concurrency.

## 1. Objectives

This plan migrates shared ownership and task policy from language-specific mechanisms to ordinary
standard-library types while retaining intuitive syntax:

- Remove language-level `ref` while retaining first-phase `&T`/`&mut T`;
- Confirm a sharing policy once at the type or construction site, then perform Dup/Drop
  automatically according to the type;
- Have the standard library provide sharing, Weak, region, and cycle policies;
- Have type signatures directly carry resource, access, and cross-task capabilities;
- Retain sugar such as `spawn {}` and `spawn for`, while unifying the underlying task scope and
  result protocol;
- Remove variable-name scheduling DAGs, automatic resource-name serialization, and language-level
  RC-specific channels;
- Allow AOT to consume generic types, proofs, calls, and Drop facts without reconstructing ownership
  semantics.

## 2. Non-goals

This round does not include the following:

- Immediately changing `&T`/`&mut T` into ordinary library types;
- Requiring a complete Π/Σ kernel before allowing the first shared-library prototype;
- Removing the proof kernel, generic Drop, borrow-liveness graphs, or memory-safety tests;
- Replacing proofs with bare `Unsat`, `Unproven`, or automatic runtime checks;
- Conflating the internal RC of String/Bytes, closure environments, or Vec/Dict with language-level
  ref removal;
- Requiring users to rewrite `spawn for` as par_map. A library entry point may serve as a fallback
  target, but it does not replace the intuitive sugar;
- Promising that all sharing relationships and cycles can be reclaimed statically at compile time;
- Using “net reduction of 30%” as justification for removing correct mechanisms or tests.

## 3. Terminology and Authority Boundaries

- **Shared handle**: An ownership handle in the standard library with public copy, access, and
  destruction contracts. `Shared` is only a working name.
- **Task scope**: A library protocol that ensures child tasks do not exceed the agreed scope and
  performs joins when closed. `TaskScope` is only the name of this protocol responsibility.
- **Task result**: A library type representing task readiness, reading, results, and errors.
  `Future` is only the name of this protocol responsibility.
- **Cross-task capability**: A generic type constraint that determines whether a value may cross a
  task boundary. Its formal name will be determined by the type-system work item.
- **Access path**: A compile-time fact used to distinguish variables, fields, and derived borrow
  sources.

The formal modules and function names for TaskScope and Future will be determined by the subsequent
library design. See §7 for the public naming of shared types.

The semantic modification order is fixed as follows:

1. RFC-009 and RFC-024;
2. RFC-009a, RFC-011, and RFC-027;
3. RFC-008, RFC-032, RFC-010, RFC-026, and RFC-018;
4. SPEC, development contracts, the standard-library reference, and user documentation;
5. Generators, translation workflows, and tracking tables.

If any implementation document conflicts with an RFC, stop implementation and verify the authority
chain. Do not invent alternative semantics in the backend.

## 4. Overall Work Breakdown

| Work Item | Content                                                                  | Dependencies       | Exit Criteria                                                                                                                   |
| --------- | ------------------------------------------------------------------------ | ------------------ | ------------------------------------------------------------------------------------------------------------------------------- |
| A0        | Decisions, documentation mapping, and measurement baseline               | This plan and #640 | Scope and the deletion/replacement/retention ledger and compatibility criteria are complete                                     |
| B0        | Independent safety fixes for ordinary Call, CallDyn, and owned dead defs | None               | Red criteria on the unfixed revision, green criteria on the current fixed revision, and O0/O2-versus-VM comparison are complete |
| C1        | Generic types, Dup/Drop lowering, and trusted resource ABI               | A0                 | No special cases for concrete shared type names; fail closed on proof failure; ABI has positive and negative examples           |
| C2        | Local Shared/Weak vertical slice                                         | C1                 | The full type→IR→VM/AOT chain passes; unknown shapes are rejected                                                               |
| D1        | Generic capture facts, task scope, and result protocol                   | C1                 | The capture matrix, joins, errors, and task capabilities all have positive and negative examples                                |
| E1        | Legacy-corpus migration and language-level ref removal                   | C2, D1             | Migration coverage is complete; there are no producers of the old syntax or `escaped_refs`                                      |
| E2        | Removal of old RC/Weak IR, bytecode, and VM surfaces                     | E1                 | The bytecode version is bumped, old artifacts are rejected, and opcode and obligation inventories are reconciled                |
| F1        | Retirement of implicit scheduling DAGs and resource-name serialization   | D1                 | Future/result dependencies have a single source; there are no language-specific ExecutionPlan or ResourceKey paths              |
| F2        | Generic AOT library calls and structured task support                    | C2, D1, B0         | VM/O0/O2 equivalence holds within the declared supported set; unsupported shapes are rejected with a source location            |
| G0        | Close-out of documentation, compatibility, and net reduction             | E2, F1, F2         | All work items are finalized, with no outstanding work in the ledger or documentation                                           |

B0 and A0 may proceed in parallel. The VM and AOT adaptations for C2 may be implemented separately,
but Shared must not be claimed to have dual-backend support before C2 passes overall acceptance. D1
does not need to wait for the AOT portion of C2.

## 5. A0: Decisions, Evidence, and Baseline

A0 establishes only the plan and reconciliation. It does not change language behavior.

### 5.1 Baseline and Measurement Criteria

The baseline is `6471ef9461615110734aad300f6dfbd85bba151b`. Measurement reads only Git-tracked files
at that revision. Code statistics count non-empty, non-comment lines. Markdown statistics count
non-empty lines.

| Category                        | File Count | Line Count | Paths and Rules                                                                                                                                              |
| ------------------------------- | ---------: | ---------: | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Production code                 |        398 |    132,666 | Rust, C, C headers, and YX under `src/`, excluding `src/**/tests/`                                                                                           |
| Tests                           |        974 |     92,910 | `tests/` and `src/**/tests/`; of these, all test code under `src/` accounts for 68,499 lines and standalone tests in the repository account for 24,411 lines |
| All `src/` code                 |          — |    201,165 | All production and test code under the extensions above, used as an anti-relocation secondary metric                                                         |
| Markdown sources                |        193 |     47,810 | Tracked Markdown, excluding English mirrors and generated artifacts                                                                                          |
| Generated artifacts and mirrors |        450 |     90,407 | `docs/src/en/`, IR snapshots, corpus baselines, and generated obligation and census tables                                                                   |

Legacy inline tests in production code are counted with their host file and attributed according to
the final diff. Tests and documentation are excluded from the denominator for production-code net
reduction.

Symbol and keyword scans provide the following candidate footprints. Some groups share files, so
final settlement uses D/R/K from §14 and the actual diff to avoid double-counting.

| Scan Group                             | File Count | Host-File Footprint (Lines) | Purpose                                                                                                        |
| -------------------------------------- | ---------: | --------------------------: | -------------------------------------------------------------------------------------------------------------- |
| `ref` frontend and escape channels     |         32 |                      19,409 | Locate syntax, semantics, formatting, and LSP wiring                                                           |
| RC/Weak IR, bytecode, and VM           |         22 |                       8,648 | Locate dedicated instructions, opcodes, execution, and tests                                                   |
| spawn scheduling and resource channels |         40 |                      14,296 | Locate task decomposition, ExecutionPlan, ResourceKey, and corpus material                                     |
| AOT ownership and reclamation          |          6 |                      28,362 | Locate analysis, code generation, runtime.c, and native integration tests                                      |
| Union of migration candidates          |         82 |                      60,640 | Provide the file list for subsequent symbol-level review                                                       |
| Borrowing and proof retention scan     |        117 |                      71,226 | Identify retained surfaces such as `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `evidence_ref`, and `refined_*` |

### 5.2 User-Visible Migration Table

| Current Form                                                                                                              | Target Form                                                                                                                                                                                                                                                                                                                        | Migration and Acceptance                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `value = ref input`, with the compiler selecting Rc/Arc                                                                   | Select a standard-library sharing policy at construction or type declaration                                                                                                                                                                                                                                                       | C2 verifies construction, assignment, argument passing, return, and aggregation all perform Dup/Drop according to that type                                                                                                                                                                                                                                          |
| `Arc(T)` and `Option(Arc(T))` type annotations                                                                            | Use the selected shared handle and its upgrade-result type                                                                                                                                                                                                                                                                         | Migrate `option.yx`, `option_annotation_mismatch_err.yx`, and `ref_shared.yx`, retaining positive and negative generic-matching cases                                                                                                                                                                                                                                |
| `weak.new` / `weak.upgrade`                                                                                               | Weak observes the shared handle, and upgrade returns Some/None                                                                                                                                                                                                                                                                     | `weak_ops.yx` covers live upgrade, None after release, control-block liveness, and atomic-upgrade races                                                                                                                                                                                                                                                              |
| `shared = ref data`, followed by capture in spawn                                                                         | Construct a shared handle with the required cross-task capability and capture that handle binding                                                                                                                                                                                                                                  | Rewrite `spawn_ref.yx` so the task actually captures `shared`; add result-value assertions to `compare_concurrency.yx`                                                                                                                                                                                                                                               |
| Ordinary Struct/List/Dict implicitly shared and written back through spawn                                                | Use a library type with public mutable-access and synchronization contracts                                                                                                                                                                                                                                                        | Add a positive Move-capture case, a positive shared-write-back case, and a negative ordinary-container conflict case                                                                                                                                                                                                                                                 |
| FilePath, HttpUrl, DBUrl, and Console automatically serialized by resource name                                           | Use sequential evaluation, Future dependencies, Mutex, Channel, or a library synchronization contract                                                                                                                                                                                                                              | Cover mutually exclusive path admission, read/write conflict diagnostics, and explicit synchronization result ordering                                                                                                                                                                                                                                               |
| Results of `spawn for`                                                                                                    | TaskScope collects Future results in input order                                                                                                                                                                                                                                                                                   | Add non-Void result and partial-failure cases; replace the current VM path that discards results with the new protocol                                                                                                                                                                                                                                               |
| `spawn while`                                                                                                             | New form introduced by RFC-032; collect results in iteration order, including zero iterations; evaluate the condition sequentially in the parent scope; on close, wait for all submitted tasks and propagate the first error in submission order; read the corresponding Future when a prior iteration's result or error is needed | Add cross-iteration submission, explicit waiting, condition-error, and close tests; result collection was undefined in the old RFC 9469, `?` stopped subsequent iterations, and errors without `?` were swallowed while execution continued. During migration, express these respectively through conditional Future read/`?` and explicit handling in the task body |
| Errors in spawn blocks/iterations                                                                                         | On close, wait for all tasks and propagate the first error in submission order                                                                                                                                                                                                                                                     | Cover joins for remaining tasks after a failure, result Drop, condition errors, and early returns                                                                                                                                                                                                                                                                    |
| `ref` as a reserved keyword                                                                                               | `ref` becomes an ordinary identifier                                                                                                                                                                                                                                                                                               | Retire the old diagnostic criterion in `ref_keyword_bug.yx` and cover the new behavior with an ordinary-binding case                                                                                                                                                                                                                                                 |
| type-system's in-task silence, cross-task lint, RFC-008's cycle policy, and manifesto-wtf's old “will not leak” narrative | Use Weak, a region that satisfies ownership and escape contracts, or a dedicated cycle policy                                                                                                                                                                                                                                      | Cover strong-cycle lifetimes, cycle breaking with Weak, and centralized destruction when a region closes                                                                                                                                                                                                                                                             |
| Bytecode containing old RC/Weak opcodes                                                                                   | Use the new bytecode version and ordinary library-call encoding                                                                                                                                                                                                                                                                    | E2 raises VERSION from 5 to 6 and verifies diagnostics for old artifacts, the 79→73 opcode inventory, and codec boundaries                                                                                                                                                                                                                                           |
| Task instructions containing old Spawn/SpawnFromList                                                                      | After TaskScope/Future lands, remove old Spawn and SpawnFromList; ordinary Call/CallDyn and the minimal task ABI take over                                                                                                                                                                                                         | For each instruction change, separately bump the version and register the opcode inventory, codec, old-artifact diagnostics, and execution tests                                                                                                                                                                                                                     |

Affected documentation is listed in §12. The initial deletion, replacement, and retention ledger is
in §14. The producer/consumer table identifies the path and symbol containing each item of evidence.

### 5.3 Ownership Mechanism Producers/Consumers

| Mechanism                                      | Producer                                                                                                                                  | Consumer and Current Evidence                                                                                                                                                                                                                                                                   | Migration Destination                                                                                                                                                                                                                         |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ref` lexing, syntax, and AST                  | `KwRef` in `lexer/state.rs` and `tokens.rs`; `parser/pratt/nud.rs` emits `Expr::Ref`                                                      | `ast/mod.rs`, formatter, sema inference/refinement/ownership/termination/dead_code/semantic_tokens, spawn placement, and lower query/expr all consume the dedicated variant                                                                                                                     | E1 removes dedicated branches; replace the `ref_keyword_bug.yx` criterion with the ordinary-identifier clause                                                                                                                                 |
| ref types and escape facts                     | Inference generates `MonoType::Generic Arc`; `layers/ownership.rs` maintains `ref_vars`, `escaped_refs`, and `spawn_ref_graph`            | `checker/orchestration.rs` writes `TypeCheckResult.escaped_refs`, `driver/obligations.rs` registers obligations, and `lower/expr/reference.rs` selects RcNew/ArcNew. The escaped record stores the shared binding name, lowering queries the source name, and all 5 current snapshots use RcNew | C1/C2 replace these with typed capture; E1 synchronizes obligations, diagnostics, and corpus material                                                                                                                                         |
| RC IR and execution                            | `lower/expr/reference.rs` emits `RcNew`/`ArcNew`; `middle/ir/ir.rs` defines four RC variants                                              | `codegen/translator.rs`, bytecode mod/opcode/decode, and VM `exec_arc` consume them. Both VM New forms call `RuntimeValue::into_arc`. `ArcClone` and `ArcDrop` have no IR producers                                                                                                             | C2 replaces them with library types and ordinary calls; E2 removes the dedicated channels                                                                                                                                                     |
| Weak live path and dead opcodes                | `std.weak` native directly produces `RuntimeValue::Weak` and an Arc result                                                                | `WeakNew`/`WeakUpgrade` exist only in BytecodeInstr/opcode/decode/VM, are listed in `EXPECTED_UNENCODED`, and have no IR variant or translator encoder. The native corpus does not depend on these two opcodes                                                                                  | C2 migrates the native library path and all Weak tests; E2 reclaims unencoded opcodes. The native path must not be treated as zero-production for deletion purposes                                                                           |
| Obligations, diagnostics, and tooling surfaces | `Obligation::EscapedRefs`, E2029's proof verdict/code table/locales; bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage      | The Driver has 17 obligations, the LSP has 17 keywords and 24 completion items in total; the opcode and documentation tables also require mechanical reconciliation                                                                                                                             | E1/E2 change these to 16, 16, and 23 respectively; obligation tests use other examples, while E0018 continues to serve other keywords. Bindgen permits ordinary `ref` identifiers, and the grammar is updated through synchronized generation |
| Arc/Weak type special cases and serialization  | `mono.rs::is_arc/is_weak/type_name`, `TraitData::satisfies`, and `ownership.rs::classify_mono`; in `.42`, type numbers Arc=45 and Weak=46 | Dup is currently granted based on the type name. The borrowed `MonoType::Ref=49` belongs to a separate channel. `is_weak`, `ValueType::Ref`, and `RuntimeValue::is_arc` are zero-consumer candidates                                                                                            | C1 switches to ordinary generic library types and generic Dup registration. The new serialization contract determines 45/46, while 49 is retained. Public APIs are reviewed again before deleting zero-consumer candidates                    |
| Borrowing and existing internal RC             | `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, and the RC of String/Bytes, closure environments, and Vec/Dict                | These belong to production chains separate from `Expr::Ref` and RcNew/ArcNew                                                                                                                                                                                                                    | All are placed in K and checked symbol by symbol, without lexical deletion                                                                                                                                                                    |

`spawn_ref_graph` is reset at the beginning of every function but checked for cycles at the end of a
module, so the current graph retains only the last checked function. SpawnFor does not build a
graph, and field writes cover only specific assignment shapes. These paths enter the R
capture-and-cycle-policy migration. E2029 is retired under D, while generic borrowing proofs are
retained.

### 5.4 Concurrency Mechanism Producers/Consumers

| Mechanism                       | Producer                                                                                                                                                         | Consumer and Current Evidence                                                                                                                                                                                                                                                                                                    | Migration Destination                                                                                                                                                                                              |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| spawn-specific AST              | `parse_spawn` accepts only block/for and emits `Expr::Spawn{body:Block}` and `Expr::SpawnFor`                                                                    | Formatter, placement, inference, refinement, ownership, dead_code, termination, semantic_tokens, existential, and lower free-var/query/expr consume them. There is currently no entry point for `spawn while/if/expr`                                                                                                            | RFC-032 unifies these as `Spawn{body:Expr}`, preserves block/for source forms while adding new shapes, and first withdraws its old clauses concerning ExecutionPlan, reads/writes/resource_vars, and SpawnFromList |
| Static scheduling analysis      | `spawn/analysis.rs` collects reads/writes/resource_vars by variable name, and `build_execution_plan` generates RAW/WAW and same-name resource edges              | `lower/expr/spawn.rs` and `lower/loops.rs` consume the result. `ExecutionPlan.groups` is used only for normalization and analysis tests; at runtime, a separate graph is built from TaskMeta                                                                                                                                     | F1 removes the scheduling DAG. The generic environment, Future, and explicit dependencies take over                                                                                                                |
| Capture and results             | `lower/expr/spawn.rs` uses reads to construct SynthEnv; `lower/loops.rs` collects closure lists sequentially; `dispatch.rs` derives spawn for as List(T)         | Both VM SpawnFromList branches discard results. Ordinary Spawn writes back to the closure register. `spawn_for.yx` does not read results, and the snapshot still has a disconnect between the result type and the closure return type                                                                                            | D1 unifies typed environments and Future results; add tests for non-Void results, input ordering, partial failures, and result Drop                                                                                |
| Static and dynamic dependencies | `ExecutionPlan.task_deps` passes through translator/decode to the VM; `executor.rs::deps_from_args` then discovers dependencies from Async arguments/environment | `ops/call.rs` merges two kinds of TaskId; internal Async is currently forced immediately. `Frame::push_spawn_group` has no producing callers, records do not form a non-empty group, Return joins are usually empty, and the actual wait occurs in the Spawn arm                                                                 | D1/F1 unify Future reads and close; library APIs, spawn sugar, and nested returns share one set of proofs                                                                                                          |
| Resource control edges          | `resource_vars`/`task_resources` produce ResourceKey; Standard `CallNative` additionally produces a fixed `ffi` key                                              | `TaskMeta.resources` forms control edges through `resource_last`, `control_deps`, `dependents_control`, and `remaining_control`, driving cancellation and ready/reachability. Embedded rejects deps/resources. Spawn for creates a table entry for only one item, so the second and subsequent tasks cannot read a resource item | F1 removes resource-name control edges and migrates FFI and runtime resource tests. Library synchronization and explicit result dependencies take over                                                             |
| Generic runtime foundation      | The VM creates TaskId/TaskOutcome, TaskMeta hard dependencies, workers, and queues                                                                               | The runtime provides explicit dependencies, errors, cancellation, cycle handling, fairness, fixed workers, a shared ready queue, and cooperative time slices                                                                                                                                                                     | K retains the generic capabilities. TaskScope determines language-level joins, error selection, and result release                                                                                                 |

### 5.5 VM/AOT Differences and Trusted ABI Baseline

| Topic               | Baseline Facts                                                                                                                                                                                                      | A0 Conclusion                                                                                                                                                                        |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Objects and layout  | `runtime.c::YxObjectHeader` is 32B and contains refcount/kind/size/destroy; retain/release are non-atomic. Tuple/Enum in the current AOT supported set are flat values, while Struct is determined by `layout.flat` | The existing object header enters K. `llvm-aot-execution.md` is corrected against the current `ScalarType`/`llvm_type` layout description                                            |
| AOT ownership facts | `OwnedValueRule` special-cases ScalarType; Perceus/FBIP cover only restricted shapes; ordinary call-result adoption is distributed. `OwnedValueRule::Shared` is an internal category, not the library Shared type   | R replaces these with generic type contracts and unified call-result adoption. The underlying RC, reuse/CoW, and `YX_RC_TRACE` enter K                                               |
| ref and Spawn       | LLVM analysis rejects unsupported instructions with a source location. There are no RcNew/ArcNew or Spawn emission arms and no VM fallback                                                                          | Removing ref does not remove an existing AOT capability. Native support for Shared and structured tasks enters R in full                                                             |
| Drop criteria       | VM Drop/Release/ArcDrop are all NOPs, with Rust value lifetimes responsible for reclamation; AOT Drop corresponds to actual RC settlement                                                                           | At least one C2 criterion must pass through AOT allocation, release, and final destruction. VM results are used for behavioral comparison                                            |
| Binary contract     | The VM uses boxed RuntimeValue/Rust Arc; AOT uses `{ptr,len}`, `{fnptr,envptr}`, and `payload-32`. CallDyn with `dst=None` also degrades to Void                                                                    | The new ABI explicitly declares environment ownership, return type, results, errors, and task dependencies. Existing extern-C marshalling does not constitute a Shared/Task contract |

Documents with uncommitted changes must be merged against the current working tree. Do not use
checkout, formatters, or generators to overwrite concurrent work.

## 6. B0: Independent Memory-Safety Fixes

B0 addresses existing AOT ownership-consumption defects and does not carry the new architecture
migration.

### Baseline Gaps and Independent Criteria

The following are the results of the baseline static audit. During B0 implementation, first run the
red criteria on the unfixed revision. `tests/integration/native_aot.rs` uses O0/O2 and VM
comparisons. A synthetic case with exactly one owned allocation requires
`(alloc, free, live) = (1, 1, 0)`.

| Path                                    | Current Gap                                                                                                     | Independent Fixture                                                                                                                      |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Direct Call `dst=None`                  | The direct-call branch in `codegen.rs` bypasses `write_call_result`                                             | Ordinary functions return String/Vec separately; verify the return ABI and exactly one release                                           |
| Direct Call owned dead SSA              | `analysis.rs` already registers `dead_owned_call_results`, but the direct-emission branch does not consume them | `make()` as an expression statement, plus synthetic `dst=Some`, zero-use, and no-Drop cases, each covering String/Vec                    |
| CallDyn `dst=None`                      | `destination_scalar_type(None)` is fixed to Void, and result release is not wired in                            | A closure returns String/Vec through a function value; assert in `llvm/tests/codegen.rs` that the indirect ABI preserves the return type |
| CallDyn owned dead SSA                  | The analysis arm does not register them, and the emission arm does not invoke unified result adoption           | A closure-call expression statement, plus synthetic zero-use/no-Drop cases, each covering String/Vec                                     |
| Non-Call owned dead def                 | `lower/release.rs` explicitly excludes dead defs with no users                                                  | Directly exercise String Add, AllocArray, MakeClosure, NewTuple, and CreateVariant separately, checking recursive release counts         |
| Borrowing and non-owning negative cases | Equal types do not imply equal ownership                                                                        | Cover LoadIndex, `borrowed_values`, and dead VariantPayload to prevent over-release                                                      |

Existing fixes remain in place: dict self-reference overwrite and result adoption for
list.get/list.set/list.pop/append.
`test_native_dict_overwrite_from_own_string_value_is_memory_safe`,
`test_native_discarded_list_get_string_is_released`,
`test_native_discarded_list_vec_results_are_released`, and
`test_native_discarded_list_append_vec_result_is_released` already cover the corresponding paths.
Set/pop may receive analogous guards, but these must not be reported again as unverified new
defects.

### Acceptance

- Every defect first turns red on the unfixed revision;
- Discarded results from ordinary functions and closures returning String/Vec are released exactly
  once;
- O0/O2 and VM results agree;
- No dedicated backdoor is reserved for Shared;
- This work item is committed and rolled back independently.

### Review Conclusion and Residual Boundaries

An independent second review passed: 15 B0 regressions, 17 guards, 121 LLVM unit tests, fmt, clippy,
fast, and the B0-only census. Unknown incoming values for an owning Phi are rejected with a source
location. Discarded results from multiple Void Ret instructions and cross-block mutations are
settled separately according to Ret instruction sequence. Recursive release of both the container
and elements in Vec(String) has O0/O2 evidence.

The following shapes are not covered by this batch of evidence and require separate decisions:

- Discarded FBIP concatenation chains, VariantPayload reaching a dead Tuple/Enum, and dead
  NewDict/CreateStruct;
- `dst=None` for generic Struct remains explicitly unsupported;
- after-mutation currently guarantees only definitions in the same block; cross-block mutation-only
  shapes without a discarded Ret are not covered;
- `dropped_values` remains a whole-function conservative gate, including the path-sensitive
  combination in which one branch explicitly Drops while another has a discarded Ret.

## 7. C1: Generic Types and Trusted Resource ABI

### Types and Lowering

C1 must separate usage count and resource operations into two orthogonal dimensions:

- Move/Dup/ValueCopy determines how a value may be used;
- Copying, retain, release, and destroy determine how resources are settled.

A type implementation provides the concrete Dup behavior. The compiler invokes only generic Dup/Drop
lowering routines and does not recognize concrete names such as Shared, Rc, or Arc. The baseline IR
`Dup` is mapped by the translator to NOP. C1 must establish real library copy calls and release
wiring.

Dup/Drop may be ordinary YX functions or native implementations. Implicit calls follow public
signature, effect, failure, and termination contracts and use the ordinary function type-checking
and proof entry points. There is no Dup-specific pure-function checker. If required facts are
missing, `Unproven` is returned.

### Ratified Public Contracts

- The public type names are `std.ownership.LocalShared(T)`, `std.ownership.AtomicShared(T)`, and
  `std.ownership.Weak(S)`. Weak upgrade returns `Option(S)`;
- The cross-task capability is named `TaskSafe` and is derived recursively over primitives,
  aggregate payloads, and closure environments. LocalShared cannot cross tasks. AtomicShared
  requires a TaskSafe payload and either read-only access or a synchronization contract;
- Implicit Dup does not return Result. OOM during safe construction is a fatal failure, Weak uses
  None to indicate release, and task creation uses a separate SpawnError;
- The VM implements LocalShared with a genuine non-atomic Rc control block, separate from
  AtomicShared. Task boundaries are protected by both type and runtime checks.

### Proof and Call Contracts

- A returned borrow must record which parameter it was derived from;
- A write must invalidate old assumptions on affected access paths;
- A branch join retains only facts that hold on every path;
- Loops and early returns must settle the same ownership fact;
- Cross-module calls depend only on exported type signatures and do not inspect implementation
  bodies.

New resource paths accept only structural proofs or kernel-checked certificates. Behavior migration
for existing legacy proof paths is handled separately and is not changed opportunistically in this
plan.

### Trusted ABI

The minimum ABI required by the standard library covers only:

- Allocation and release;
- Construction, copying, reading, and destruction of shared handles;
- Atomic shared operations;
- Weak downgrade and upgrade;
- Task creation, waiting, result transfer, and error propagation.

native/unsafe implementations form a trust boundary. Caller-side proofs do not replace auditing and
testing of the ABI implementation.

### Implementation Slices and Integration

- C1A has used internal test handles to validate type contracts, cross-module exports, ordinary
  Call, and Consume/Borrow facts, and has passed independent review. The generic lifecycle body and
  execution chain, and discarded direct Call dead results, have both lowering and VM direct drivers.
  Dup reads from closure upvalues and globals, including cross-module qualified names and aliases,
  as well as Consume temporaries and local owning Drop, also have direct drivers. Non-Call dead SSA
  and user Drop at wrapped/liveness back edges still lack dedicated direct drivers;
- C1B has delivered the genuine non-atomic Rc/Weak foundation for `std.ownership.LocalShared` and
  task-value isolation, and has passed independent review. A root-live Weak has no strong owner in
  the graph, and a strong Arc back edge during construction continues to be explicitly rejected.
  Heap uses per-node snapshots, and production task wiring remains the responsibility of D1. Its
  TypeVar snapshots and test census are regenerated together during integration;
- The AtomicShared/Atomic Weak VM-native foundation in C1C has been delivered and has passed
  independent review. Task/Future primitives and AOT integration are implemented after C1A closes
  out. Synchronized mutable payloads, root-live Weak without a strong owner in the graph, and strong
  Arc back edges during construction continue to be explicitly rejected;
- B0 exclusively owns result adoption and dead-result release for the old call families. C1 only
  adds argument consumption and new type-call facts, avoiding two result-release systems in the same
  function;
- C1 is complete only when type contracts, direct and dynamic calls, Rc/Weak, the task ABI,
  fail-closed behavior, and cross-backend evidence are all in place. Passing the first test handle
  represents only completion of a slice.

## 8. C2: Shared/Weak Vertical Slice

The first slice covers only non-escaping local sharing. Cross-task use, strong cycles, escaping
borrows, and optional region allocation are expanded separately.

### Positive Coverage

- Construction, assignment, argument passing, return, and Phi;
- Closure environments and struct fields;
- Branches, loops, and early returns;
- Destruction of the last holder exactly once;
- Successful Weak upgrade while live and None after release;
- Breaking one runnable bidirectional-reference example with Weak.

### Negative Coverage

- Continued use of a borrow after its owner is moved or released;
- Access through Weak's None branch;
- Unsupported cross-task, escape, or region shapes;
- Mismatched copy, release, and destruction counts.

VM's no-op Drop cannot serve as reclamation evidence. At least one criterion must pass through AOT
allocation, release, and final destruction.

## 9. D1: Structured Tasks and Capture Proofs

### Retained Syntax Responsibilities

- `spawn {}` creates a structured task scope;
- `spawn for` expresses parallel iteration;
- Syntactic sugar generates an explicit task environment;
- Closing the scope performs joins;
- Common waiting and result boilerplate may be eliminated by the sugar.

Ordinary Lambda continues to prohibit implicit capture. Spawn sugar and the library task API must
share one set of environment and task-capability proofs.

### Capture Matrix

| Form                   | Acceptance Criteria                                                                                       |
| ---------------------- | --------------------------------------------------------------------------------------------------------- |
| Move value             | Ownership moves into the task, and the source path is subsequently unreadable                             |
| Library shared value   | The type has the required Dup and cross-task capabilities; each holder Drops separately                   |
| Read-only scope borrow | The borrow does not outlive the task scope, and the parent task has finished before writes resume         |
| Mutable scope borrow   | Access paths do not overlap; the form remains rejected until proof support is implemented                 |
| Task result            | Readiness, reading, errors, and escapes are represented by the result type                                |
| Unprovable form        | Rejected with a source location, without automatically changing to a shared type or serializing execution |

Ordinary Struct/List/Dict must not form language-core implicit shared write-back through spawn.
Shared write-back requires a library type with public contracts.

### Joins and Errors

- All child tasks must be awaited before the task scope is closed;
- Error priority follows the public rules revised by RFC-024;
- Failure paths still join remaining tasks and destroy the scope;
- Nested scopes inherit capture facts and do not establish mutually invisible resource blind spots.

## 10. E1/E2: Migration and Removal of Old Channels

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
- Bindgen `sanitize_ident`, LSP completion, and VSCode tmLanguage;
- Tutorials, README files, and executable examples in current specifications.

When migrating `spawn_ref`, the task must actually capture the shared value. Merely constructing a
shared value without capturing it does not provide evidence for the new path. `compare_concurrency`
must strengthen `assert(true)` into a result-value assertion. E1 reconciles `Obligation::ALL` from
17 items to 16, LSP keywords from 17 to 16, and total completions from 24 to 23.

### Remove Second

- `KwRef` and `Expr::Ref`;
- ref parser, formatter, semantic-traversal, and completion branches;
- `ref_vars`, `escaped_refs`, `spawn_ref_graph`, and their corresponding cross-stage obligations;
- IR and execution channels for `RcNew`, `ArcNew`, `ArcClone`, and `ArcDrop`;
- Weak-specific bytecode paths that no longer have producers.

`Type::Ref`, `MonoType::Ref`, `PtrFromRef`, and ordinary borrowing/Release are retained.

The old RC instructions have real producers. E2 reclaims the six `RcNew`, `ArcNew`, `ArcClone`,
`ArcDrop`, `WeakNew`, and `WeakUpgrade` opcodes, reducing the `check-boundary.py` inventory from 79
to 73, and raises `file::VERSION` in `.42` from 5 to 6. Remove the two Weak entries from
`EXPECTED_UNENCODED`, update version tests from 4/5 to 5/6, and make the read side issue a rebuild
diagnostic for old versions. Old opcodes must not be interpreted silently. The `std.weak` native
implementation and corresponding runtime tests are retained under the new library path.

## 11. F1/F2: Final Concurrency and AOT Cleanup

### Concurrency

- Remove the static scheduling DAG that generates RAW/WAW edges from sets of variable names;
- Remove ExecutionPlan's scheduling authority within shared IR;
- Unify the source of dynamic task-result dependencies;
- After TaskScope/Future lands, remove old `Instruction::Spawn`/`BytecodeInstr::Spawn` and
  `SpawnFromList`. Ordinary Call/CallDyn and the minimal task ABI take over;
- For each group of Spawn instruction changes, separately perform the `.42` version bump, opcode
  inventory, codec, old-artifact diagnostics, and execution-test reconciliation;
- Remove the ResourceKey path that generates control dependencies from variable names;
- Scheduler worker count, shared ready queue, and cooperative time slices do not enter language
  semantics.

### AOT

- Shared library calls use ordinary Call/CallDyn;
- All call families share result adoption;
- Generic Drop and typed destruction replace ref-specific instructions;
- Spawn sugar and the library task API share the minimal task ABI;
- Unsupported dynamic shapes are rejected with a source location at build time, without falling back
  to the VM.

Retirement or retention of the RC in String/Bytes, closure environments, and Vec/Dict is proved by
subsequent work items and is not counted as a false code saving from “removing ref.”

## 12. Documentation Migration Checklist

| Category                       | Paths and Current Evidence                                                                                                                                                                                                           | Work Item and Objective                                                                                                                                                                                                    |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ownership and type RFCs        | The borrowing DAG, `ref default_str`, and old spawn links in `accepted/009a`; ref Dup, automatic Rc/Arc, and the rationale for omitting Send/Sync in `accepted/011`; ref terminology in `accepted/027`                               | C1/D1 add TaskScope origin, path exclusion, and close. Switch to generic Dup/Drop and cross-task capabilities. The borrowing DAG enters K                                                                                  |
| Concurrency RFCs               | The static DAG, Rc/Arc, and cycle policy in `accepted/008`; ordinary-block dependency ordering in `accepted/010`; ExecutionPlan, reads/writes/resource_vars, and SpawnFromList in `review/032`                                       | D1/F1 switch to ordinary evaluation, a unified spawn shape, and TaskScope/Future. Verify the runtime against the current fixed worker/ready queue/coop yield rather than carrying over unimplemented scheduling promises   |
| Execution and FFI RFCs         | Ref fat pointers, RC instructions, static spawn, and resource serialization in `accepted/018`; automatic serialization using `.drop` to identify resources in `accepted/026`                                                         | E1/E2/F1/F2 switch to ordinary Call/CallDyn, generic Dup/Drop, typed access, and the minimal ABI. Borrowed Ref and internal RC are retained                                                                                |
| Diagnostic RFCs and wording    | E2029 in `accepted/013`; spawn-ref cycle entries in `proof/verdict.rs`, `util/diagnostic/codes/e2xxx.rs`, and six locales                                                                                                            | After producers are withdrawn, retain code numbers and never reuse them. In the same commit, reconcile the code table, six locales, tests, and RFC lifecycle. Error-code pages are generated at build time                 |
| Conditional RFCs               | Upstream wording in `010a`; resource serialization in draft `002`; ref presentation in `034`; q/certificate/relation specifications in `011c`/`027b`/`027c`; phase models in `039` and `architecture/02`                             | Change wiring only when the corresponding work advances. `impl ≡ ref`, `total_ref`, reference implementations, and borrowed Ref retain their original meanings                                                             |
| SPEC concurrency               | `reference/language-spec/concurrency.md` still contains ordinary-block dependency ordering, non-cross-task borrowing, automatic Rc/Arc, negative spawn while, resource-name serialization, and old runtime grammar throughout        | D1/F1/E1/G0 rewrite the document around a unified spawn shape, capture matrix, scoped borrowing, TaskScope/Future, submission-order results/first errors, and close                                                        |
| SPEC types, syntax, and FFI    | RefExpr/keywords and shared write-back in `syntax.md`; ref Dup, cycle policy, and borrowing restrictions in `type-system.md`; automatic resource serialization in `ffi.md`                                                           | C1/D1/E1/F1 rewrite around ValueCopy/Move/Dup/scoped borrowing and typed access. Top-level initialization dependency order and the `ref_data = &value` borrow are retained                                                 |
| Standard-library reference     | Ref/Arc and upgrade gaps in `reference/stdlib/weak.md`; module overviews in `stdlib/index.md` and `language-spec/stdlib.md`; task links in `concurrent.md`/`net.md`                                                                  | C2 documents formal strong/weak handles, Some/None, control blocks, and atomic upgrade. After D1, update the task API according to actual exports. Handle generated and handwritten sections separately                    |
| Development contracts          | The 17 obligations in `architecture/01`; versions and equivalence criteria in `architecture/03`; old layout/RC/ExecutionPlan in `llvm-aot-execution.md`; ref/spawn resources in `verification.md`; ref rules in formatter `types.md` | C1/D1/E2/F2/G0 synchronize obligation fields, versions, layout, ordinary calls, task ABI, result/error ordering, Drop counts, and parent-path restoration. Γ-isolation negative cases are retained                         |
| Tutorials and guides           | `tutorial/advanced/ownership`, `getting-started`, and `tutorial/index.md`; ref/spawn in `guide/language-overview.md`; the keyword table in `reference/index.md`                                                                      | C2/D1/G0 use the formal library API, real captures, and result/close examples. Distinguish the absence of global GC pauses from concrete reclamation costs                                                                 |
| Current narrative              | `explanation/manifesto.md`, `manifesto-wtf.md`, and `2006-born-language-design.md`; DAG/compile-time safety promises in `docs/src/index.md`; ref replacement and synchronization concepts in `tests/yaoxiang/99-demos/COMPARISON.md` | G0 updates library sharing, generic cross-task capabilities, Future, and explicit synchronization. Preserve the style and historical-generation narrative while removing unprovable cost and cognitive-load promises       |
| README                         | Ref/automatic Rc-Arc in the root `README.md`; corresponding English content in `docs/gh/README.en.md`                                                                                                                                | C2/G0 synchronize library sharing and accurate cost wording separately. `docs/gh` is not covered by docs auto-translate                                                                                                    |
| Corpus and direct-driver tests | Seven ref corpora, implicit write-back in `spawn_capture_standard.yx`, and spawn env/VM/runtime/bytecode/driver/ownership/unsafe/W1003 tests                                                                                         | Migrate according to test intent. Split into positive Move/library-sharing cases and a negative ordinary-container conflict case. Retain unsafe, W1003, hard dependency, Γ-isolation, and generic opcode criteria          |
| Tooling and generation chain   | `src/std/gen_docs.rs`/`gen_interfaces.rs`, code-tables, `check-obligations.py`, `test-gate-census.py`, and `check-docs-truth.py` ref word lists, LSP, bindgen, and VSCode tmLanguage                                                 | C1/C2/E1/E2 update authoritative sources before generation. Update checker word lists with the lexer. Generated sections, census tables, TRACKING, English mirrors, and error-code pages follow their respective workflows |

The retention whitelist includes `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, the
RFC-009a DAG, generic Drop/ReleasePlan, the internal RC of String/Bytes and containers, git refs,
the `ref_data` borrowed variable, `impl ≡ ref`, `total_ref`, `refactor`, LSP references, and module
circular references. Generic rule files and historical text under deprecated/rejected/archive/blog
are not rewritten.

## 13. Testing, Baseline, and Compatibility Gates

Every implementation work item must answer at least the following:

1. What is the clause basis or historical pathology?
2. What is the red criterion on the unfixed revision?
3. Which correct replacement implementation still passes?
4. Are both producers and consumers directly exercised?
5. Are there probes for similar unfixed paths?
6. Are unsupported shapes rejected with a source location?
7. Is the externally visible behavior of previously compliant programs changed?

The baseline directly affects 18 snapshots: 12 spawn cases under `tests/yaoxiang/04-concurrency/` in
`src/middle/ir/tests/snapshots/`, plus `closure_concurrency`, `compare_concurrency`, and
`spawn_pipeline` under `99-demos/`, plus `05-ownership/ref_shared`,
`02-type-system/sum-types/option`, and `src/std/tests/weak_ops.snap`. Five of them contain RcNew.
The remaining borrowed Ref snapshots are retained.

`tests/baselines/corpus-parity.jsonl` and `examples/corpus_probe.rs` contain concurrent
modifications and must be merged against the current working tree and manually reviewed before
regeneration.

The following must be reconciled in the same commit:

- IR snapshots;
- Corpus differential baselines;
- TypeCheckResult and Driver obligation inventories;
- The single source of truth for opcodes, the bytecode version, and boundary inventories;
- Diagnostic code tables and locales;
- Test resource profiles and the test census;
- The AOT equivalence ledger.

Do not delete red tests to turn them green. Old tests may be retired through the test-retirement
process only after the relevant clause has been withdrawn and replacement coverage is in place.

## 14. Three Ledgers for Net Reduction

The 30% figure is only a hypothesis to be verified. Final measurement must cover the entire
predeclared subsystem closure, including every new destination.

### Deletion Ledger D

Record pure deletions with no successor. Include evidence of zero producers, zero consumers, or
withdrawal of the relevant clause for every item.

### Replacement Ledger R

Record both the old and new implementations. Moving, renaming, or relocating logic to another layer
does not count as a net reduction. All new files count toward the new implementation line count.

### Retention Ledger K

Record the reason for retention and its guarding tests. Borrowed Ref, generic Drop, the proof
kernel, runtime primitives, and safety tests must not be removed to meet the target ratio.

### Initial Ledger

The initial ledger is organized by symbol and responsibility. D records implementation fragments
with no successor; both ends of a replacement capability are recorded in R. A single host file may
be divided among D, R, and K by fragment. The corresponding commit uses a unified count and settles
line counts with `git diff --numstat`. Each old hunk is assigned to only one primary ledger, and
cross-item references indicate dependencies only. New lines are counted once in R. R items and D are
not directly added together.

| Ledger | Item                                           | Current Evidence and Carrier                                                                                                                                                                                                                                                                                           | Settlement Condition or Retention Reason                                                                                                                                                                               | Work Item  |
| ------ | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| D      | Language-level `ref` syntax and AST shape      | `KwRef`, `Expr::Ref`, dedicated parser/formatter/sema branches, and ref entries in bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage                                                                                                                                                                     | After the clause is withdrawn, the old syntax has no successor. The ordinary-identifier use of `ref` is covered separately                                                                                             | E1         |
| D      | Zero-production RC/Weak channels               | `ArcClone`/`ArcDrop` have no IR producers; `WeakNew`/`WeakUpgrade` have no IR or translator encoder                                                                                                                                                                                                                    | Remove the corresponding IR/opcode/codec/VM fragments using zero-production evidence. Live RcNew/ArcNew and native Weak enter R separately                                                                             | E2         |
| D      | Scheduling groups with no execution consumer   | `ExecutionPlan.groups`, `TaskGroup`, and static topological grouping                                                                                                                                                                                                                                                   | Groups appear only in normalization and analysis tests. The Future protocol has no successor for this data structure                                                                                                   | F1         |
| D      | Old cycle promises and diagnostics             | type-system's in-task silence, cross-task lint, RFC-008's cycle policy, manifesto-wtf's old “will not leak” narrative, and the E2029 lifecycle                                                                                                                                                                         | Withdraw old promises and retire producers, wording, and locales. Code numbers are retained and never reused. Graph code is settled under R's capture-and-cycle-policy migration                                       | E1, G0     |
| R      | Ref construction and live RC channels          | `generate_ref_expr_ir`, IR/opcode/codec/VM for `RcNew`/`ArcNew`, `Arc(T)`, `MonoType::is_arc`/`classify_mono`, and `RuntimeValue::Arc`, `ValueType::Arc`, `into_arc`, plus Arc's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms                                                | Count both ends of standard-library shared handles, generic Dup/Drop, and the trusted ABI                                                                                                                              | C1, C2, E2 |
| R      | Ref escape and cycle graph                     | `ref_vars`, `inside_spawn`, `current_spawn_refs`, `field_assignments`, `escaped_refs`, `spawn_ref_graph`, `ref_holds_ref`, `detect_spawn_cycle`, `detect_cycle_dfs`, plus return flags from `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt` and orchestration wiring into TypeCheckResult | Generic capture facts, Weak/region cycle policies, and the new obligation table enter the ledger together                                                                                                              | C2, D1, E1 |
| R      | Live Weak library path                         | `std.weak` native, `RuntimeValue::Weak`, `ValueType::Weak`, `from_arc_into_weak`, `upgrade`, `Option(Arc(T))`, plus Weak's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms; Arc appears only as a dependency reference                                                          | The new library Weak, Some/None, control-block lifetime, and atomic-upgrade protocol enter the ledger together. Unencoded opcodes are settled only under D                                                             | C2, E2     |
| R      | Variable-name dependency edges                 | `build_execution_plan`, `ExecutionPlan.task_deps`, and the bytecode dependency table                                                                                                                                                                                                                                   | Future reads, ordinary evaluation, and explicit synchronization count both ends of the replacement. Groups are settled only under D                                                                                    | D1, F1     |
| R      | Resource markers and resource control edges    | Resource trait, `ResourceKey`, `TaskMeta.resources`, `resource_last`, `control_deps`, `dependents_control`, `remaining_control`, `CallNative::ffi`, and `TaskStatus::Cancelling` with cancellation/ready/reachability branches                                                                                         | Library access, mutual exclusion, synchronization, and explicit result dependencies count both ends. Cover Embedded rejection, ready/reachability, and resource tests                                                  | D1, F1     |
| R      | Dedicated `SpawnFromList` channel              | The list-closure path in lower, IR, bytecode, and VM                                                                                                                                                                                                                                                                   | TaskScope/Future's ordered results replace the old implementation. F1 separately settles opcodes, versions, old artifacts, and tests                                                                                   | F1         |
| R      | Async representation and dependency sources    | `RuntimeValue::Async`, `AsyncState`, `make_async_pending`, `force_value_in_place/clone`, and `deps_from_args`                                                                                                                                                                                                          | Migrate uniformly into Future's state, read, and result protocol. Proof dependencies arise only from Future reads                                                                                                      | D1, F1     |
| R      | Spawn syntax and execution                     | `Expr::Spawn`, `Expr::SpawnFor`, lowering, and VM task closures                                                                                                                                                                                                                                                        | RFC-032's unified syntax, explicit environment, TaskScope/Future, and close enter the ledger together. Old `Instruction::Spawn`/`SPAWN` are removed after TaskScope/Future lands, and F1 separately settles the format | D1, F1     |
| R      | AOT ownership fact sources                     | `OwnedValueRule`, distributed call-result adoption, and ScalarType special cases                                                                                                                                                                                                                                       | Type-driven Dup/Drop and unified result adoption across all call families. B0 is settled independently                                                                                                                 | B0, C1, F2 |
| R      | Native structured tasks                        | LLVM currently rejects Spawn with a source location                                                                                                                                                                                                                                                                    | The Task ABI, environment ownership, return and error encoding are a new replacement surface                                                                                                                           | F2         |
| R      | Documentation, corpus, and generated artifacts | RFC/SPEC, seven `ref` keyword corpora, spawn snapshots, and obligation and opcode tables                                                                                                                                                                                                                               | Record migration and regeneration together. English mirrors and generated tables follow their workflows                                                                                                                | E1, G0     |
| K      | Borrowing and liveness proofs                  | `&T`, `&mut T`, `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `ref_bindings`, `last_created_token`, the ordinary-borrowing branch of `classify_var`, and the RFC-009a DAG                                                                                                                                                | Add origin, TaskScope, and close wiring while retaining borrowing-proof capabilities                                                                                                                                   | C1, D1     |
| K      | Proof kernel and refinement evidence           | `evidence_ref`, `refined_*`, and the Kernel/certificate pipeline                                                                                                                                                                                                                                                       | Continue to provide fail-closed, checkable proofs. Do not participate in lexical deletion                                                                                                                              | C1         |
| K      | Generic destruction and RAII                   | Drop, Release, liveness analysis, scope exits, and recursive field destruction                                                                                                                                                                                                                                         | Serve as a common basis for resource settlement in library types                                                                                                                                                       | C1, C2     |
| K      | AOT local reclamation representation           | The 32B object header, non-atomic RC, destroy slot, and `YX_RC_TRACE`                                                                                                                                                                                                                                                  | Serve String, closure environments, Vec/Dict, and heap Struct. Cross-task atomic capability is established separately                                                                                                  | C1, F2     |
| K      | VM local representation                        | String=`Arc<str>`, Bytes=`Arc<[u8]>`, and `Handle=Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                               | Counted separately from AOT layout. Continue to serve VM runtime values such as String, Bytes, and List/Dict                                                                                                           | C1, C2     |
| K      | Layout and optimization                        | Flat Tuple/Enum values in the current AOT supported set, Struct `layout.flat`, Perceus/FBIP, and reuse/CoW                                                                                                                                                                                                             | Retain the existing layout and optimization goals. Correct documentation against the current ScalarType/llvm_type                                                                                                      | F2, G0     |
| K      | Generic closure environments                   | `SynthEnv`, `capture_operand`, MakeClosure/LoadUpvalue, and upvalue types at creation sites                                                                                                                                                                                                                            | Expand into typed capture facts. Ordinary Lambda, spawn sugar, and the library task API share them                                                                                                                     | C1, D1     |
| K      | Scheduler implementation                       | TaskId/TaskOutcome, explicit hard dependencies, fixed workers, shared ready queue, cooperative time slices, and cycle/fairness checks                                                                                                                                                                                  | Shrink only the language semantics. Generic runtime capabilities continue to serve TaskScope                                                                                                                           | D1, F1     |
| K      | Format safety checks                           | Same-version validation and old-version rejection in `.42`                                                                                                                                                                                                                                                             | Retain version-boundary checks. Each opcode change separately bumps the version and provides a rebuild diagnostic for old artifacts                                                                                    | E2, F1     |
| K      | Generic diagnostics and serialization          | E0018 for other keywords, the non-reuse record for E2029 code numbers, borrowed `MonoType::Ref=49`, Borrow/Release type round trips, and the opcode single source and decode gates                                                                                                                                     | Retire only ref-specific expectations. Generic diagnostics and format checks remain in effect                                                                                                                          | E1, E2     |
| K      | Safety criteria                                | Borrowing, Drop, dictionary/list reclamation, VM/AOT equivalence, and negative tests                                                                                                                                                                                                                                   | Migrate or add guards according to the relevant clauses. Do not remove them to achieve a reduction target                                                                                                              | All        |

### Reporting Criteria

- Use a consistent count of non-empty, non-comment lines for production code;
- Report tests and documentation separately;
- Reconcile against `git diff --numstat`;
- Publish the net change over all production code under `src/`;
- Issue a final conclusion only after replacement implementations, migration, and old-path removal
  are all complete.

If the 30% target is not reached, the conclusion is that the hypothesis has not been validated. Do
not broaden the deletion scope.

## 15. Current Dashboard

- [x] The overall architecture Issue and joint revision scope have been established: #640;
- [x] The implementation plan and documentation authority boundaries have been established;
- [x] A0 has completed the producer/consumer inventory and measurement baseline;
- [x] B0 has completed independent memory-safety red/green evidence;
- [x] RFC-009 and RFC-024 have completed in-place revisions;
- [ ] C1 generic types, proofs, and resource ABI have passed review;
- [ ] C2 local Shared/Weak vertical slice has passed;
- [ ] D1 task scope and capture matrix have passed;
- [ ] E1/E2 have completed removal of ref and old execution channels;
- [ ] F1/F2 have completed final concurrency and AOT cleanup;
- [ ] G0 has completed close-out of documentation, compatibility, and net reduction.

## 16. Subsequent Library Design Work Items

The following matters are decided in their corresponding implementation Issues and do not block the
start of this plan:

- Intuitive syntax for Future reads and waiting sugar;
- Path splitting for mutable scope borrowing and restoration after join;
- Ownership, escape promotion, and centralized destruction for optional scoped regions;
- Bytecode version migration and diagnostics for old artifacts;
- Library export boundaries for wasm, targets without OS threads, and targets without AOT.

## References

- [Issue #640: Overall Decision, Evidence, and Alternatives](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009: Ownership Model](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024: Concurrency Model](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018: LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT Execution Plan](./llvm-aot-execution.md)
- [Verification Core Design](./verification.md)

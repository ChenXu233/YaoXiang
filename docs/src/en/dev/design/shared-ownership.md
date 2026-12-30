---
title: 'Standard Library Sharing and Structured Concurrency Refactoring Plan'
description:
  'Issue #640 implementation work breakdown: moving shared ownership into the standard library,
  structured spawn, AOT/IR retirement, compatibility, and net-reduction metrics'
---

# Standard Library Sharing and Structured Concurrency Refactoring Plan

> **Status**: RFC-009 and RFC-024 have been revised; A0 and B0 are complete; C1 is under
> implementation. **Overall decision and evidence**:
> [Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640).  
> **Baseline revision**: `6471ef9461615110734aad300f6dfbd85bba151b`.

This document is an implementation plan for contributors. It defines only the work breakdown,
dependencies, acceptance criteria, and metrics; language semantics remain governed by the existing
RFCs through in-place revisions. This document is not a second authority on ownership or
concurrency.

## 1. Goals

This plan migrates shared ownership and task policy from language-specific mechanisms to ordinary
standard-library types while preserving intuitive syntax:

- Remove language-level `ref` while retaining the first-phase `&T`/`&mut T`;
- Confirm the sharing policy once at the type or construction site, then perform Dup/Drop
  automatically by type;
- Have the standard library provide sharing, Weak, region, and cycle policies;
- Let type signatures directly carry resource, access, and cross-task capabilities;
- Retain sugar such as `spawn {}` and `spawn for`, while unifying the underlying task scope and
  result protocol;
- Remove variable-name scheduling DAGs, automatic resource-name serialization, and language-level
  RC-specific channels;
- Let AOT consume generic type, proof, call, and Drop facts instead of rebuilding ownership
  semantics.

## 2. Non-goals

This round does not include the following:

- Immediately changing `&T`/`&mut T` into ordinary library types;
- Requiring a complete Π/Σ kernel before allowing the first shared-library prototype;
- Removing the proof kernel, generic Drop, borrow liveness graphs, or memory-safety tests;
- Substituting proof with bare `Unsat`, `Unproven`, or automatic runtime checks;
- Conflating the internal RC of String/Bytes, closure environments, and Vec/Dict with language-level
  ref as a single deletion item;
- Requiring users to rewrite `spawn for` as par_map; library entry points may serve as fallback
  targets, but do not replace the intuitive sugar;
- Promising that all sharing and cycles can be statically reclaimed at compile time;
- Using “30% net reduction” as justification for deleting correct mechanisms or tests.

## 3. Terminology and Authority Boundaries

- **Shared handle**: An ownership handle in the standard library with a public contract for copying,
  access, and destruction. `Shared` is only a working name.
- **Task scope**: A library protocol that ensures subtasks do not outlive the agreed scope and
  performs join when closed. `TaskScope` is only the name of the protocol responsibility.
- **Task result**: A library type representing task readiness, reading, results, and errors.
  `Future` is only the name of the protocol responsibility.
- **Cross-task capability**: A generic type constraint that determines whether a value may cross a
  task boundary; the formal name will be determined by the type-system work item.
- **Access path**: A compile-time fact used to distinguish variables, fields, and derived borrow
  sources.

The formal module and function names for TaskScope and Future will be determined by the subsequent
library design; public naming for the shared type is covered in §7.

The order of semantic revisions is fixed as follows:

1. RFC-009 and RFC-024;
2. RFC-009a, RFC-011, and RFC-027;
3. RFC-008, RFC-032, RFC-010, RFC-026, and RFC-018;
4. SPEC, development contracts, the standard library reference, and user documentation;
5. Generators, translation workflows, and tracking tables.

If an implementation document conflicts with an RFC, stop the implementation and verify the
authority chain rather than inventing separate semantics in a backend.

## 4. Overall Work Breakdown

| Work Item | Content                                                                  | Dependencies       | Release Conditions                                                                                                     |
| --------- | ------------------------------------------------------------------------ | ------------------ | ---------------------------------------------------------------------------------------------------------------------- |
| A0        | Decisions, documentation mapping, and metrics baseline                   | This plan and #640 | Scope and the deletion/replacement/retention ledger, together with compatibility criteria, are complete                |
| B0        | Independent safety fixes for ordinary Call, CallDyn, and owned dead defs | None               | Red criteria on the unfixed revision, green criteria on the current revision, and O0/O2-to-VM comparisons are complete |
| C1        | Generic types, Dup/Drop lowering, and trusted resource ABI               | A0                 | No special-casing by concrete shared type name; fail-closed behavior; positive and negative ABI examples               |
| C2        | End-to-end local Shared/Weak slice                                       | C1                 | The full type→IR→VM/AOT path passes; unknown forms are rejected                                                        |
| D1        | Generic capture facts, task scope, and result protocol                   | C1                 | The capture matrix, join, errors, and task capabilities all have positive and negative examples                        |
| E1        | Legacy corpus migration and language-level ref removal                   | C2, D1             | Migration coverage is complete; no producers of legacy syntax or escaped_refs remain                                   |
| E2        | Removal of legacy RC/Weak IR, bytecode, and VM surfaces                  | E1                 | Bytecode version bump, rejection of old artifacts, and opcode-to-obligation reconciliation                             |
| F1        | Retirement of implicit scheduling DAGs and resource-name serialization   | D1                 | Future/result dependencies have a single source; no language-specific ExecutionPlan or ResourceKey path remains        |
| F2        | AOT support for generic library calls and structured tasks               | C2, D1, B0         | VM/O0/O2 equivalence within the declared support set; unsupported forms are rejected with a location                   |
| G0        | Closure of documentation, compatibility, and net-reduction work          | E2, F1, F2         | All work items are finalized, with no outstanding items in the ledger or documentation                                 |

B0 and A0 may proceed in parallel. VM and AOT adaptation for C2 may be implemented separately, but
Shared must not be declared dual-backend capable before C2 passes overall acceptance. D1 does not
need to wait for the AOT portion of C2.

## 5. A0: Decisions, Evidence, and Baseline

A0 establishes only the plan and reconciliation; it does not change language behavior.

### 5.1 Baseline and Measurement Criteria

The baseline is `6471ef9461615110734aad300f6dfbd85bba151b`. Measurement reads only Git-tracked files
at that revision. Code statistics count nonempty, non-comment lines; Markdown statistics count
nonempty lines.

| Category                        | Files |   Lines | Paths and Rules                                                                                                                                     |
| ------------------------------- | ----: | ------: | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Production code                 |   398 | 132,666 | Rust, C, C headers, and YX under `src/`, excluding `src/**/tests/`                                                                                  |
| Tests                           |   974 |  92,910 | `tests/` and `src/**/tests/`; all test code under `src/` accounts for 68,499 lines, and standalone tests in the repository account for 24,411 lines |
| All code under `src/`           |     — | 201,165 | All production and test code under the extensions above, used as an anti-relocation secondary metric                                                |
| Markdown sources                |   193 |  47,810 | Tracked Markdown, excluding English mirrors and generated artifacts                                                                                 |
| Generated artifacts and mirrors |   450 |  90,407 | `docs/src/en/`, IR snapshots, corpus baselines, obligation and census generation tables                                                             |

Legacy inline tests in production code are measured with their host files and finally attributed
according to the diff. Tests and documentation are not included in the denominator for
production-code net reduction.

Symbol and keyword scans provide the following candidate capacities. Some groups share files, so
final settlement uses the D/R/K ledgers in §14 and the actual diff to avoid double-counting.

| Scan Group                             | Files | Host-File Capacity (lines) | Purpose                                                                                                        |
| -------------------------------------- | ----: | -------------------------: | -------------------------------------------------------------------------------------------------------------- |
| `ref` frontend and escape channels     |    32 |                     19,409 | Locate syntax, semantics, formatting, and LSP wiring                                                           |
| RC/Weak IR, bytecode, and VM           |    22 |                      8,648 | Locate dedicated instructions, opcodes, execution, and tests                                                   |
| spawn scheduling and resource channels |    40 |                     14,296 | Locate task decomposition, ExecutionPlan, ResourceKey, and corpus data                                         |
| AOT ownership and reclamation          |     6 |                     28,362 | Locate analysis, code generation, runtime.c, and native integration tests                                      |
| Union of migration candidates          |    82 |                     60,640 | File list for subsequent symbol-level review                                                                   |
| Borrow and proof retention scan        |   117 |                     71,226 | Identify retained surfaces such as `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `evidence_ref`, and `refined_*` |

### 5.2 User-Visible Migration Table

| Current Form                                                                                                                 | Target Form                                                                                                                                                                                                                                                                                                                  | Migration and Acceptance                                                                                                                                                                                                                                                                                                                                               |
| ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `value = ref input`, with the compiler selecting Rc/Arc                                                                      | Select a standard-library sharing policy at construction or type declaration                                                                                                                                                                                                                                                 | C2 verifies that construction, assignment, argument passing, return, and aggregation all perform Dup/Drop according to that type                                                                                                                                                                                                                                       |
| `Arc(T)` and `Option(Arc(T))` type annotations                                                                               | Use the selected shared handle and its upgraded result type                                                                                                                                                                                                                                                                  | Migrate `option.yx`, `option_annotation_mismatch_err.yx`, and `ref_shared.yx`, retaining positive and negative generic-matching cases                                                                                                                                                                                                                                  |
| `weak.new` / `weak.upgrade`                                                                                                  | Weak observes a shared handle, and upgrade returns Some/None                                                                                                                                                                                                                                                                 | `weak_ops.yx` covers live upgrade, post-release None, control-block liveness, and atomic-upgrade races                                                                                                                                                                                                                                                                 |
| `shared = ref data` followed by capture in spawn                                                                             | Construct a shared handle with cross-task capability and capture that handle binding                                                                                                                                                                                                                                         | Rewrite `spawn_ref.yx` so the task actually captures `shared`; add result-value assertions to `compare_concurrency.yx`                                                                                                                                                                                                                                                 |
| Ordinary Struct/List/Dict implicitly shared and written back through spawn                                                   | Use a library type with a public mutable-access and synchronization contract                                                                                                                                                                                                                                                 | Add a positive Move-capture case, a positive shared-write-back case, and a negative conflict case for ordinary containers                                                                                                                                                                                                                                              |
| FilePath, HttpUrl, DBUrl, and Console automatically serialized by resource name                                              | Use sequential evaluation, Future dependencies, Mutex, Channel, or a library synchronization contract                                                                                                                                                                                                                        | Cover mutually exclusive path release, read/write conflict diagnostics, and the result order of explicit synchronization                                                                                                                                                                                                                                               |
| Results of `spawn for`                                                                                                       | TaskScope collects Future results in input order                                                                                                                                                                                                                                                                             | Add non-Void result and partial-failure cases; replace the current VM path that discards results with the new protocol                                                                                                                                                                                                                                                 |
| `spawn while`                                                                                                                | A new form in RFC-032; collect results in iteration order, including zero iterations; evaluate the condition sequentially in the parent scope; on close, wait for all submitted tasks and propagate the first error in submission order; read the corresponding Future when a previous iteration's result or error is needed | Add cross-iteration submission, explicit waiting, condition-error, and close tests; result collection was undefined in the old RFC 9469, `?` stopped subsequent iterations, and errors without `?` were swallowed while execution continued; during migration, represent these respectively through conditional Future read/`?` and explicit handling in the task body |
| Errors in spawn blocks/iterators                                                                                             | Close waits for all tasks and propagates the first error in submission order                                                                                                                                                                                                                                                 | Cover joining remaining tasks after failure, result Drop, condition errors, and early return                                                                                                                                                                                                                                                                           |
| `ref` retained as a keyword                                                                                                  | `ref` becomes an ordinary identifier                                                                                                                                                                                                                                                                                         | Retire the old diagnostic criterion in `ref_keyword_bug.yx` and cover the new behavior with an ordinary binding case                                                                                                                                                                                                                                                   |
| type-system's in-task silence and cross-task lint, RFC-008's cycle policy, and manifesto-wtf's old “will not leak” narrative | Use Weak, a region satisfying ownership and escape contracts, or a dedicated cycle policy                                                                                                                                                                                                                                    | Cover strong-cycle lifetime, Weak-based cycle breaking, and centralized destruction when a region closes                                                                                                                                                                                                                                                               |
| Bytecode containing legacy RC/Weak opcodes                                                                                   | Use the new bytecode version and ordinary library-call encoding                                                                                                                                                                                                                                                              | E2 raises VERSION from 5 to 6 and verifies diagnostics for old artifacts, the 79→73 opcode inventory, and encode/decode boundaries                                                                                                                                                                                                                                     |
| Task instructions containing legacy Spawn/SpawnFromList                                                                      | After TaskScope/Future lands, remove legacy Spawn and SpawnFromList; ordinary Call/CallDyn and the minimal task ABI take over                                                                                                                                                                                                | For each instruction change, separately version, register the opcode inventory, and reconcile encoding/decoding, old-artifact diagnostics, and execution tests                                                                                                                                                                                                         |

Affected documentation is listed in §12, and the initial deletion, replacement, and retention
ledgers are in §14. The producer/consumer tables identify the path and symbols containing the
evidence for each item.

### 5.3 Ownership Mechanism Producers/Consumers

| Mechanism                                      | Producer                                                                                                                                  | Consumers and Current Evidence                                                                                                                                                                                                                                                       | Migration Destination                                                                                                                                                                                                                |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ref` lexing, syntax, and AST                  | `lexer/state.rs` and `tokens.rs` provide `KwRef`; `parser/pratt/nud.rs` produces `Expr::Ref`                                              | `ast/mod.rs`, formatter, sema inference/refinement/ownership/termination/dead_code/semantic_tokens, spawn placement, and lower query/expr all consume the dedicated variant                                                                                                          | E1 removes dedicated branches; `ref_keyword_bug.yx` switches its criterion to the ordinary-identifier provision                                                                                                                      |
| ref types and escape facts                     | Inference generates `MonoType::Generic Arc`; `layers/ownership.rs` maintains `ref_vars`, `escaped_refs`, and `spawn_ref_graph`            | `checker/orchestration.rs` writes `TypeCheckResult.escaped_refs`, `driver/obligations.rs` registers obligations, and `lower/expr/reference.rs` selects RcNew/ArcNew. Escaped records hold shared binding names, lowering queries source names, and all 5 current snapshots use RcNew | C1/C2 replace these with typed captures; E1 synchronizes obligations, diagnostics, and corpus data                                                                                                                                   |
| RC IR and execution                            | `lower/expr/reference.rs` produces `RcNew`/`ArcNew`; `middle/ir/ir.rs` defines four RC variants                                           | `codegen/translator.rs`, bytecode mod/opcode/decode, and VM `exec_arc` consume them; both VM New operations call `RuntimeValue::into_arc`. `ArcClone` and `ArcDrop` have no IR producers                                                                                             | C2 replaces them with library types and ordinary calls; E2 removes dedicated channels                                                                                                                                                |
| Weak live path and dead opcodes                | The `std.weak` native implementation directly produces `RuntimeValue::Weak` and Arc results                                               | `WeakNew`/`WeakUpgrade` exist only in BytecodeInstr/opcode/decode/VM and are listed in `EXPECTED_UNENCODED`; there are no IR variants or translator encoders. Native corpus data does not depend on these two opcodes                                                                | C2 migrates the native library path and all Weak tests; E2 reclaims unencoded opcodes without treating the native path as a zero-producer deletion                                                                                   |
| Obligations, diagnostics, and tooling surfaces | `Obligation::EscapedRefs`, E2029's proof verdict/code table/locales, bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage      | Driver has 17 obligations; LSP has 17 keywords and 24 total completions; opcode and documentation tables also require mechanical reconciliation                                                                                                                                      | E1/E2 change these to 16, 16, and 23 respectively; obligation tests use other samples, E0018 continues to serve other keywords, bindgen permits ordinary `ref` identifiers, and the grammar is regenerated synchronously             |
| Arc/Weak type special-casing and serialization | `mono.rs::is_arc/is_weak/type_name`, `TraitData::satisfies`, and `ownership.rs::classify_mono`; in `.42`, type IDs are Arc=45 and Weak=46 | Dup is currently assigned by type name; borrowed `MonoType::Ref=49` belongs to another channel. `is_weak`, `ValueType::Ref`, and `RuntimeValue::is_arc` are zero-consumer candidates                                                                                                 | C1 switches to ordinary generic library types and generic Dup registration; 45/46 are determined by the new serialization contract, 49 is retained, and zero-consumer candidates are reviewed against the public API before deletion |
| Borrowing and existing internal RC             | `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, and the RC of String/Bytes, closure environments, and Vec/Dict                | These belong to a different production chain from `Expr::Ref` and RcNew/ArcNew                                                                                                                                                                                                       | All enter K; review by symbol without lexical deletion                                                                                                                                                                               |

`spawn_ref_graph` is reset at the beginning of every function but checked at the end of the module,
so the current graph retains only the last checked function; SpawnFor does not build a graph, and
field writes cover only specific assignment shapes. These paths enter R for capture and cycle-policy
migration; E2029 is retired under D, while generic borrow proofs remain in place.

### 5.4 Parallelism Mechanism Producers/Consumers

| Mechanism                       | Producer                                                                                                                                                         | Consumers and Current Evidence                                                                                                                                                                                                                                                                                        | Migration Destination                                                                                                                                                                                                       |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| spawn-specific AST              | `parse_spawn` accepts only block/for and produces `Expr::Spawn{body:Block}` and `Expr::SpawnFor`                                                                 | formatter, placement, inference, refinement, ownership, dead_code, termination, semantic_tokens, existential, and lower free-var/query/expr consume them. `spawn while/if/expr` currently have no entry point                                                                                                         | RFC-032 unifies them as `Spawn{body:Expr}`, retaining block/for source forms while adding new forms; first revoke the provisions within it concerning ExecutionPlan, reads/writes/resource_vars, and retained SpawnFromList |
| Static scheduling analysis      | `spawn/analysis.rs` collects reads/writes/resource_vars by variable name, and `build_execution_plan` generates RAW/WAW and same-name resource edges              | `lower/expr/spawn.rs` and `lower/loops.rs` consume them; `ExecutionPlan.groups` is used only by normalization and analysis tests, while runtime graph construction uses TaskMeta                                                                                                                                      | F1 removes the scheduling DAG; the generic environment, Future, and explicit dependencies take over                                                                                                                         |
| Captures and results            | `lower/expr/spawn.rs` uses reads to construct SynthEnv; `lower/loops.rs` collects closures sequentially; `dispatch.rs` derives spawn for as List(T)              | Both VM SpawnFromList branches discard results; ordinary Spawn writes back the closure register. `spawn_for.yx` does not read results, and snapshots still contain a disconnect between result type and closure return type                                                                                           | D1 unifies typed environments and Future results; adds non-Void, input-order, partial-failure, and result-Drop tests                                                                                                        |
| Static and dynamic dependencies | `ExecutionPlan.task_deps` passes through translator/decode to the VM; `executor.rs::deps_from_args` then discovers dependencies from Async arguments/environment | `ops/call.rs` merges both TaskId kinds; internal Async currently forces immediately. `Frame::push_spawn_group` has no production caller, records do not form nonempty groups, Return joins are usually empty, and actual waiting occurs in the Spawn arm                                                              | D1/F1 unify these as Future reads and close; library APIs, spawn sugar, and nested returns share one proof                                                                                                                  |
| Resource control edges          | `resource_vars`/`task_resources` produce ResourceKey; Standard `CallNative` also produces a fixed `ffi` key                                                      | `TaskMeta.resources` forms control edges through `resource_last`, `control_deps`, `dependents_control`, and `remaining_control`, driving cancellation and ready/reachability. Embedded rejects deps/resources. Spawn for builds a table only for one item, and the second and later tasks cannot read a resource item | F1 removes resource-name control edges and migrates FFI and runtime resource tests; library synchronization and explicit result dependencies take over                                                                      |
| Generic runtime foundation      | The VM creates TaskId/TaskOutcome, TaskMeta.hard deps, workers, and queues                                                                                       | The runtime provides explicit dependencies, errors, cancellation, cycle handling, fairness, fixed workers, a shared ready queue, and cooperative time slices                                                                                                                                                          | K retains generic capabilities; TaskScope determines language-level join, error selection, and result release                                                                                                               |

### 5.5 VM/AOT Differences and Trusted ABI Baseline

| Topic               | Baseline Facts                                                                                                                                                                                                                | A0 Conclusion                                                                                                                                                                            |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Objects and layout  | `runtime.c::YxObjectHeader` is 32B and contains refcount/kind/size/destroy; retain/release are non-atomic. Within the current AOT support set, Tuple/Enum are flat values, while Struct layout is determined by `layout.flat` | The existing object header enters K; `llvm-aot-execution.md` corrects the layout description according to the current `ScalarType`/`llvm_type`                                           |
| AOT ownership facts | `OwnedValueRule` special-cases ScalarType; Perceus/FBIP cover only restricted forms; ordinary call-result adoption is distributed. `OwnedValueRule::Shared` is an internal category, not the library Shared                   | R replaces these with generic type contracts and unified call-result adoption; the underlying RC, reuse/CoW, and `YX_RC_TRACE` enter K                                                   |
| ref and Spawn       | LLVM analysis rejects unsupported instructions with a location, with no RcNew/ArcNew or Spawn emission arm and no VM fallback                                                                                                 | Removing ref does not remove any existing AOT capability; native support for Shared and structured tasks belongs entirely to R                                                           |
| Drop criteria       | VM Drop/Release/ArcDrop are NOPs, with Rust value lifetimes responsible for reclamation; AOT Drop corresponds to actual RC settlement                                                                                         | At least one C2 criterion must penetrate AOT allocation, release, and final destruction, with VM results used for behavioral comparison                                                  |
| Binary contract     | The VM uses boxed RuntimeValue/Rust Arc, while AOT uses `{ptr,len}`, `{fnptr,envptr}`, and `payload-32`; CallDyn with `dst=None` also degrades to Void                                                                        | The new ABI explicitly declares environment ownership, return types, results, errors, and task dependencies; the existing extern-C marshaling does not constitute a Shared/Task contract |

Documents with uncommitted changes must be merged against the current working tree. Parallel work
must not be overwritten through checkout, formatting tools, or generators.

## 6. B0: Independent Memory-Safety Fixes

B0 addresses existing AOT ownership-consumption defects and does not carry responsibility for the
new architecture migration.

### Baseline Gaps and Independent Criteria

The following are the results of the baseline static audit. When B0 is implemented, first run the
red criteria on the unfixed revision. `tests/integration/native_aot.rs` uses O0/O2 and VM
comparisons; a synthetic case with exactly one owned allocation requires
`(alloc, free, live) = (1, 1, 0)`.

| Path                                    | Current Gap                                                                                                   | Independent Fixture                                                                                                                   |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| direct Call `dst=None`                  | The direct-call branch in `codegen.rs` bypasses `write_call_result`                                           | Ordinary functions separately return String/Vec, verifying the return ABI and exactly one release                                     |
| direct Call owned dead SSA              | `analysis.rs` already registers `dead_owned_call_results`, but the direct emission branch does not consume it | Cover `make()` as an expression statement and synthetic `dst=Some`, zero-use, and no-Drop cases with String/Vec                       |
| CallDyn `dst=None`                      | `destination_scalar_type(None)` is fixed to Void, and result release is not integrated                        | Closures return String/Vec through function values; assert in `llvm/tests/codegen.rs` that the indirect ABI preserves the return type |
| CallDyn owned dead SSA                  | The analysis arm does not register it, and the emission arm does not invoke unified result adoption           | Cover closure-call expression statements and synthetic zero-use/no-Drop cases with String/Vec                                         |
| Non-Call owned dead def                 | `lower/release.rs` explicitly excludes dead defs with no users                                                | Directly drive String Add, AllocArray, MakeClosure, NewTuple, and CreateVariant respectively, checking recursive release counts       |
| Borrowing and non-owning negative cases | Equal types do not imply equal ownership                                                                      | Cover LoadIndex, `borrowed_values`, and dead VariantPayload to prevent over-release                                                   |

Existing fixes remain in place: dictionary self-reference overwrite, and result adoption for
list.get/list.set/list.pop/append.
`test_native_dict_overwrite_from_own_string_value_is_memory_safe`,
`test_native_discarded_list_get_string_is_released`,
`test_native_discarded_list_vec_results_are_released`, and
`test_native_discarded_list_append_vec_result_is_released` already cover the corresponding paths.
set/pop may receive equivalent guards, but they must not be reported as new unverified defects.

### Acceptance

- Every defect first turns red on the unfixed revision;
- Discarded results from ordinary functions and closures returning String/Vec are released exactly
  once;
- O0/O2 and VM results agree;
- No dedicated backdoor is reserved for Shared;
- This work item is committed and rolled back independently.

### Review Conclusion and Residual Boundaries

An independent second review passed: 15 B0 regressions, 17 guards, 121 LLVM unit tests, fmt, clippy,
fast, and B0-only census all passed. An unknown incoming value for an owning Phi is rejected with a
location; discarded results from multiple Void Ret instructions and cross-block mutations are
settled separately according to Ret instruction sequence; and recursive release of both the
container and elements in Vec(String) has O0/O2 evidence.

The following forms are not covered by this batch of evidence and require separate decisions in
subsequent work:

- Discarded FBIP concatenation chains, VariantPayload to dead Tuple/Enum, and dead
  NewDict/CreateStruct;
- `dst=None` for generic Struct remains explicitly unsupported;
- after-mutation currently promises only same-block definitions; cross-block mutation-only forms
  without discarded Ret are not covered;
- `dropped_values` remains a whole-function conservative gate, and the path-sensitive combination of
  an explicit Drop on one branch and a discarded Ret on another is not covered.

## 7. C1: Generic Types and Trusted Resource ABI

### Types and Lowering

C1 must separate value usage and resource operations into two orthogonal dimensions:

- Move/Dup/ValueCopy determines how a value may be used;
- Copying, retain, release, and destroy determine how resources are settled.

The concrete behavior of Dup is supplied by the type implementation. The compiler invokes only
generic Dup/Drop lowering routines and does not recognize concrete names such as Shared, Rc, or Arc.
In the baseline, the IR `Dup` is translated to a NOP; C1 must establish real library copy calls and
release wiring.

Dup/Drop may be ordinary YX functions or native implementations. Implicit calls follow public
signature, effect, failure, and termination contracts and use the ordinary function type-checking
and proof entry points; there is no Dup-specific pure-function checker. When required facts are
missing, return `Unproven`.

### Adjudicated Public Contract

- Public type names are `std.ownership.LocalShared(T)`, `std.ownership.AtomicShared(T)`, and
  `std.ownership.Weak(S)`; Weak upgrade returns `Option(S)`;
- The cross-task capability is named `TaskSafe` and is derived recursively over primitives,
  aggregate payloads, and closure environments; LocalShared cannot cross tasks, while AtomicShared
  requires a TaskSafe payload and read-only access or a synchronization contract;
- Implicit Dup does not return Result; OOM during safe construction is a fatal failure, Weak uses
  None to indicate release, and task creation uses a separate SpawnError;
- VM LocalShared uses a genuine non-atomic Rc control block, separate from AtomicShared, and task
  boundaries are protected by both type and runtime checks.

### Proof and Call Contracts

- A returned borrow must record which parameter it derives from;
- A write must invalidate old assumptions on affected access paths;
- A branch join retains only facts that hold on every path;
- Loops and early returns must settle the same ownership facts;
- Cross-module calls depend only on exported type signatures, not on implementation bodies.

New resource paths accept only structural proofs or kernel-checked certificates. Migration of the
existing legacy proof path's behavior is handled separately and will not be changed
opportunistically as part of this plan.

### Trusted ABI

The minimum ABI required by the standard library covers only:

- Allocation and release;
- Construction, copying, reading, and destruction of shared handles;
- Atomic sharing operations;
- Weak downgrade and upgrade;
- Task creation, waiting, result delivery, and error propagation.

native/unsafe implementations form a trust boundary. Caller proofs do not replace auditing and
testing of ABI implementations.

### Implementation Slices and Integration

- C1A has used an internal test handle to validate type contracts, cross-module exports, ordinary
  Call, and Consume/Borrow facts, and has passed an independent review. The generic lifetime
  machinery and execution chain, as well as discarded direct Call dead results, have direct lowering
  and VM drives; closure upvalues, Dup reads for globals—including cross-module qualified names and
  aliases—Consume temporaries, and local owning Drop all have direct drives;
- C1A's lowering and direct VM drives cover direct-call results passed through a same-block `Move`,
  then discarded after forward `Phi` forwarding over an exclusive predecessor. The compiler executes
  user Drop only on the branch that produces the owner. Named bindings, genuine returns, and local
  reads in mixed branches retain their original ownership. Discarded `CallDyn` results, other dead
  values not originating from calls, and user Drop for `wrapped` or loop-carried values remain to be
  covered;
- C1B has delivered the genuine non-atomic Rc/Weak substrate for `std.ownership.LocalShared`, along
  with task-value isolation, and has passed an independent review. A live root Weak with no strong
  owner in the graph and a construction-time strong Arc back-edge continue to be explicitly
  rejected; Heap uses per-node snapshots; production task wiring remains D1's responsibility. Its
  TypeVar snapshot and test census are regenerated together during integration;
- C1C's AtomicShared/Atomic Weak native VM substrate has been delivered and has passed an
  independent review. Task/Future primitives and AOT integration are implemented after C1A is
  closed. Synchronized mutable payloads, a live root Weak with no strong owner in the graph, and
  construction-time strong Arc back-edges continue to be explicitly rejected;
- B0 exclusively handles return adoption and dead-result release for legacy call families; C1 only
  adds argument consumption and new-type call facts, avoiding two result-release paths for the same
  function;
- C1 is complete only when type contracts, direct and dynamic calls, Rc/Weak, the task ABI,
  fail-closed behavior, and cross-backend evidence are all in place. Passing the first test handle
  represents only completion of a slice.

## 8. C2: Shared/Weak End-to-End Slice

The first slice covers only non-escaping local sharing. Cross-task sharing, strong cycles, escaping
borrows, and optional region allocation are expanded in later slices.

### Positive Coverage

- Construction, assignment, argument passing, return, and Phi;
- Closure environments and struct fields;
- Branches, loops, and early returns;
- Destruction of the last holder exactly once;
- Weak upgrade succeeds while the value is live and returns None after release;
- Weak breaks an executable bidirectional-reference example.

### Negative Coverage

- Continued use of a borrow after its owner is moved or released;
- Access through Weak's None branch;
- Unsupported cross-task, escape, or region forms;
- Mismatched copy, release, and destruction counts.

The VM's no-op Drop cannot serve as reclamation evidence. At least one criterion must penetrate AOT
allocation, release, and final destruction.

## 9. D1: Structured Tasks and Capture Proofs

### Retained Syntactic Responsibilities

- `spawn {}` creates a structured task scope;
- `spawn for` expresses parallel iteration;
- The sugar generates an explicit task environment;
- Join executes when the scope closes;
- The sugar may eliminate common waiting and result boilerplate.

Ordinary Lambda continues to prohibit implicit capture. spawn sugar and the library task API must
share one environment and task-capability proof.

### Capture Matrix

| Form                    | Acceptance Requirement                                                                                            |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Move value              | Ownership moves into the task, and the source path is subsequently unreadable                                     |
| Library shared value    | The type has the required Dup and cross-task capability; each holder performs Drop separately                     |
| Read-only scoped borrow | It does not outlive the task scope, and the parent task has finished before writing resumes                       |
| Mutable scoped borrow   | Access paths do not overlap; the form remains rejected until proof capability is implemented                      |
| Task result             | Readiness, reading, errors, and escape are represented by the result type                                         |
| Unprovable form         | Rejection includes a location; the compiler does not automatically switch to a shared type or serialize execution |

Ordinary Struct/List/Dict must not form a language-core implicit shared write-back through spawn.
Shared write-back requires a library type with a public contract.

### Join and Errors

- All child tasks must be awaited before the task scope closes;
- Error precedence follows the public rules revised by RFC-024;
- Failure paths still join remaining tasks and destroy the scope;
- Nested scopes inherit capture facts and do not establish mutually invisible resource blind spots.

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
- bindgen `sanitize_ident`, LSP completions, and VSCode tmLanguage;
- Executable examples in tutorials, README files, and current specifications.

When migrating `spawn_ref`, the task must actually capture the shared value. Merely constructing a
shared value without capturing it does not constitute evidence for the new path.
`compare_concurrency` must strengthen `assert(true)` into a result-value assertion. E1 reconciles
`Obligation::ALL` from 17 items to 16, LSP keywords from 17 to 16, and total completions from 24
to 23.

### Then Remove

- `KwRef` and `Expr::Ref`;
- ref parser, formatter, semantic-traversal, and completion branches;
- `ref_vars`, `escaped_refs`, `spawn_ref_graph`, and their corresponding cross-stage obligations;
- IR and execution channels for `RcNew`, `ArcNew`, `ArcClone`, and `ArcDrop`;
- Weak-specific bytecode paths that no longer have producers.

`Type::Ref`, `MonoType::Ref`, `PtrFromRef`, and ordinary borrowing/Release are retained.

Legacy RC instructions have real producers. E2 reclaims the six opcodes `RcNew`, `ArcNew`,
`ArcClone`, `ArcDrop`, `WeakNew`, and `WeakUpgrade`; the `check-boundary.py` inventory changes from
79 items to 73, and `file::VERSION` in `.42` changes from 5 to 6. The two Weak entries in
`EXPECTED_UNENCODED` are removed at the same time, version tests change from 4/5 to 5/6, and readers
provide a rebuild diagnostic for old versions. Legacy opcodes must not be silently interpreted. The
`std.weak` native implementation and corresponding runtime tests are retained under the new library
path.

## 11. F1/F2: Final Cleanup of Parallelism and AOT

### Parallelism

- Remove the static scheduling DAG that generates RAW/WAW edges from sets of variable names;
- Remove ExecutionPlan's scheduling authority in shared IR;
- Unify the source of dynamic task-result dependencies;
- After TaskScope/Future lands, remove legacy `Instruction::Spawn`/`BytecodeInstr::Spawn` and
  `SpawnFromList`; ordinary Call/CallDyn and the minimal task ABI take over;
- For each group of Spawn instruction changes, separately reconcile `.42` versioning, the opcode
  inventory, encoding/decoding, old-artifact diagnostics, and execution tests;
- Remove the path that derives ResourceKey control dependencies from variable names;
- Scheduler worker count, shared ready queue, and cooperative time slices do not enter language
  semantics.

### AOT

- Shared library calls use ordinary Call/CallDyn;
- All call families share result adoption;
- Generic Drop and typed destruction replace ref-specific instructions;
- spawn sugar and the library task API share the minimal task ABI;
- Unsupported dynamic forms are rejected with a location at build time and do not fall back to the
  VM.

Retirement or retention of the RC of String/Bytes, closure environments, and Vec/Dict must be proved
by separate work items and must not be counted as artificial code savings from “removing ref.”

## 12. Documentation Refactoring Checklist

| Category                      | Paths and Current Evidence                                                                                                                                                                                                           | Work Item and Goal                                                                                                                                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ownership and type RFCs       | `accepted/009a`'s borrow DAG, `ref default_str`, and legacy spawn links; `accepted/011`'s ref Dup, automatic Rc/Arc, and rationale for omitting Send/Sync; `accepted/027`'s ref terminology                                          | C1/D1 add TaskScope sources, path exclusion, and close; switch to generic Dup/Drop and cross-task capability. The borrow DAG enters K                                                                                     |
| Concurrency RFCs              | `accepted/008`'s static DAG, Rc/Arc, and cycle policy; `accepted/010`'s ordinary-block dependency ordering; `review/032`'s ExecutionPlan, reads/writes/resource_vars, and SpawnFromList                                              | D1/F1 switch to ordinary evaluation, a unified spawn shape, and TaskScope/Future; verify runtime behavior against the current fixed worker/ready queue/coop yield rather than retaining unimplemented scheduling promises |
| Execution and FFI RFCs        | `accepted/018`'s ref fat pointers, RC instructions, static spawn, and resource serialization; `accepted/026`'s use of `.drop` to identify resources and automatically serialize them                                                 | E1/E2/F1/F2 switch to ordinary Call/CallDyn, generic Dup/Drop, typed access, and the minimal ABI; borrowed Ref and internal RC are retained                                                                               |
| Diagnostic RFCs and wording   | `accepted/013`'s E2029; `proof/verdict.rs`, `util/diagnostic/codes/e2xxx.rs`, and the spawn-ref cycle entries in six locales                                                                                                         | After removing producers, retain the code number and never reuse it; reconcile the code table, six locales, tests, and RFC lifecycle in the same commit; the error-code page is generated at build time                   |
| Conditional RFCs              | `010a`'s upstream wording; draft `002`'s resource serialization, `034`'s ref presentation, `011c`/`027b`/`027c`'s q/certificate/relation specifications, and `039` and `architecture/02`'s phase model                               | Update wiring only when the corresponding work advances; preserve the original meanings of `impl ≡ ref`, `total_ref`, the reference implementation, and borrowed Ref                                                      |
| SPEC concurrency              | `reference/language-spec/concurrency.md` as a whole still contains ordinary-block dependency ordering, non-cross-task borrowing, automatic Rc/Arc, negative spawn while, resource-name serialization, and the legacy runtime grammar | D1/F1/E1/G0 rewrite it as a whole around the unified spawn shape, capture matrix, scoped borrowing, TaskScope/Future, submission-order results/first error, and close                                                     |
| SPEC types, syntax, and FFI   | `syntax.md`'s RefExpr/keyword and shared write-back; `type-system.md`'s ref Dup, cycle policy, and borrowing restrictions; `ffi.md`'s automatic resource serialization                                                               | C1/D1/E1/F1 rewrite these around ValueCopy/Move/Dup/scoped borrowing and typed access; top-level initialization dependency order and the `ref_data = &value` borrow are retained                                          |
| Standard library reference    | `reference/stdlib/weak.md`'s ref/Arc and upgrade gaps; `stdlib/index.md` and `language-spec/stdlib.md`'s module overview; `concurrent.md`/`net.md`'s task links                                                                      | C2 documents formal strong/weak handles, Some/None, control blocks, and atomic upgrade; after D1, update task APIs to match actual exports. Generated and handwritten sections are handled separately                     |
| Development contracts         | `architecture/01`'s 17 obligations; `architecture/03`'s versioning and equivalence criteria; `llvm-aot-execution.md`'s legacy layout/RC/ExecutionPlan; `verification.md`'s ref/spawn resources; formatter `types.md`'s ref rules     | C1/D1/E2/F2/G0 synchronize obligation fields, versions, layout, ordinary calls, task ABI, result/error order, Drop counts, and parent-path restoration; Γ isolation negative cases are retained                           |
| Tutorials and guides          | `tutorial/advanced/ownership`, `getting-started`, and `tutorial/index.md`; `guide/language-overview.md`'s ref/spawn; `reference/index.md`'s keyword table                                                                            | C2/D1/G0 use formal library APIs, real captures, and result/close examples; distinguish the absence of global GC pauses from specific reclamation costs                                                                   |
| Current narrative             | `explanation/manifesto.md`, `manifesto-wtf.md`, and `2006-born-language-design.md`; `docs/src/index.md`'s DAG/compile-time safety promises; `tests/yaoxiang/99-demos/COMPARISON.md`'s ref alternative synchronization concept        | G0 updates library sharing, generic cross-task capability, Future, and explicit synchronization; preserve style and historical-generation narrative while removing unprovable cost and cognitive promises                 |
| README                        | Root `README.md`'s ref/automatic Rc-Arc; corresponding English content in `docs/gh/README.en.md`                                                                                                                                     | C2/G0 separately synchronize library sharing and accurate cost criteria; `docs/gh` is outside the docs auto-translate coverage                                                                                            |
| Corpus and direct-drive tests | Seven ref corpus cases, `spawn_capture_standard.yx` implicit write-back, and spawn env/VM/runtime/bytecode/driver/ownership/unsafe/W1003 tests                                                                                       | Migrate according to test intent; split into Move/library-sharing positive cases and ordinary-container conflict negative cases; retain unsafe, W1003, hard dependency, Γ isolation, and generic opcode criteria          |
| Tooling and generation chain  | The ref word lists in `src/std/gen_docs.rs`/`gen_interfaces.rs`, code-tables, `check-obligations.py`, `test-gate-census.py`, and `check-docs-truth.py`, plus LSP, bindgen, and VSCode tmLanguage                                     | C1/C2/E1/E2 change authoritative sources before generation; checker word lists follow lexer updates; generated sections, census tables, TRACKING, English mirrors, and error-code pages follow their respective workflows |

The retention allowlist includes `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, Borrow/Release, the
RFC-009a DAG, generic Drop/ReleasePlan, String/Bytes and container internal RC, as well as git ref,
the `ref_data` borrowed variable, `impl ≡ ref`, `total_ref`, `refactor`, LSP references, and module
cyclic references. Generic rule files and deprecated/rejected/archive/blog historical text are not
rewritten.

## 13. Tests, Baselines, and Compatibility Gates

Each implementation work item must answer at least the following:

1. What is the contractual basis or pathology?
2. What is the red criterion on the unfixed revision?
3. Which correct replacement implementation still passes?
4. Are both producers and consumers directly driven?
5. Are there probes for similar unfixed paths?
6. Are unsupported forms rejected with a location?
7. Does this change the externally observable behavior of previously compliant programs?

The baseline directly affects 18 snapshots: 12 spawn cases under `src/middle/ir/tests/snapshots/`
for `tests/yaoxiang/04-concurrency/`; `closure_concurrency`, `compare_concurrency`, and
`spawn_pipeline` under `99-demos/`; as well as `05-ownership/ref_shared`,
`02-type-system/sum-types/option`, and `src/std/tests/weak_ops.snap`. Five of these contain RcNew.
Other borrow Ref snapshots remain in place.

`tests/baselines/corpus-parity.jsonl` and `examples/corpus_probe.rs` contain parallel modifications
and must be merged against the current working tree and manually reviewed before regeneration.

The following must be reconciled in the same commit:

- IR snapshots;
- Corpus diff baselines;
- TypeCheckResult and Driver obligation inventories;
- The single source of opcodes, bytecode versions, and boundary inventories;
- Diagnostic code tables and locales;
- Test resource profiles and test censuses;
- The AOT equivalence ledger.

Red tests must not be deleted to make them green. Legacy tests may be retired through the
test-retirement process only after the relevant provision is revoked and replacement coverage is
established.

## 14. Three Net-Reduction Ledgers

30% is only a hypothesis to be verified. Final measurement must cover the entire predeclared
subsystem closure, including every new destination.

### Deletion Ledger D

Records pure deletions with no successor. Each entry includes evidence of zero producers, zero
consumers, or provision revocation.

### Replacement Ledger R

Records both the old and new implementations. Moving, renaming, or relocating logic to another layer
does not count as net deletion. All new files count toward new implementation lines.

### Retention Ledger K

Records retention rationales and guard tests. Borrowed Ref, generic Drop, the proof kernel, runtime
primitives, and safety tests must not be removed to reach the target ratio.

### Initial Ledger

The initial ledger is registered by symbol and responsibility. D records implementation fragments
with no successor; both old and new ends of replacement capabilities enter R. The same host file may
be classified separately under D, R, and K according to different fragments. The corresponding
commits use a unified count and `git diff --numstat` to settle line counts. Each old hunk belongs to
only one primary ledger, and cross-item references indicate dependencies only; new lines are counted
once under R, and R items are not directly added to D.

| Ledger | Item                                           | Current Evidence and Carrier                                                                                                                                                                                                                                                                                              | Settlement Condition or Retention Rationale                                                                                                                                                                              | Work Item  |
| ------ | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- |
| D      | Language-level `ref` syntax and AST shape      | `KwRef`, `Expr::Ref`, dedicated parser/formatter/sema branches, and the ref entries in bindgen `sanitize_ident`, LSP `KEYWORDS`, and VSCode tmLanguage                                                                                                                                                                    | After provision revocation, the legacy syntax has no successor; ordinary-identifier use of `ref` is covered separately                                                                                                   | E1         |
| D      | Zero-producer RC/Weak channels                 | `ArcClone`/`ArcDrop` have no IR producers; `WeakNew`/`WeakUpgrade` have no IR or translator encoder                                                                                                                                                                                                                       | Delete the corresponding IR/opcode/encoding/decoding/VM fragments using zero-producer evidence; live RcNew/ArcNew and native Weak enter R separately                                                                     | E2         |
| D      | Scheduling groups with no execution consumer   | `ExecutionPlan.groups`, `TaskGroup`, and static topological grouping                                                                                                                                                                                                                                                      | groups appears only in normalization and analysis tests, and the Future protocol has no successor for this data structure                                                                                                | F1         |
| D      | Legacy cycle promises and diagnostics          | type-system's in-task silence and cross-task lint, RFC-008's cycle policy, manifesto-wtf's old “will not leak” narrative, and the E2029 lifecycle                                                                                                                                                                         | Revoke the legacy promises and retire their producers, wording, and locales; retain the code number permanently and never reuse it. Graph code is settled under R for capture and cycle-policy migration                 | E1, G0     |
| R      | ref construction and live RC channel           | `generate_ref_expr_ir`, the IR/opcode/encoding/decoding/VM paths for `RcNew`/`ArcNew`, `Arc(T)`, `MonoType::is_arc`/`classify_mono`, and `RuntimeValue::Arc`, `ValueType::Arc`, `into_arc`, plus Arc's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms                             | Count both ends of the standard-library shared handle, generic Dup/Drop, and trusted ABI                                                                                                                                 | C1, C2, E2 |
| R      | ref escape and cycle graph                     | `ref_vars`, `inside_spawn`, `current_spawn_refs`, `field_assignments`, `escaped_refs`, `spawn_ref_graph`, `ref_holds_ref`, `detect_spawn_cycle`, `detect_cycle_dfs`, plus the return bits of `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt` and the orchestration-to-TypeCheckResult wiring | Count generic capture facts, the Weak/region cycle policy, and the new obligation table together                                                                                                                         | C2, D1, E1 |
| R      | Live Weak library path                         | The `std.weak` native implementation, `RuntimeValue::Weak`, `ValueType::Weak`, `from_arc_into_weak`, `upgrade`, `Option(Arc(T))`, plus Weak's value_type, explicit_clone, Display, PartialEq, Hash, std.io, and TypeOf consumer arms; Arc appears only as a dependency reference                                          | Count the new library Weak, Some/None, control-block lifetime, and atomic-upgrade protocol together; unencoded opcodes are settled only under D                                                                          | C2, E2     |
| R      | Variable-name dependency edges                 | `build_execution_plan`, `ExecutionPlan.task_deps`, and the bytecode dependency table                                                                                                                                                                                                                                      | Count Future reads, ordinary evaluation, and explicit synchronization together; groups are settled only under D                                                                                                          | D1, F1     |
| R      | Resource markers and resource control edges    | Resource trait, `ResourceKey`, `TaskMeta.resources`, `resource_last`, `control_deps`, `dependents_control`, `remaining_control`, `CallNative::ffi`, and `TaskStatus::Cancelling` with its cancellation/ready/reachability branches                                                                                        | Count library access, mutual exclusion, synchronization, and explicit result dependencies together; cover Embedded rejection, ready/reachability, and resource tests                                                     | D1, F1     |
| R      | SpawnFromList dedicated channel                | The list-closure path in lower, IR, bytecode, and VM                                                                                                                                                                                                                                                                      | TaskScope/Future's ordered results replace the legacy implementation; F1 separately settles the opcode, version, old artifacts, and tests                                                                                | F1         |
| R      | Async representation and dependency sources    | `RuntimeValue::Async`, `AsyncState`, `make_async_pending`, `force_value_in_place/clone`, and `deps_from_args`                                                                                                                                                                                                             | Migrate uniformly to Future's state, read, and result protocol; proof dependencies arise only from Future reads                                                                                                          | D1, F1     |
| R      | spawn syntax and execution                     | `Expr::Spawn`, `Expr::SpawnFor`, lowering, and VM task closures                                                                                                                                                                                                                                                           | RFC-032 unifies the syntax; explicit environments, TaskScope/Future, and close are counted together. Legacy `Instruction::Spawn`/`SPAWN` is removed after TaskScope/Future lands, with F1 separately settling its format | D1, F1     |
| R      | AOT ownership fact sources                     | `OwnedValueRule`, distributed call-result adoption, and ScalarType special-casing                                                                                                                                                                                                                                         | Count type-driven Dup/Drop and unified result adoption across all call families; B0 is settled separately                                                                                                                | B0, C1, F2 |
| R      | Native structured tasks                        | LLVM currently rejects Spawn with a location                                                                                                                                                                                                                                                                              | The Task ABI, environment ownership, and return/error encoding are new replacement surfaces                                                                                                                              | F2         |
| R      | Documentation, corpus, and generated artifacts | RFCs/SPECs, seven `ref` keyword corpus cases, spawn snapshots, obligation and opcode tables                                                                                                                                                                                                                               | Migration and regeneration are recorded together; English mirrors and generated tables follow their workflows                                                                                                            | E1, G0     |
| K      | Borrowing and liveness proofs                  | `&T`, `&mut T`, `Type::Ref`, `MonoType::Ref`, `PtrFromRef`, `ref_bindings`, `last_created_token`, the ordinary-borrow branch of `classify_var`, and the RFC-009a DAG                                                                                                                                                      | Add source, TaskScope, and close wiring while retaining borrow-proof capability                                                                                                                                          | C1, D1     |
| K      | Proof kernel and refinement evidence           | `evidence_ref`, `refined_*`, and the Kernel/certificate pipeline                                                                                                                                                                                                                                                          | Continue to provide fail-closed verifiable proofs and do not participate in lexical deletion                                                                                                                             | C1         |
| K      | Generic destruction and RAII                   | Drop, Release, liveness analysis, scope exits, and recursive field destruction                                                                                                                                                                                                                                            | Serve as the common foundation for library-type resource settlement                                                                                                                                                      | C1, C2     |
| K      | AOT local reclamation representation           | The 32B object header, non-atomic RC, destroy slot, and `YX_RC_TRACE`                                                                                                                                                                                                                                                     | Serve String, closure environments, Vec/Dict, and heap Struct; cross-task atomic capability is built separately                                                                                                          | C1, F2     |
| K      | VM local representation                        | String=`Arc<str>`, Bytes=`Arc<[u8]>`, and `Handle=Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                                  | Measured separately from AOT layout; continues to serve VM runtime values such as String, Bytes, and List/Dict                                                                                                           | C1, C2     |
| K      | Layout and optimization                        | Flat Tuple/Enum values within the current AOT support set, Struct `layout.flat`, Perceus/FBIP, and reuse/CoW                                                                                                                                                                                                              | Retain the existing layout and optimization goals; correct documentation according to the current ScalarType/llvm_type                                                                                                   | F2, G0     |
| K      | Generic closure environment                    | `SynthEnv`, `capture_operand`, MakeClosure/LoadUpvalue, and upvalue types at creation sites                                                                                                                                                                                                                               | Expand into typed capture facts; ordinary Lambda, spawn sugar, and the library task API share them                                                                                                                       | C1, D1     |
| K      | Scheduler implementation                       | TaskId/TaskOutcome, explicit hard dependencies, fixed workers, shared ready queue, cooperative time slices, and cycle/fairness checks                                                                                                                                                                                     | Only language semantics are reduced; generic runtime capabilities continue to serve TaskScope                                                                                                                            | D1, F1     |
| K      | Format-safety checks                           | The same-version validation and old-version rejection mechanism in `.42`                                                                                                                                                                                                                                                  | Retain version-boundary checks; each group of opcode changes is separately versioned and given an old-artifact rebuild diagnostic                                                                                        | E2, F1     |
| K      | Generic diagnostics and serialization          | E0018 for other keywords, the permanent non-reuse record for the E2029 code number, borrowed `MonoType::Ref=49`, Borrow/Release type round-trips, and the single source of opcodes and decoding gates                                                                                                                     | Retire only ref-specific expectations; generic diagnostics and format checks remain in effect                                                                                                                            | E1, E2     |
| K      | Safety criteria                                | Borrowing, Drop, dictionary/list reclamation, VM/AOT equivalence, and negative tests                                                                                                                                                                                                                                      | Migrate or add guards according to the relevant provisions; do not delete them to achieve reduction                                                                                                                      | All        |

### Reporting Criteria

- Production code uses a unified count of nonempty, non-comment lines;
- Tests and documentation are reported separately;
- Results are reconciled against `git diff --numstat`;
- The net change in all production code under `src/` is also published;
- A final conclusion is issued only after replacement implementations, migration, and removal of
  legacy paths are all complete.

If 30% is not reached, the hypothesis is not established, and the deletion scope is not expanded.

## 15. Current Dashboard

- [x] The overall architecture Issue and joint revision scope have been established: #640;
- [x] The implementation plan and documentation authority boundaries have been established;
- [x] A0 has completed the producer/consumer analysis and metrics baseline;
- [x] B0 has completed independent memory-safety red/green evidence;
- [x] RFC-009 and RFC-024 have completed in-place revisions;
- [ ] C1 generic types, proofs, and resource ABI have passed review;
- [ ] C2 local Shared/Weak end-to-end slice has passed;
- [ ] D1 task scope and capture matrix have passed;
- [ ] E1/E2 have completed removal of ref and legacy execution channels;
- [ ] F1/F2 have completed final cleanup of parallelism and AOT;
- [ ] G0 has completed closure of documentation, compatibility, and net reduction.

## 16. Subsequent Library Design Work Items

The following matters are decided in their corresponding implementation Issues and do not block the
start of this plan:

- Intuitive syntax for Future reads and waiting sugar;
- Path splitting and join restoration for mutable scoped borrows;
- Ownership, escape promotion, and centralized destruction for optional scoped regions;
- Bytecode version migration and old-artifact diagnostics;
- Library export boundaries for wasm, environments without OS threads, and targets without AOT.

## References

- [Issue #640: Overall Decision, Evidence, and Alternatives](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009: Ownership Model](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024: Concurrency Model](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018: LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT Execution Plan](./llvm-aot-execution.md)
- [Verification Core Design](./verification.md)

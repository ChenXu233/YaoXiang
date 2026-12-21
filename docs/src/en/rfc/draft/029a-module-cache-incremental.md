---
title: 'RFC-029a: Module Caching and Incremental Recompilation'
status: 'Draft'
author: 'Chen Xu'
created: '2026-09-07'
updated: '2026-09-07'
issue: '#293'
---

# RFC-029a: Module Caching and Incremental Recompilation

## Abstract

Fulfill the 029a slot reserved by RFC-029’s “Sub-RFC Plan”: building on the now-stable orchestrator,
define **layered caching and incremental recompilation semantics** for the compiler—three layers
comprising L1 in-process analysis results, L2 session-scoped module-level entries, and L3
cross-process on-disk entries—with unified key definitions, invalidation rules, and mandatory
metrics hooks, consolidating the four currently disconnected cache islands (the #251 P0-6 audit).

## Motivation

### Host and Boundary Rationale

RFC-029 (accepted) explicitly carved this topic out of its scope and reserved a slot for this
sub-RFC:

> **Not included**: caching, file watching, hot reloading, incremental recompilation, or
> cross-package cyclic dependency handling. — RFC-029 §Core Principles

| Sub-RFC | Capability                                   | Prerequisite        |
| ------- | -------------------------------------------- | ------------------- |
| 029a    | Module caching and incremental recompilation | Stable orchestrator |

The prerequisite, “stable orchestrator,” has been met: the orchestrator shipped with RFC-029 and its
delivery was validated through #232/#243/#244/#245.

### Current Problems

**The cache islands are disconnected from one another**:

| Existing                       | Layer         | Actual Consumer   | Problem                                                           |
| ------------------------------ | ------------- | ----------------- | ----------------------------------------------------------------- |
| `VALIDATE_CACHE` (validate.rs) | In-process    | formatter only    | CLI `check`/`run` and the orchestrator do not use it              |
| Z3Backend query cache          | Check session | Proof pipeline    | No invalidation rules or budget design (one sentence in RFC-009a) |
| `DocumentCache` (RFC-017)      | LSP session   | LSP               | Completely disconnected from the CLI compilation surface          |
| `~/.yaoxiang/cache` (RFC-014)  | Disk          | Package downloads | Unrelated to compilation                                          |
| Code cache (RFC-028)           | Runtime       | JIT               | Not a compile-time layer                                          |

**Repeated full pipelines across multiple entry points (empirical evidence from 2026-09-07)**:

- `check_files_with_diagnostics` creates a new `Compiler` for every file in its loop: validating 19
  library-level files in the same process repeatedly typechecks the embedded std chain 19 times;
- Test files in the runtime-error category go through the `check` and `run` subprocesses, running
  the full pipeline twice;
- Borrow checking’s `fast_path_check` independently performs a full-graph BFS for every write
  operation, with no result cache (the original finding from the #251 P0-6 audit; RFC-009a contains
  only the single sentence “one BFS result can be cached and reused by multiple queries with the
  same token,” with no mechanism design).

**Cost breakdown (`--version` baseline method)**: process spawn + CLI initialization ≈ 50 ms;
`check` on a bare file ≈ 60 ms (front-end compilation ≈ 10 ms); a file in the `std.test` chain ≈ 80
ms (embedded chain ≈ +20 ms). A test loop of 170 files was measured at 9.8 s ≈ 58 ms/file, of which
**~85% is process lifecycle overhead**. This determines where this RFC’s benefits should focus:
eliminating repeated work across multiple entry points and repeated compilation of the std chain.
Process spawn costs are outside the cache’s scope (subprocess isolation is a design choice in
RFC-036 §6; see Non-Goals).

## Proposal

### 1. Three-Layer Cache Model

Caches are layered by **lifecycle**, with each layer having a unique host and clearly defined
entries:

| Layer | Lifecycle                                  | Host                               | Typical Entries                                                        |
| ----- | ------------------------------------------ | ---------------------------------- | ---------------------------------------------------------------------- |
| L1    | Single check session                       | `validate_source` / proof pipeline | Validation results (diagnostics + AST), unsafe borrow set, SMT queries |
| L2    | Single orchestration (reusable in-process) | `CompileSession`                   | Registry, per-module validation results                                |
| L3    | Across runs                                | On-disk `cache/compile/`           | Module bytecode                                                        |

The layering criterion is: who consumes an entry, and what invalidates it. L1 entries are consumed
by one check; L2 entries are consumed by multiple entry points within one orchestration; L3 entries
are consumed across processes. Entries are not shared across layers—the same semantic artifact may
exist in multiple layers simultaneously, with each layer maintaining independent hit and count
metrics.

### 2. Cache Key: Content Hash as Identity

```rust
struct CacheKey {
    content_hash: u64,          // FNV-1a, existing implementation in validate.rs
    compiler_version: Option<Version>,   // Carried only by L3
    config_fingerprint: Option<u64>,     // Carried only by L3: hash of the configuration bits that affect semantics
}
```

- L1/L2 key = `content_hash`: the source is the identity, so identical content always hits,
  regardless of path;
- L3 key = the entire triple: any mismatch in version or fingerprint is a miss, and the
  corresponding entry is recompiled under a new key;
- **Reject writes when the key is incomplete**: L3 entries missing either a version or fingerprint
  must never be persisted—prefer a miss over writing a stale artifact, following the same
  construction-time rejection principle as refusing compilation when diagnostic i18n lacks a
  translation.

### 3. L1: `validate_source` Is the Sole Front-End Entry Point

Every component that requires “source → (diagnostics, AST)” must go through `validate_source`; it
may not establish its own front-end pipeline. `validate_source` already exists with a process-level
cache, but only the formatter consumes it. This RFC brings three bypassers under it:

| Consumer                        | Current State                         | After Integration                      |
| ------------------------------- | ------------------------------------- | -------------------------------------- |
| `check_files_with_diagnostics`  | `Compiler::new()` per file            | Look up/backfill via `validate_source` |
| Orchestrator per-file typecheck | Separate Registry rebuilt redundantly | Look up/backfill via `validate_source` |
| LSP diagnostics                 | Independent DocumentCache system      | Use `validate_source` (third wave)     |

The borrow analysis result cache is L1’s second track. Define a **function check session** as the
lifetime unit for the borrow cache:

```rust
struct FunctionCheckSession {
    /// The unsafe set obtained through a full-graph BFS—created on function entry and discarded on function exit
    unsafe_set: HashSet<TokenId>,
    /// SMT query cache (linear arithmetic queries within the RFC-027 budget)
    smt_cache: HashMap<u64, SMTResult>,
}
```

Multiple write operations within the same function share one BFS, implementing RFC-009a’s design
sentence. The SMT query cache is incorporated into the same session object and destroyed with the
session. The session does not outlive the function—the immutability of code within the function is
guaranteed by the type-checking process itself.

### 4. L2: In-Session Module Cache

The orchestration session is a first-class entity and is no longer implicitly rebuilt every time:

```rust
pub struct CompileSession {
    /// Key = (module path, content_hash); the path distinguishes files with identical content
    modules: HashMap<(PathBuf, u64), Arc<ModuleEntry>>,
}

struct ModuleEntry {
    validated: Arc<ValidateResult>,
}
```

- The embedded std source (`yx_sources` include_str!) is constant, and its hash is computed once per
  process (`LazyLock` static table)—the N importing files share a single compilation;
- A second `compile_project` call in the same process (such as the test loop’s check + run or
  yx_runner with multiple files) queries `CompileSession` module by module; if the content is
  unchanged, the entire module is reused;
- The session dies with the process, with no disk persistence or cross-process obligation.

### 5. L3: On-Disk Bytecode Cache

```text
~/.yaoxiang/cache/compile/<content_hash>-<version>-<fp>.yxbc
```

- The artifact uses the existing `BytecodeFile` magic-number format (consumed as-is by `run`’s
  bytecode probe path); no new serialization format is introduced;
- Loading means reading the file and verifying that the filename triple agrees with its contents.
  Any mismatch is treated as a miss, and the bad entry is deleted;
- The first batch caches only std modules: the embedded source content is stable, the version is
  anchored, and the hit rate remains consistent. Project module caching will be enabled after the
  open questions are resolved.

### 6. Invalidation Rules

| Rule | Trigger                        | Action                                                                                                         |
| ---- | ------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| R1   | Source content changes         | No active invalidation—the key contains the content hash, so old entries naturally become unreachable          |
| R2   | Dependency module changes (L2) | Mark downstream modules dirty along the `use` graph; recompile only dirty modules and their downstream modules |
| R3   | Compiler version changes (L3)  | Complete miss (the key contains the version; no cross-version migration)                                       |
| R4   | Incomplete key (L3)            | Reject the write                                                                                               |

Invalidation propagation exists only within the L2 dependency graph. L3 does not track dependencies
between modules—the version guard serves as a backstop, and semantics never depend on a stale
artifact “happening to remain valid.”

### 7. Metrics: Unobservable Caches Must Not Be Merged

```rust
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub cached_bytes: u64,
}
```

The summaries of `check --json` and `test --json` gain a `cache` field:

```json
{
  "cache": {
    "l1": { "hits": 18, "misses": 1 },
    "l2": { "hits": 0, "misses": 19 },
    "l3": { "hits": 57, "misses": 3, "cached_bytes": 245760 }
  }
}
```

Any PR that merges a cache entry into the mainline must include hit evidence for this field,
preventing the silent rot of “cached but never hit” (#289 observability alignment).

## Detailed Design

### Type System Impact

None. This RFC introduces no changes to language types, syntax, or semantics; all cache entry types
reuse the existing `ValidateResult` / `ModuleRegistry` / `BytecodeFile`.

### Runtime Behavior

- The execution semantics of `run` remain unchanged; an L3 hit is equivalent to “loading bytecode
  from disk,” uses the existing `BytecodeFile::probe`/`load` path, and is byte-for-byte identical;
- When all cache lookups miss, behavior is exactly the same as today (the cache must be
  transparent—this is an acceptance criterion, not an aspiration);
- There are only two observable changes: reduced elapsed time, and the addition of a `cache` field
  to the `--json` output of `check`/`test` (purely additive, with no impact on existing consumers).

### Compiler Changes

| Component                                        | Change                                                                                  |
| ------------------------------------------------ | --------------------------------------------------------------------------------------- |
| `src/frontend/validate.rs`                       | Become the sole front-end entry point (bring consumers under it; see Proposal §3)       |
| `src/util/diagnostic/mod.rs`                     | Remove per-file `Compiler::new()` from `check_files_with_diagnostics`                   |
| `src/frontend/module/orchestrator.rs`            | Integrate `CompileSession` into `compile_project` (L2)                                  |
| `src/frontend/core/typecheck/proof/`             | Add `FunctionCheckSession` (L1 borrow/SMT cache)                                        |
| `src/frontend/pipeline/compilation_cache.rs`     | Add L3 reads/writes and `CacheStats` (placeholder tests already in place)               |
| `src/frontend/pipeline/incremental_scheduler.rs` | Add dirty-file determination along the `use` graph (placeholder tests already in place) |
| `src/util/cache.rs`                              | Migrate `DocumentCache` to an L1 consumer (third wave, RFC-017 onboarding)              |
| `src/main.rs` / `src/util/test_runner.rs`        | Include the `cache` field in JSON reports                                               |

### Backward Compatibility

- ✅ No language-level changes, no CLI breakage, and purely additive JSON fields;
- ✅ The cache layers can be disabled wholesale (clearing them restores cacheless behavior), with no
  migration-path burden;
- L3 disk entries are version-guarded, so old entries naturally miss after a version upgrade and no
  cleanup tool is required (the semantics of the existing RFC-014 `yaoxiang cache clean` command are
  extended to the `compile/` section).

## Trade-offs

### Advantages

- Directly eliminates three measured sources of waste: repeated full pipelines across multiple entry
  points in the same process, N repeated compilations of the embedded std chain (19 files × 20 ms →
  1 × 20 ms), and repeated O(V²) BFS traversals during borrow checking of large functions;
- Consolidates cache policy into a single source: key definitions, invalidation rules, and metrics
  semantics are unique across the repository, with five cache islands brought under one set of
  semantics;
- Mandatory metrics make both cache benefits and cache rot visible.

### Disadvantages

- The L1 process-level cache introduces shared state: a lock contention hotspot under `--parallel`.
  Mitigation: entries use immutable `Arc`s, keys are `u64`, and lock granularity is a single bucket;
- L3 introduces a risk surface for “loading stale artifacts.” Mitigation: dual version and
  fingerprint guards, preferring a miss over an incorrect result, with built-in magic-number
  validation for bytecode;
- L2 makes the orchestrator stateful, expanding the regression surface to all #232/#243-245
  scenarios.

## Alternatives

| Alternative                                                | Why It Was Not Selected                                                                                                                                                                                          |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| L3 disk caching only                                       | 85% of the measured cost is process lifecycle overhead; L3 only touches the std chain at ~20 ms/file and does not address repeated work across multiple entry points                                             |
| Always-on compilation service (daemon)                     | It offers the greatest potential benefit (including eliminating spawn), but introduces service lifecycle management and conflicts with RFC-036’s subprocess isolation model; defer it to a future standalone RFC |
| Evolve each cache island independently without unification | This is the status quo—three separate key/invalidation schemes, precisely the gap identified by #293                                                                                                             |
| Change the test loop to an in-process runner               | This falls under RFC-036’s isolation-model decision; this RFC does not overstep its boundaries                                                                                                                   |

## Implementation Strategy

### Dependencies

- Prerequisite: RFC-029 orchestrator (stable), RFC-009a proof pipeline (BFS cache host);
- Parallel: #247 `use` tracing discovery—the accuracy of the incremental recompilation dependency
  graph depends on it; until it lands, R2 conservatively falls back to full invalidation;
- Consumers: #290/#292 borrow-checking implementations.

### Delivery Waves and Risks

1. **Wave 1 (L1)**: Bring three consumers under `validate_source`, add `FunctionCheckSession`, and
   add a minimal `CacheStats`. Low risk—a purely internal refactoring with unchanged behavior on all
   misses;
2. **Wave 2 (L2)**: Add `CompileSession` and single compilation of the embedded std. Medium risk—the
   orchestrator becomes stateful, requiring comprehensive regression testing for #232/#243-245;
3. **Wave 3 (L3 + incremental)**: Add disk caching (std first), `incremental_scheduler`, and migrate
   DocumentCache. High risk—cross-process artifact correctness depends entirely on the version
   guard.

## Open Questions

- [ ] Whether L3 artifacts should include a serialized type environment (this determines whether
      check-family consumers can hit L3, or only `run` can)
- [ ] The semantic-bit inventory for `config_fingerprint`: which configuration options change the
      semantics of compiled artifacts
- [ ] Whether the DocumentCache migration should ship with the third wave or as an independent small
      step first
- [ ] Hit-rate attribution methodology: count calls or deduplicated keys (this affects the
      interpretability of metrics)

## Non-Goals

- Function-level incremental parsing (RFC-017’s existing decision: parsing an entire file takes only
  a few milliseconds and is not worth incrementalizing);
- JIT / runtime caching (governed by RFC-028);
- Overturning subprocess isolation in the test loop (RFC-036 §6 design choice; see Alternatives for
  the daemon approach, which warrants a separate RFC);
- Cross-package invalidation propagation (outside RFC-029’s boundaries);
- Process spawn cost optimization (not a caching concern).

---

### Appendix B: Design Decision Record

| Decision                                                  | Determination                                                                     | Date       | Recorder |
| --------------------------------------------------------- | --------------------------------------------------------------------------------- | ---------- | -------- |
| Host                                                      | The 029a slot reserved by RFC-029; no new top-level RFC                           | 2026-09-07 | Chen Xu  |
| Layered model                                             | L1 in-process / L2 session module-level / L3 on disk                              | 2026-09-07 | Chen Xu  |
| Benefit target                                            | Primary target = reuse across multiple entry points and eliminating the std chain | 2026-09-07 | Chen Xu  |
| Do not overturn subprocess isolation                      | L3 is the only cross-process benefit channel under the subprocess model           | 2026-09-07 | Chen Xu  |
| L3 does not perform cross-module invalidation propagation | The version guard invalidates the entire key                                      | 2026-09-07 | Chen Xu  |
| Mandatory metrics                                         | No metrics, no merge                                                              | 2026-09-07 | Chen Xu  |

## References

- #293 (the issue for this RFC); #251 P0-6 audit (discovery of uncached borrow BFS)
- RFC-029 §Core Principles (boundary statement) and §Sub-RFC Plan (029a slot)
- RFC-009a (borrow proof pipeline; BFS cache design sentence)
- RFC-017 §2 (LSP DocumentCache and file-level simplification decision)
- RFC-014 §Global Cache (disk directory); RFC-028 §Code Cache (runtime-layer boundary)

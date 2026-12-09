---
title: 'RFC-029f: Compilation Target Roles and Import Surface Semantics'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-09-12'
updated: '2026-09-13'
accepted: '2026-09-13'
issue: '#334'
---

# RFC-029f: Compilation Target Roles and Import Surface Semantics

## Summary

The `pub` keyword was removed wholesale by RFC-029g. This document's “`pub` exemption / `pub` files
/ unused pub warning” is to be interpreted in terms of “**top-level bindings + the package-internal
reference pool**”: the semantics of role classification (Script / Bin / Lib / Internal / Test) and
the import surface remain unchanged. The criteria for dead-code exemptions are specified in
[029g](029g-remove-pub-and-auto-bind.md) and `docs/src/reference/warning-code/warning-codes.md`.

This RFC fulfills the extension slot promised by RFC-029’s “Sub-RFC Plan” (029b–029e are occupied,
so 029f follows). It defines a **compilation target role model** (Script / Bin / Lib / Test /
Internal) for source files and its **import surface semantics**: without a manifest, roles are
inferred from entry reachability (zero configuration); with a manifest, they are explicitly declared
through `[lib]` / `[[bin]]` / `[exports]` (fields already defined by RFC-015). It fills four
semantic gaps: how cross-package import surfaces are calculated, the applicable scope of the pub
exemption for dead-code warnings (Decision B of #321), the relationship between `[exports]` and
Registry reachability, and the terminological disambiguation between RFC-014b `[binaries]`
(precompiled distribution artifacts) and source files in the bin role.

## Motivation

### Host and Boundary Rationale

RFC-029 (accepted) is the direct upstream RFC for this document’s entry selection and visibility
decisions:

> **Entry-file selection** priority: 1. `[run].main` 2. The `path` of the first `[[bin]]` 3.
> `src/main.yx` (conventional default). — RFC-029 §Inter-package Cycles: Revisited

> **Visibility**: none. Scope + the distribution boundary cover every scenario, and no new keyword
> is needed. — RFC-029 §Design Decision Record

The second decision is this RFC’s design red line: import surface semantics **must not introduce any
new visibility keyword**. They may only be carried by the “distribution boundary” (file role +
declared export surface).

All four consumers hit the same wall:

| Consumer                                         | Point of contention                                                                                                                                                                                                                                          |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| #321 dead-code warning                           | Decision B, “pub = an external interface and never reported,” exists because there is no role model to distinguish “truly external” from “merely looks external”; whether unused pub in a bin is reported (Option A) has remained unresolved to date         |
| RFC-014c workspace (under review, #113)          | When member packages `use` one another, how the import surface is calculated—whether `[exports]`, the single `[lib]` file, or all pub files—**there is not a single semantic clause anywhere in the document**                                               |
| RFC-015 configuration system (accepted)          | The `[lib]` / `[[bin]]` / `[exports]` fields have been defined. Apart from RFC-029 consuming the entry-point priority, the semantics of the remaining fields—especially the relationship between `[exports]` and Registry reachability—have not been aligned |
| RFC-037 packaging / RFC-029a cache (draft, #293) | Both package artifact selection and cache-unit boundaries for incremental recompilation need the role model as a prerequisite                                                                                                                                |

### Current Problems

There are **four semantic gaps** (confirmed by reading the full 014/014a/014b/014c/015/029
documents):

1. **There is no definition of the cross-package import surface.** The member-package
   mutual-reference example in 014c contains only a directory layout (`src/lib.yx`); no provision
   states what `use utils.helper` can obtain. The current implicit rule is “all top-level pub files
   in the package”—internal implementation files are pulled into the namespace as well, making
   dependency boundaries effectively meaningless.
2. **The pub exemption for dead code has no applicable scope.** Decision B from #321 (“pub is never
   reported”) is overly conservative in a single-file script (a script has no external consumer, so
   pub is meaningless), but overly permissive in the entry file of a multi-file project (a pub in
   the root file that nobody imports is dead code). Without a role model, the dividing line between
   A and B cannot be drawn.
3. **Three export concepts are not aligned.** `[exports]` (015, path mapping), `[lib]` (015,
   single-file path), and Registry reachability (029, reachable from the entry point along
   use)—whether these stand in a containment relation, an equality relation, or independent domains
   is not specified.
4. **Terminological collision.** RFC-014b’s `[binaries]` denotes **precompiled distribution
   artifacts** (with a download-first policy for .so/exe), which is an entirely different layer from
   a “bin target (a source-code role).” Once 014c is implemented, the two will inevitably appear
   side by side; failing to disambiguate them now will continue to cause misunderstandings.

**Empirical evidence: the conservatism of Decision B is already a practical pain point.** The #321
M2 retrospective records that the structural reason the entire W1001–W1005 family is silent under
the default configuration is exactly that “all pub is treated as an external interface”—a
compensating behavior caused by the missing model, not the end state.

## Proposal

### Core Design: File Role Model

A **role is a file-level attribute** (consistent with the field granularity of 015: `[lib]` is a
single file, `[[bin]]` is a file list, and `[exports]` is a file map), not a package-level switch.

| Role         | Determination                                                                                                                                         | Semantics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bin**      | The file targeted by `[run].main` / `[[bin]].path`; or (without a manifest) a file that contains `main` and is not used by any file through `use`     | Program entry point. It must have a **binding** named `main`, either a value or a function: a function `main` is called with no arguments at entry, while a value `main` is evaluated during initialization, and that evaluation is the execution (even if the result is a function value, it is not called). A missing `main` is a compile error (E3020); top-level executable statements are forbidden. Its `pub` **may be reported as dead code** (there are no consumers outside the package); `main` is a reachability root |
| **Lib**      | A file matched by an `[exports]` mapping; or `[lib].path`; or (without a manifest) a file referenced by another file’s `use`                          | Distribution boundary. Its `pub` is exempt from dead-code reporting (out-of-package consumers cannot be observed, so favor under-reporting); symbols exported through it are visible across packages                                                                                                                                                                                                                                                                                                                             |
| **Test**     | A file matched by RFC-036’s test-file rules (`tests/` directory and existing conventions such as `*_test.yx`); **no explicit `[[test]]` declaration** | Test code. It does not participate in dead-code determination; its references count as reachability roots for the code under test                                                                                                                                                                                                                                                                                                                                                                                                |
| **Internal** | When the package has a manifest, a file that is neither on the export surface nor contains `main`                                                     | In-package implementation. Its `pub` remains exempt until Phase 2 (to be tightened according to reachability in the in-package use graph, with validation against a Bin-role corpus as a prerequisite); out-of-package `use` is **unreachable**                                                                                                                                                                                                                                                                                  |
| **Script**   | Direct execution of a single file (`run foo.yx`)                                                                                                      | **No entry-point concept.** Top-level statements (including binding initialization) constitute the program body in source order; `main` is an ordinary binding and is **not invoked automatically**—write `main()` explicitly to run it. The Registry contains only std                                                                                                                                                                                                                                                          |

**Priority**: explicit manifest declaration > entry-reachability inference > 036 test convention. An
explicit declaration always wins—inference is only the default when no declaration exists.

### Entry-Point Determination

The role model is used not only for dead-code analysis but also to **drive entry-point
determination**. Each role has the following entry rules:

| Role                      | Entry rule                                                                                                                                                                                                                                                                       |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Script** (no manifest)  | **No entry-point concept.** Top-level statements (including binding initialization) constitute the program body in source order; `main` is an ordinary binding and is **not invoked automatically**—write `main()` explicitly to run it                                          |
| **Bin** (with manifest)   | A **binding** named `main` is required (either a value or a function: a value `main` is evaluated during initialization, and a function `main` is called with no arguments at entry); a missing `main` is a compile error (E3020). Top-level executable statements are forbidden |
| **Lib / Internal / Test** | `main` is not required (they are not entry points)                                                                                                                                                                                                                               |

**The entry points of Script and Bin must be mutually exclusive**: “`main` is not special under
Script” and “`main` is the entry point under Bin” cannot both hold—if a Script both executed
top-level statements and implicitly called `main`, a script that explicitly wrote `main()` would run
twice (#356). A Script therefore has only one execution entry point: top-level statements.

**The difference between role determination and entry-point determination**: entry-point
determination uses “whether a manifest exists” (`find_project_root().is_some()`), not
`roles::classify()`. The reason is that `classify` answers “who consumes this file?” (serving
dead-code analysis); a file that has a manifest but no `main` is Internal in `classify` (because no
other file uses it, reasonably), but if the user runs it as the entry point, it must have an entry
point. The two questions are different, and so are their criteria.

**The execution form of a value `main`** (#388 decision): functions are already values (unified at
the type layer), and the entry point is determined by **binding existence**, not callability—a value
`main` and a function `main` differ only in evaluation strategy. A value `main` has no entry
invocation (#356 prevents double execution: initialization and the entry invocation never overlap),
and uses the same execution form as Script; its evaluation is part of the initialization sequence:
global bindings execute in topological order, while independent bindings retain source order.
Therefore, wrapping Script top-level statements in `main = { ... }` and moving them into a Bin is
**not an order-preserving migration**—scattered statements execute in source order, whereas binding
initialization follows topological order; initialization that must occur first should be made an
explicit dependency of `main`. A non-callable value `main` such as `main: Int = 5` is legal but
yields a program with no observable effect (analogous to Rust’s empty `fn main() {}`).

See `docs/src/reference/language-spec/syntax.md` §3.11.

### Example

```toml
# yaoxiang.toml (all fields were defined by RFC-015; this RFC adds no configuration surface)
[lib]
path = "src/lib.yx"

[[bin]]
name = "my-cli"
path = "src/cli.yx"

[exports]
"." = "src/lib.yx"
"./internal-helper" = "src/helper.yx"   # ← This, not pub, determines cross-package visibility
```

```yaoxiang
# src/cli.yx (Bin role)
pub unused_fn = (x: Int) => x    # ← W1001 can be reported: a bin has no consumers outside the package
main: () -> Void = { ... }

# src/lib.yx (Lib role, on the export surface)
pub api_fn = ...                 # ← Never reported: out-of-package consumers cannot be observed

# src/other.yx (Internal role, not on the export surface)
pub semi_api = ...               # ← Exempt until Phase 2 (favoring under-reporting); it will be tightened later according to the use graph
```

### Import Surface Semantics

Cross-package `use pkg.x` is resolved in this order (the first match takes effect):

1. An `[exports]` mapping exists → the import surface is the set of files listed by the mapping, and
   `x` must be among the top-level bindings of those files;
2. Otherwise, `[lib].path` exists → the import surface is that single file;
3. Neither exists (for a dependency without a manifest, or a path dependency on a bare directory) →
   **preserve the current behavior**: every top-level file is importable (for compatibility with
   existing behavior; tightening will be discussed separately).

**Workspace members**: an export surface is defined only by the member package’s own manifest; the
workspace root must not override or extend a member’s export surface—member self-containment is
014c’s core design, and a root override would break encapsulation.

**Relationship to Registry reachability (aligned with 029)**: `[exports]`/`[lib]` define the **set
of legal starting points for cross-package resolution**; once the starting point is determined, the
Registry still expands according to 029’s “reachable from the entry point along `use`”—internal
files brought in by an exported file’s own `use` enter through linking, but do not create new
cross-package starting points.

### Boundaries with Existing Plans

| Neighbor                                                | Boundary                                                                                                                                                                                                                                                                                                   |
| ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC-029d “CLI `--entry` entry-point override” (planned) | 029f defines the role model; 029d consumes it—`--entry` is a CLI-level override mechanism for the Bin role                                                                                                                                                                                                 |
| RFC-014b `[binaries]`                                   | **Terminological disambiguation**: `[binaries]` denotes precompiled distribution artifacts (with a download-first policy), whereas `[[bin]]` declares a source-code role. The former exists in a dependency package’s manifest, the latter in the current package’s manifest; they are not interchangeable |
| RFC-014c workspace                                      | The import surface for cross-references between member packages follows this RFC’s resolution order; workspace coordination (members, shared lockfile) remains under 014c                                                                                                                                  |
| RFC-036 tests                                           | Test role determination directly adopts RFC-036’s existing file rules; no new convention is introduced                                                                                                                                                                                                     |
| #321 dead code                                          | Decision B (“pub is always exempt”) is explicitly downgraded to “transitional semantics when no target exists”; making pub reportable in the Bin role realizes #321 Option A                                                                                                                               |

## Detailed Design

### Role Classification Algorithm (Within the Orchestrator)

```
fn classify(files, manifest, entry_reach) -> Map<File, Role>:
    # 1. Explicit layer: manifest declarations take precedence
    for f in manifest.exports.values():  role[f] = Lib
    if manifest.lib_path:                role[lib_path] = Lib
    for b in manifest.binaries:          role[b.path] = Bin
    if manifest.run_main:                role[run_main] = Bin

    # 2. Inference layer: infer by entry reachability where no declaration exists
    for f in files where role[f] 未定:
        if f 被 ≥1 个非自身文件 use:      role[f] = Lib
        elif f 含 main 且无其他文件 use 它: role[f] = Bin
        else:                             role[f] = Internal

    # 3. Test layer: a match under the 036 rules → Test (overrides Lib/Internal, but not an explicit Bin)
    apply_rfc036_test_rules(files, &role)

    # Single-file direct execution: bypass the entire model; behavior remains unchanged
    if no manifest and single_file:      all Script
```

### Compiler Changes

- `frontend/config.rs`: add a mapping from manifest `[exports]` to the role table during manifest
  parsing (field parsing already exists in 015).
- `frontend/module/orchestrator.rs`: insert a role-classification stage before Registry
  construction; validate `use` targets in cross-package resolution according to the import-surface
  order, reporting out-of-bounds targets with the existing `module_not_found` family (do not add a
  new error code; add a “not in the export surface” hint to the message).
- `typecheck/passes/dead_code.rs`: change the entry-point set from “main + all pub” to “main + pub
  in Lib-role files” (Bin can be reported immediately; Internal remains exempt until Phase 2; see
  the Implementation Strategy for Phase 2).
- LSP (RFC-017): filter the “importable items” in completion/hover by the import surface; report
  missing-`main` diagnostics only for Bin-role files.

### Runtime Behavior

No change. The role model is purely a compile-time/parse-time semantic and does not affect IR or
execution.

### Backward Compatibility

- **No-manifest projects**: behavior remains completely unchanged (the inference layer restores
  current behavior—a file that is used is Lib, and a file containing `main` is Bin). The only
  incremental dead-code warning occurs in Bin files: an unused pub in a root file that nobody
  imports changes from silent to W1001—this is the expected behavior of #321 Option A, not a
  breaking change.
- **Manifest projects**: where `[exports]` is declared, the import surface narrows from “all pub
  files” to the declared surface. **This is the only point where behavior is narrowed**: code that
  depends on another package’s internal files will begin to report `module_not_found`. Given that
  the package ecosystem has not yet been established (029: “there is currently no third-party
  package ecosystem”), the breakage surface is zero; nevertheless, provide one minor-version
  transition period (out-of-bounds access warns before becoming an error).

## Trade-offs

### Advantages

- Zero new configuration surface: all fields were defined by 015, and this RFC only fills in their
  semantics.
- Zero new keywords: the import surface is carried by the distribution boundary, isomorphic to
  RFC-029’s “visibility does not exist” decision.
- One model serves all four consumers (#321 / 014c / 029a / 037), so they no longer each encounter a
  separate wall.
- Zero cost for the no-manifest path: the zero-configuration nature of the scripting language is
  fully preserved.

### Disadvantages

- Role inference (used means Lib) classifies a utility file as Lib in the common shape where an
  “entry file uses a utility file,” exempting its pub. This is broader than the ideal granularity.
  This is a deliberate choice in the under-reporting direction; tightening requires call-direction
  analysis on the use graph, which the first version does not perform.
- Narrowing the import surface with `[exports]` is a breaking semantic tightening (despite the
  transition period).

## Alternatives

| Alternative                              | Description                                                                                  | Reason for rejection                                                                                                                                                                                                                                |
| ---------------------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Top-level RFC-040                        | Open a new top-level RFC number                                                              | Module-graph semantics (import surface/reachability/entry point) all belong to 029’s territory; splitting them into a top-level RFC would create two top-level documents for the same object, and the 029b–029e slot pattern is already established |
| Incorporation into 014c                  | Make this a section of the workspace RFC                                                     | The dependency direction is reversed: the language layer (029x) defines semantics, while the package layer (014x) consumes them. 014c is still under review, and expanding its scope midway would delay its implementation                          |
| Option A unchanged (#321 menu)           | Require the manifest to declare `[[bin]]`/`[[lib]]` targets before dead-code semantics apply | Mandatory configuration would be introduced for a narrow slice (unused pub in a file with a main root); this RFC’s inference layer obtains the same benefit with zero configuration                                                                 |
| Pure entry inference (no manifest layer) | Do not consume the 015 fields                                                                | `[exports]` is already an accepted 015 field, and a cross-package import surface cannot avoid it; leaving it undefined leaves a gap for 014c                                                                                                        |

## Implementation Strategy

### Phased Approach

- **Phase 1**: role classification + import-surface resolution + reportable pub in the Bin role
  (Internal/Test remain exempt)
- **Phase 2**: tighten Internal pub to “report it when it is unreachable in the in-package use
  graph”—the prerequisite is validation of the Bin-role warning corpus after Phase 1 has landed,
  confirming no false-positive regressions; begin implementation when triggered, with no timetable

### Dependencies

- **Prerequisites**: RFC-029 orchestrator (implemented), RFC-015 manifest fields (defined).
- **Dependents**: #321 (reportable pub in the Bin role), RFC-014c (import surface), RFC-029a (roles
  as cache-unit boundaries), RFC-037 (artifact selection), RFC-029d (`--entry` override).
- **Rollout order relative to RFC-014c**: before 014c is approved, 029f’s import-surface order
  should be finalized, and 014c should consume it by reference, avoiding an expansion of scope
  midway through review.

### Risks

- Deviation between role inference and user intuition (the first trade-off above) → expose all
  incremental behavior in warning (non-blocking) form, which can be disabled at any time.
- Managing the transition period for `[exports]` narrowing → warn first within the next minor
  version.

## Open Questions

All three items were decided during the draft stage (the decisions are incorporated into Appendix B
and the main text); there are no open items:

- [x] Should Internal pub be tightened → **Decision**: tighten it in Phase 2 according to
      reachability in the in-package use graph, with validation against a Bin-role corpus as a
      prerequisite (see Implementation Strategy, Phase 2)
- [x] Explicit `[[test]]` declaration → **Decision**: do not introduce it; the Test role is
      determined only by the 036 rules. If 036 later requires an explicit declaration, it will
      extend in its own RFC
- [x] Workspace root overriding a member’s export surface → **Decision**: not permitted. Member
      self-containment is a core 014c design, and a root override breaks encapsulation

---

## Appendix B: Design Decision Record

| Decision                                              | Resolution                                                                                                            | Author  | Rationale                                                                                                                                         |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Number                                                | 029f (029b was reserved for hot reload, 029c was removed, and 029d/029e are occupied)                                 | Chen Xu | RFC-029 §Sub-RFC Plan                                                                                                                             |
| Belongs to the 029 family rather than a top-level RFC | Yes                                                                                                                   | Chen Xu | Import surface/reachability/entry point all belong to module-graph semantics; 029 already consumes the `[[bin]]` entry-point priority             |
| Visibility keyword                                    | None introduced                                                                                                       | Chen Xu | Isomorphic to RFC-029’s “visibility does not exist” decision; the import surface is carried by the distribution boundary                          |
| Status of #321 Decision B                             | Downgraded to “transitional semantics when no target exists”                                                          | Chen Xu | Reportable pub in the Bin role realizes #321 Option A                                                                                             |
| Role granularity                                      | File-level                                                                                                            | Chen Xu | 015 field granularity (`[lib]` single file, `[[bin]]` list, `[exports]` map)                                                                      |
| `[binaries]` disambiguation                           | 014b precompiled distribution artifacts ≠ `[[bin]]` source-code role                                                  | Chen Xu | Two conceptual layers (download strategy vs. compilation role), nailed down before 014c lands                                                     |
| Internal pub tightening                               | Tightened in Phase 2 according to reachability in the in-package use graph; prerequisite = Bin-role corpus validation | Chen Xu | Gradually tighten while favoring under-reporting; a corpus-driven approach avoids premature false positives                                       |
| Explicit `[[test]]` declaration                       | Not introduced; Test is determined only by the 036 rules                                                              | Chen Xu | Do not add configuration surface before 036 requires it                                                                                           |
| Workspace root overriding a member’s export surface   | Not permitted                                                                                                         | Chen Xu | Member self-containment is a core 014c design, and a root override breaks encapsulation                                                           |
| Is `main` invoked automatically in Script mode?       | **No**—top-level statements are the program, and `main()` must be explicit                                            | Chen Xu | Having both rules would cause an explicit `main()` to run twice (#356); a Script can have only one execution entry point                          |
| Is the role model used for entry-point determination? | **Yes** (previously used only for dead-code warnings)                                                                 | Chen Xu | This RFC defines `main` as a reachability root for the Bin role; without connecting it to entry-point determination, that semantic would be inert |

## Appendix C: Glossary

| Term                  | Definition                                                                                                                           |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Role                  | The compilation-target identity of a source file: Script / Bin / Lib / Test / Internal                                               |
| Import Surface        | The set of files that serve as legal resolution starting points for cross-package `use`, declared or inferred by `[exports]`/`[lib]` |
| Distribution Boundary | An 029 term for a package’s externally exposed scope; this RFC refines its implicit form (all pub files) into the import surface     |
| Script mode           | A bypass mode for manifest-less, single-file direct execution; all behavior is identical to the current behavior                     |

## References

- RFC-029 Module Semantics (parent RFC: entry selection, visibility decision, sub-RFC plan)
- RFC-015 Configuration System (`[lib]`/`[[bin]]`/`[exports]` field definitions)
- RFC-014b Build System and Binary Distribution (`[binaries]`, the target of the terminological
  disambiguation)
- RFC-014c Workspace Support (the first consumer of the import surface, under review)
- RFC-036 Test Framework (source of the Test role rules)
- #321 M2 Standalone Warning-Code Emission Channel (origin of Decision B and Option A)

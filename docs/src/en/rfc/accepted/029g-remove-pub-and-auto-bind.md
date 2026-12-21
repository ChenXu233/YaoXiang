---
title: 'RFC-029g: Remove the pub Keyword and Automatic Binding'
status: 'accepted'
author: 'Chenxu'
created: '2026-10-02'
updated: '2026-10-02'
accepted: '2026-10-02'
issue: '#399'
---

# RFC-029g: Remove the pub Keyword and Automatic Binding

> Numbering note: The RFC-029 sub-RFC plan already reserves 029b for “File Watching and Hot
> Reloading”; 029c (re-exports) has been deleted and will not be reused; 029a/029d/029e/029f are all
> occupied. This RFC takes the next available number, 029g.

## Summary

Fully implement RFC-029’s decision to have “no visibility mechanism”: remove the `pub` keyword and
pub-based automatic binding, consolidate method forms into explicit composition
(`Point.method: (self: &Point) -> T = {...}`), and ultimately establish at the language level that
there will be **no visibility mechanism**. If the ecosystem needs one in the future, the proper seam
is the **package boundary**—unrestricted access within the same package and declaration-governed
access across packages through the manifest export surface—not a module-boundary keyword.

## Motivation

### The specification conflict has already been unilaterally resolved by the implementation

RFC-029 (the 2026-07-30 decision) explicitly states that there is “no `pub`, no `private`, no
`export`, no visibility mechanism,” and its decision table records “`pub` keyword: No.” However, the
language reference, modules.md, has long taught “pub exports, private by default.” The
implementation follows RFC-029 (`is_pub` does not participate in export determination, and non-pub
top-level bindings can likewise be imported). The export rules section of modules.md has already
been rewritten to reflect the actual semantics, but the prose concerning the pub keyword and
automatic binding remains, leaving the source of the specification drift unresolved.

### Neither semantic role of pub has any practical effect

**Automatic binding** (a pub function whose first parameter is a concrete type from the same file is
bound as a method):

- None of the 31 pub occurrences in std satisfy the criterion—the first parameter of the list family
  is the generic parameter `A: Type`, the first parameter of the json family is in Ref form, and the
  rest are type definitions;
- pub appears 0 times in the repository-wide `.yx` corpus (tests, examples, and documentation)
  outside std;
- All method forms actually used in the repository use explicit composition, and the explicit form
  is strictly more expressive (RFC-004 multi-position binding and unit binding).

**Dead-code exemption** (when `is_pub` is set, the exemption switch is enabled, and there is no
reference pool, a pub item is treated as a reachable root):

- The Bin role is no longer exempt (029f Phase 1: there are no consumers outside the package, so
  unused items are reported);
- The Internal role’s exemption has been tightened to depend on the reference pool;
- The Script/Lib roles retain blanket exemptions—a Script is a single file and therefore has no
  “users elsewhere,” so the exemption protects readers who do not exist; the Lib exemption is 029f’s
  “prefer under-reporting” distribution-boundary policy. After pub is removed, both uniformly fall
  under 029f’s existing mechanism for non-pub items: Lib is determined by the in-package reference
  pool, and Script by single-file references. Behavior is tightened and more precise.

**`env.exports` dead table**: the export set populated into the typecheck environment from “explicit
methods, pub top-level bindings, and type definitions,” together with the `is_exported`/`is_visible`
accessors, has no readers in production code. The actual export surface is the module registry’s
`ModuleInfo.exports`, which is read by use resolution, E1043, and the LSP.

### Value assessment of the visibility mechanism

- YaoXiang types are transparent records (with no private fields), so the classic value of
  visibility—protecting invariants—is absent;
- The value of “narrowing the API surface” only holds with external consumers, and the current
  ecosystem has none;
- If one is needed in the future, the proper seam is the **package boundary**, not a module-boundary
  keyword—module boundaries and file-level bindings are too fine-grained and conflict with the
  “module = record” model (visibility would become a lock on the record, breaking its transparency).

## Proposal

### Deletion scope

| Location           | Content                                                                                                                                |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| lexer/parser       | The `pub` keyword and grammar branch (including skipping pub in entries within use braces)                                             |
| AST                | Two `is_pub` fields (including the corresponding test fixture)                                                                         |
| formatter          | Echoing back of the pub prefix                                                                                                         |
| checker            | The pub branches of `auto_bind_to_type` and `collect_exports` (retain the explicit-method branch)                                      |
| dead_code          | The `is_exported` field and the `exempt_pub` exemption branch                                                                          |
| LSP                | The Public modifier in semantic tokens                                                                                                 |
| ir_gen             | Cleanup of bindings that ignore `is_pub`                                                                                               |
| std                | 31 pub prefixes (list 25 / json 4 / option 1 / result 1)                                                                               |
| typecheck env      | Delete the `exports` dead table and the `is_exported`/`is_visible` accessors                                                           |
| Diagnostic text    | Help text in the W1xxx series saying “pub is an external interface” (modify the zh source; bot handles translations)                   |
| Language reference | Further consolidation of modules.md §3.2–3.3; the syntax.md keyword table; exemption wording in warning-codes.md; language-overview.md |
| RFC-029            | Add a reversal annotation to the implementation note “AST `is_pub` remains unchanged”; register 029g in the sub-RFC planning table     |

### Behavioral changes (recorded faithfully)

| Role     | Current state                                        | After removal                                                                                                     |
| -------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Bin      | pub is not exempt                                    | Unchanged (determined by the reference pool)                                                                      |
| Internal | pub follows the reference pool                       | Unchanged                                                                                                         |
| Lib      | pub has a blanket exemption (prefer under-reporting) | Tightened: determined by the in-package reference pool; unused top-level bindings within the package report W1001 |
| Script   | pub has a blanket exemption                          | Tightened: unused top-level bindings report W1001 (same as ordinary bindings)                                     |

Internal warnings embedded in std and vendored dependencies are already gated to “display only for
files belonging to this project.” Removing pub from std will therefore not mix dead-code warnings
into consumer output.

### Preserved unchanged

- Explicit method composition (`Type.method:`) is fully retained—it is the only method form;
- The four forms of use and record-destructuring semantics are unchanged;
- The E1043 module-export error path is unchanged.

## Trade-offs

**Gains**: Removes a syntax path that never fulfilled its design intent; consolidates mechanisms
across five areas—the keyword table, AST, checker, dead_code, and LSP; and eliminates all divergence
between the specification and implementation.

**Losses**: A package author’s “API not yet consumed within the package” changes from never being
reported to potentially being reported as W1001. This tightening is consistent with 029f’s treatment
of non-pub Lib items and is an extension of the existing direction rather than a new policy.

## Alternatives

- **Keep pub as pure decoration**: No—decorative keywords violate the principle that “syntax carries
  semantics” and continually create opportunities for specification drift (the present conflict is
  one of its consequences).
- **Remove only automatic binding while retaining the dead-code exemption**: No—the exemption serves
  pub semantics that do not exist, so retaining it would require retaining the keyword.
- **Introduce a real visibility mechanism**: No—the value assessment does not hold (transparent
  records and no external consumers), and the proper seam is the package boundary.

## Design decision record

| Decision                 | Conclusion                             | Date       | Basis                                                                            |
| ------------------------ | -------------------------------------- | ---------- | -------------------------------------------------------------------------------- |
| `pub` keyword            | Remove                                 | 2026-10-02 | Both semantic roles are vacuous (see the survey data in the Motivation section)  |
| Method automatic binding | Remove                                 | 2026-10-02 | Explicit composition is strictly more expressive, with zero matches in std       |
| Visibility mechanism     | Never introduced at the language layer | 2026-10-02 | Transparent records have no private fields; future seam = package boundary       |
| Numbering                | 029g                                   | 2026-10-02 | 029b is reserved for hot reloading; 029c has been deleted and will not be reused |

## References

- RFC-029: Module Semantics System (visibility decision and sub-RFC planning)
- RFC-029f: Compilation Target Roles and Import Surface Semantics (role-aware dead-code model)
- RFC-004: Currying and Multi-Position Binding (expressive basis for explicit method composition)
- Language reference modules.md (actual semantics of the export rules)

---
title: 'RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)'
status: 'accepted'
author: 'Chenxu'
created: '2026-09-03'
updated: '2026-12-10'
issue: '#330'
issues_impl:
  - '#330'
  - '#389'
parent: 'RFC-010'
---

# RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)

> This is a sub-RFC of [RFC-010](010-unified-type-syntax.md) (Unified Type Syntax). The declaration
> of variants, their constructor-call forms, and their runtime tagged-union representation
> (including the `variant_id` declaration order—the variant-set input to this RFC's exhaustiveness
> checking) are defined in RFC-010's
> 〔Record-Style and Type Variant Construction (Authoritative Definition)〕 section; this RFC covers
> the mirrored side: match destructuring and exhaustiveness checking. Construction and destructuring
> must be paired, so both belong to RFC-010.
>
> Originally numbered RFC-039 (drafted on 2026-09-03); on 2026-09-25, by the owner's decision, it
> was merged into the RFC-010 sub-RFC and renumbered RFC-010b, with the tracking issue still #330.
> The body was expanded on 2026-09-27 and landed with the implementation (head e368958f); on the
> same day, its acceptance was confirmed by the owner (accepted).

## Summary

Expand `match` pattern matching from "literal patterns + wildcard only" to a complete capability:
variant destructuring (including zero-payload and multi-payload variants), struct/tuple patterns,
or-patterns and guards, finalized identifier-binding semantics, and exhaustiveness checking
(E1030/E1031 changing from codes that were never emitted to codes that are actually emitted). This
RFC is a prerequisite for the evolution path of `Error { kind: ErrorKind, message }` (the evolution
section of RFC-013, "Runtime Error Values and Code Plumbing"), but its motivation is
independent—pattern matching is a general language capability serving every type with variants.

## Motivation

### Current-State Evidence (2026-09-03, v0.7.12 code; fully resolved on 2026-09-27)

1. **Only literal patterns are real at the IR layer**. The AST already defines the complete set of
   patterns, but IR generation implements only the `Literal` branch; all other patterns fall into a
   stub, which loads the constant 0 for an equality comparison and thus never matches; moreover,
   when the scrutinee is exactly 0, it incorrectly matches into the stub arm.
2. **The `match ok(v)/err(e)` example in stdlib.md is only a paper capability**.
3. **The exhaustiveness checker is left hanging**. E1030/E1031 are registered in the code table but
   have no emission points.
4. **Error-handling evolution is blocked** (RFC-013's structured error modeling depends on variant
   destructuring).

### Design Goals

- **Variant destructuring is usable**: variant destructuring in
  `match r { ok(v) => ..., err(e) => ... }` and in user-defined variant sets has consistent
  semantics across all execution paths.
- **Exhaustiveness can be relied upon**: E1030/E1031 are actually emitted, and a match missing
  branches is a compile error.
- **Stub elimination**: unsupported patterns report an error at compile time rather than silently
  taking the wrong path (#330 safety net—this transitional strategy is gradually replaced with
  actual encoding during implementation, eventually eliminating all stubs).

## Proposal (Finalized and Implemented on 2026-09-27)

| Capability                             | Status | Description                                                                                                                                                   |
| -------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Union Variant Patterns                 | ✅     | `Variant` / `Variant(binding)` / multi-payload `make(a, b)` + payload bindings brought into arm scope                                                         |
| Struct / Tuple Patterns                | ✅     | Field patterns (shorthand binding / `name: subpattern`), trailing `..` omission, generic record patterns; without `..`, declared fields must be fully covered |
| Or Patterns and Guards                 | ✅     | `p1                                                                                                                                                           | p2`and`pat if cond`: alternative-level failure chain; a failed guard falls through to the next arm |
| Exhaustiveness Checking                | ✅     | E1030 missing branch, E1031 unreachable; scope covers the variant set                                                                                         |
| Identifier Pattern Semantics Confirmed | ✅     | Finalized as **binding** (see the section below)                                                                                                              |

## Design Decisions

### Identifier Patterns: Binding, Not Assignment or Comparison

The bare identifier `y` in `match x { y => ... }` is finalized as **binding**—it introduces a new
name that captures the value being matched and always matches (equivalent to a named wildcard).
There are three reasons:

1. **Structural argument**: An identifier in a pattern position naturally has two roles—the
   discriminant position (`ok` in `ok(v)`, checked against the variant table) and the leaf position
   (`v` in `ok(v)`, a binding). A parameter list (lambda) has only the leaf position, so it is
   unambiguous; a bare identifier stands in the discriminant position while also looking like a
   leaf, which is where the ambiguity arises. YaoXiang has a static variant table: a discriminant
   name is resolved by a successful table lookup (the pattern head is a name or literal in the
   scrutinee's variant set → discriminant; a bare name that is not found → binding), with no need
   for Rust-style capitalization conventions.
2. **Degeneracy of value comparison**: "an already-bound name in a pattern means equality"
   (unification semantics) is a product of the single-assignment tradition; in a mutable language,
   it is impossible to statically determine whether a name "has been bound", so this semantics does
   not hold. YaoXiang variables can be reassigned (`mut`), following Rust's model.
3. **The need to match an existing value belongs in a guard**: `n if n == threshold` (before guards
   were implemented, write an if chain).

**Binding is not assignment** (the wording aligned with the owner on 2026-09-27): a pattern binding
introduces a **new name**, scoped to the arm, shadowing an outer variable of the same name and
disappearing when the arm exits (probe: the outer `v = 999` remains unchanged after `some(v)`
matches); assignment rewrites an existing name (the E2010/`mut` rules). The two coexist in this
language but are conceptually distinct: `=` dispatches according to whether the name already exists
(spec §4.3: assignment takes precedence), while pattern positions belong only to the binding side.

### match Is an Expression, Not an Assignment Statement

`match` produces the value of the arm that matched (the value of the entire expression), and
`v = match ...` merely uses ordinary binding syntax to capture it. The force of exhaustiveness
checking comes from "arms must produce values": a missing shape = the assignment target cannot
obtain a value = a compile error (E1030); a missing branch in a statement-form switch can only be
ignored silently.

### Semantic Model and Implementation of Arms

An arm = **a labeled single-argument function**: `some(v) => body` ≈ `λv.body`, invoked only when
the actual argument has the some shape; binding semantics arise from "the left side is the parameter
position." It shares the same `=>` syntax and origin as lambda. In the implementation, an arm is
**not a closure**: the IR's recursive pattern compiler (`compile_pattern`) inlines a test chain
(VariantTag/LoadField/Eq + JmpIfNot) and payload extraction (VariantPayload); a hit falls directly
into the arm body, while a failure jumps to the next arm—zero call overhead.

### Or Patterns and Guards

- `p1 | p2`: alternatives are tried in order; if a non-final alternative fails → the next
  alternative; if it matches → extract the payload and go directly to the arm body; if the final
  alternative fails → the next arm. **The binding-name sets of all alternatives must be identical**
  (E1033); bindings with the same name share an arm-level preallocated register (the body
  necessarily reads the value written by the matching alternative).
- `pat if cond`: after the pattern matches, evaluate `cond` (**pattern bindings are visible to the
  guard**); if false, fall through to the next arm. The guard condition must produce a `Bool`.
  **Arms with guards do not count toward exhaustiveness coverage** (a guard may fail to match, as in
  Rust), but a duplicate variant arm with a guard is reachable (it is a refinement of the preceding
  arm).

### Struct Patterns

In `Point { x, y: b }`, the field shorthand binds the same name, and the `name: subpattern` form
recurses. A single `..` is allowed at the end of the field list to omit the remaining fields:
`Point { x, .. }` and `Point { .. }` are legal. `..` may appear only once and must be at the end
(`Point { .., x }` reports E0012); it does not bind any name itself.

- **Without `..`**: declared fields must be fully covered (E1034: missing field).
- **With `..`**: declared fields may be omitted. Omitted fields are neither read nor bound—the IR
  emits `LoadField` only for fields spelled out in the pattern, and binding registers work as
  before.
- Unknown fields are rejected (E1042), and repeated occurrences of the same field report E1032; both
  criteria are independent of whether `..` is present.
- **Refutability is determined by the field subpatterns**: the field subpattern in `Point { x, .. }`
  is a binding, so the pattern is irrefutable; `Point { .. }` has no field subpatterns and is
  likewise irrefutable; `Point { x: 0, .. }` contains a literal field and is refutable.

### Generic Record Patterns

Field types are instantiated by the type arguments of the matched value before recursive checking.
Both `Box { v }` for a `Box(Int)` value and `Box { v: Box { v } }` for a `Box(Box(Int))` value are
valid. Refutability and exhaustiveness follow the same rules as for non-generic records (a pattern
is a fallback only when all field subpatterns are irrefutable). The IR takes its field positions
from declaration order (type arguments do not reorder fields); for nested patterns, field types are
substituted according to the declared type-parameter names before descending further.

### Variant Destructuring (Symmetric with RFC-010 Construction)

| Construction                       | Destructuring      | Payload Representation                                                                                    |
| ---------------------------------- | ------------------ | --------------------------------------------------------------------------------------------------------- |
| `Result(Int, String).ok(5)`        | `ok(v)`            | Single payload: direct binding                                                                            |
| `Pair.make(3, 4)`                  | `make(a, b)`       | Multiple payloads: Tuple packing, unpacked by position                                                    |
| `Color.red()` / `Option(T).none()` | `red()` / `none()` | Zero payload: `pattern: None`, arity validation (`ok()` written on a payload-bearing variant is an error) |

Payload type = variant parameters substituted with the scrutinee's type arguments (declaration
order); nested patterns (`ok(some(v))` across sum types, `Point { pos: Tuple(a, b) }` across
structs) recurse by subtype.

### Exhaustiveness and Reachability

**Irrefutable patterns** (without a guard; called fallback patterns in this section) are determined
structurally:

- `_` and identifier bindings are fallback patterns;
- A tuple/struct pattern is a fallback pattern if and only if all its subpatterns are fallback
  patterns;
- Literal, range, and variant patterns are not fallback patterns.

**Variant coverage**: a zero-payload variant fully covers that variant; a payload-bearing variant
fully covers it only when its payload subpattern is a fallback pattern (`some(v)` / `some(_)` cover
`some`, while `some(5)` does not). Variant coverage applies only to that variant and does not make
the entire sum type a fallback.

- **E1030 (missing branch, full exhaustiveness)**: for a scrutinee of **all types**—if there is no
  fallback arm, coverage is checked. For sum types: the variant set must be fully covered by
  guard-free Union arms (guarded arms do not count, because a guard may fail); for non-sum types:
  the value domain is open (Int/String/Char, etc.), literal arms cannot be exhaustive, and **a
  fallback arm is required**. Enumerable exception: the two literal arms `true` and `false` for Bool
  are exhaustive; Void has no inhabited values and is vacuously exhaustive. (On 2026-09-27, the
  owner finalized: a match without a fallback is an implicit assumption that "the remaining values
  will not occur"—where it should not be implicit, do not make it implicit; assumptions must be
  written as `_`.)
- **E1031 (unreachable)**: any arm after a fallback arm; a guard-free variant arm fully covered by
  an earlier arm; a guard-free pattern structurally identical to an earlier arm (duplicate literal,
  duplicate range, or a structurally identical struct/tuple pattern). An or-pattern arm is reachable
  as long as one alternative is reachable; E1031 is not reported merely because an individual
  alternative is covered. The duplicate criterion for struct patterns is **conservative**: patterns
  are structurally identical only if their `..` flags and field shapes are identical;
  `Point { x, .. }` and `Point { x, y }` are not considered duplicates (prefer under-reporting to
  false positives).

A fallback arm = an unguarded, irrefutable pattern.

### Diagnostics

| Code  | Meaning                                                                                     |
| ----- | ------------------------------------------------------------------------------------------- |
| E1030 | Insufficient pattern enumeration (lists missing variants)                                   |
| E1031 | Unreachable pattern (after a fallback arm / duplicate variant / duplicate literal)          |
| E1032 | Duplicate pattern binding (the same binding name appears multiple times within one pattern) |
| E1033 | Inconsistent or-pattern bindings (the alternatives have different binding-name sets)        |
| E1034 | Struct pattern missing field                                                                |
| E3008 | IR-layer safety net retained (defensive branch, unreachable in normal programs)             |

### Boundaries with Assignment/Lambda (Anti-Confusion Memo)

- Pattern binding ≠ assignment: introduces a new name vs. rewriting an existing name (E2010/`mut`);
- Or patterns ≈ an extension of lambda application (semantic model), but are implemented as inline
  jumps rather than closure calls;
- Literal patterns compile to an Eq + conditional-jump chain—the intuition of an "optimized form of
  if/elif" holds for literals; match's added value lies in shape testing and unpacking/binding.

## Implementation Points

- parser: `parse_pattern` (variant-call reconstruction / the struct-pattern `Ident { .. }` branch
  includes trailing `..` omission / restoration of nested or-patterns), `parse_match` for or-pattern
  chain collection and guards (the `no_fat_arrow` flag makes `=>` not act as an infix lambda)
- typecheck: `check_match_expr` unified arm loop + `check_pattern` recursive checker (binding
  registration, guard Bool validation, exhaustiveness accounting, generic record field types
  instantiated according to type arguments)
- ir_gen: `compile_pattern` recursive pattern compiler + `sum_type_variants` mirror carrying payload
  types and `sum_type_param_names` (payload types substituted according to the scrutinee's type
  arguments) + `struct_type_params` (field types for generic record patterns substituted according
  to the scrutinee's type arguments)
- Test corpus: `02-type-system/aggregates/pattern_destructure.yx`,
  `02-type-system/patterns/pattern_or_guard.yx`, `02-type-system/patterns/record_pattern_rest.yx`,
  `02-type-system/patterns/generic_record_pattern.yx`; unit tests E1030/E1031/E1032/E1033/E1034
  (rfc010b.rs, rfc011b.rs)

## Open Questions

- [x] Identifier pattern: bind a new variable or match an existing value? → **Binding** (the
      discriminant position is resolved by a variant-table lookup, with no capitalization
      convention); matching an existing value belongs in a guard.
- [x] Scope of exhaustiveness: → **Full exhaustiveness** (finalized by the owner on 2026-09-27)—a
      non-sum type without a fallback arm likewise produces E1030; the only enumerable exceptions
      are Bool's two-literal case and Void.
- [x] During the transition period before the fix, should the stub's erroneous match caused by
      loading 0 first report a compile-time error? → Yes (#330 safety net); all such cases have been
      replaced with actual encoding.
- [x] Do struct patterns need `..` omission (partial fields + fallback)? → **Supported**
      (Rust-style): `..` goes at the end of the field list, may appear at most once, and omitted
      declared fields are neither read nor bound; without `..`, complete coverage is still required
      (E1034).
- [x] Generic struct patterns (`Box { v }` for a `Box(Int)` value) → **Supported**: field types are
      instantiated by type arguments before recursive checking; nested patterns and refutability
      determination are the same as for non-generic records.
- [ ] Attributes such as non_exhaustive (the breakage radius of extending std's variant sets for
      user matches) remain to be decided.

## Related

- RFC-013, "Runtime Error Values and Code Plumbing," evolution section (`Error { kind, message }`
  depends on this RFC)
- RFC-036 testing model (how to write matches when asserting error branches in tests)
- RFC-011b Stage 2 (interface-ification of `?` and moving Result/Option to std: this RFC's
  variant-set exhaustiveness follows the `sum_types` mirror, and the determination does not depend
  on type ownership)

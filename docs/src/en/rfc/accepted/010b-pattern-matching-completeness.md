---
title: 'RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)'
status: 'accepted'
author: 'Chenxu'
created: '2026-09-03'
updated: '2026-11-17'
issue: '#330'
issues_impl:
  - '#330'
  - '#389'
parent: 'RFC-010'
---

# RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)

> This is a sub-RFC of [RFC-010](010-unified-type-syntax.md) (Unified Type Syntax). The declaration
> of variants, their construction-call forms, and their runtime tagged-union representation
> (including `variant_id` declaration order—the input variant set for this RFC's exhaustiveness
> checking) are defined by RFC-010’s “Record-Style and Sum-Type Variant Construction (Authoritative
> Definition)” section. This RFC covers the mirror side: match destructuring and exhaustiveness
> checking. Construction and destructuring must be paired, so both belong to RFC-010.
>
> Originally numbered RFC-039 (drafted on 2026-09-03); on 2026-09-25, it was merged into an RFC-010
> sub-RFC by the owner’s decision and renumbered RFC-010b, while the tracking issue remains #330.
> The body was expanded on 2026-09-27 and landed with the implementation (HEAD e368958f); on the
> same day, the owner confirmed its formal acceptance (accepted).

## Abstract

This RFC completes `match` pattern matching from “literals only + wildcard” to a full capability:
variant destructuring (including zero-payload and multi-payload variants), struct/tuple patterns,
or-patterns and guards, definitive identifier-binding semantics, and exhaustiveness checking
(E1030/E1031 move from being merely registered codes to actually being emitted). This RFC is a
prerequisite for the evolution of `Error { kind: ErrorKind, message }` (the evolution section of
RFC-013, “Runtime Error Values and Code Propagation”), but its motivation is independent—pattern
matching is a general language capability that serves every type with variants.

## Motivation

### Evidence of the Current State (2026-09-03, v0.7.12 code; all resolved on 2026-09-27)

1. **Only literal patterns are real at the IR layer**. The AST already defines the complete pattern
   set, but IR generation implements only the `Literal` branch; all other patterns fall into a
   stub—loading the constant 0 for an equality comparison that never matches. When the scrutinee
   happens to be 0, it incorrectly matches the stub arm.
2. **The `match ok(v)/err(e)` example in stdlib.md is merely notional**.
3. **The exhaustiveness check is a no-op**. E1030/E1031 are registered in the code table but have no
   emission sites.
4. **Error-handling evolution is blocked** (RFC-013’s structured error modeling depends on variant
   destructuring).

### Design Goals

- **Variant destructuring is usable**: `match r { ok(v) => ..., err(e) => ... }` and destructuring
  of user-defined variant sets have consistent semantics across all execution paths.
- **Exhaustiveness is dependable**: E1030/E1031 are actually emitted, and a match with a missing
  branch is a compile error.
- **Stubs are eliminated**: unsupported patterns produce a compile-time error instead of silently
  taking the wrong path (#330 safety net—this transitional strategy is gradually replaced with real
  encoding during implementation, until all stubs have been removed).

## Proposal (Finalized and Implemented on 2026-09-27)

| Capability                             | Status | Description                                                                                                           |
| -------------------------------------- | ------ | --------------------------------------------------------------------------------------------------------------------- |
| Union variant patterns                 | ✅     | `Variant` / `Variant(binding)` / multi-payload `make(a, b)` + payload bindings brought into the arm scope             |
| Struct / Tuple patterns                | ✅     | Field patterns (shorthand binding / `name: subpattern`) and tuple patterns; all declared fields must be fully covered |
| Or patterns and guards                 | ✅     | `p1 \| p2` and `pat if cond`: an alternative-level failure chain, with a failed guard falling through to the next arm |
| Exhaustiveness checking                | ✅     | E1030 for missing branches and E1031 for unreachable arms, scoped to cover the variant set                            |
| Identifier pattern semantics confirmed | ✅     | Finalized as **binding** (see below)                                                                                  |

## Design Decisions

### Identifier Patterns: Bindings, Not Assignment or Comparison

The bare identifier `y` in `match x { y => ... }` is finalized as a **binding**—it introduces a new
name that captures the matched value and always matches (equivalent to a named wildcard). There are
three reasons:

1. **Structural argument**: an identifier in pattern position naturally has two roles—the
   discriminant position (`ok` in `ok(v)`, checked against the variant table) and the leaf position
   (`v` in `ok(v)`, a binding). A parameter list (lambda) has only the leaf position and is
   therefore unambiguous. A bare identifier occupies the discriminant position while also looking
   like the leaf position, which is where the ambiguity arises. YaoXiang has a static variant table:
   discriminant names are resolved by a table lookup (if the pattern head is a name or literal in
   the scrutinee’s variant set → discriminant; a bare name that does not match → binding), so no
   Rust-style capitalization convention is needed.
2. **Degeneracy of value comparison**: the notion that “an already-bound name in a pattern denotes
   equality” (unification semantics) is an artifact of the single-assignment tradition. In a mutable
   language, it is impossible to statically determine “whether it has been bound,” so this semantics
   does not hold. YaoXiang variables can be reassigned (`mut`) and follow Rust’s rule.
3. **The need to match an existing value belongs in a guard**: `n if n == threshold` (before guards
   were implemented, use an if chain).

**A binding is not an assignment** (the formulation agreed with the owner on 2026-09-27): a pattern
binding introduces a **new name**, is scoped to the arm, shadows an outer variable with the same
name, and expires upon leaving the arm (probe: an outer `v = 999` remains unchanged after `some(v)`
matches). Assignment rewrites an **existing** name (under the E2010/`mut` rules). Both coexist in
this language and are conceptually separate; `=` dispatches based on whether the name already exists
(spec §4.3: assignment takes precedence), while pattern positions belong exclusively to the binding
side.

### match Is an Expression, Not an Assignment Statement

`match` produces the value of the arm that matched (the value of the entire expression), and
`v = match ...` is merely ordinary binding syntax that captures it. The force of exhaustiveness
checking comes from “every arm must produce a value”: a missing shape = the receiving variable gets
no value = a compile error (E1030). A statement-style switch can only silently omit a branch.

### Arm Semantics and Implementation

An arm = a **labeled single-argument function**: `some(v) => body` ≈ `λv.body`, invoked only when
the argument has the `some` shape; its binding semantics come from “the left-hand side is in
parameter position.” It shares the same `=>` construct as lambda. In the implementation, an arm is
**not a closure**: the recursive IR pattern compiler (`compile_pattern`) inlines a test chain
(`VariantTag/LoadField/Eq + JmpIfNot`) and payload extraction (`VariantPayload`). A successful match
enters the arm body directly, while a failure jumps to the next arm—there is no call overhead.

### Or Patterns and Guards

- `p1 | p2`: alternatives are tried in order; if a non-final alternative fails, the next alternative
  is tried, and if one matches, the payload is extracted before proceeding directly to the arm body;
  if the final alternative fails, control falls through to the next arm. **All alternatives must
  have the same set of binding names** (E1033), and bindings with the same name share an arm-level
  preallocated register (the body necessarily reads the value written by the matching alternative).
- `pat if cond`: `cond` is evaluated after the pattern matches (**pattern bindings are visible to
  the guard**), and a false result falls through to the next arm. The guard condition must produce a
  `Bool`. **Arms with guards do not count toward exhaustiveness coverage** (a guard may fail, as in
  Rust), but a repeated variant arm with a guard remains reachable (it refines an earlier arm).

### Struct Patterns

In `Point { x, y: b }`, the field shorthand binds the same name, while `name: subpattern` is matched
recursively. **All declared fields must be fully covered** (E1034 for missing fields), unknown
fields are rejected (E1042), and repeating the same field reports E1032. Field elision with `..` and
generic struct patterns are not yet supported (see Open Questions).

### Variant Destructuring (Symmetric with RFC-010 Construction)

| Construction                       | Destructuring      | Payload representation                                                                                     |
| ---------------------------------- | ------------------ | ---------------------------------------------------------------------------------------------------------- |
| `Result(Int, String).ok(5)`        | `ok(v)`            | Single payload: direct binding                                                                             |
| `Pair.make(3, 4)`                  | `make(a, b)`       | Multiple payloads: Tuple packing and positional unpacking                                                  |
| `Color.red()` / `Option(T).none()` | `red()` / `none()` | Zero payloads: `pattern: None`, with an arity check (`ok()` on a payload-bearing variant reports an error) |

Payload type = the variant parameters after substitution with the scrutinee’s type arguments
(declaration order); nested patterns (`ok(some(v))` across sum types, `Point { pos: Tuple(a, b) }`
across structs) are recursively destructured according to their subtypes.

### Exhaustiveness and Reachability

**Irrefutable patterns** (without a guard; called fallback patterns in this section) are determined
structurally:

- `_` and identifier bindings are fallback patterns;
- tuple and struct patterns are fallback patterns if and only if all their subpatterns are fallback
  patterns;
- literals, ranges, and variant patterns are not fallback patterns.

**Variant coverage**: a zero-payload variant fully covers that variant; a payload-bearing variant
fully covers that variant only when its payload subpattern is a fallback pattern (`some(v)` /
`some(_)` covers `some`, whereas `some(5)` does not). Variant coverage applies only to that variant
and does not make the entire sum type a fallback pattern.

- **E1030 (missing branch, fully exhaustive)**: for a scrutinee of **any type**, coverage is checked
  when there is no fallback arm. For sum types, the variant set must be fully covered by unguarded
  union arms (arms with guards do not count because a guard may fail). For non-sum types, the value
  domain is open (Int/String/Char, etc.), literal arms cannot be exhaustive, and **a fallback arm is
  required**. Enumerable exception: two literal arms for Bool, `true` and `false`, are exhaustive;
  Void has no inhabitant values and is vacuously exhaustive. (Owner decision on 2026-09-27: a match
  without a fallback arm implicitly assumes that “no other values will occur”—do not make an
  assumption implicit where it should not be implicit; it must be written as `_`.)
- **E1031 (unreachable)**: any arm after a fallback arm; an unguarded variant arm fully covered by
  an earlier arm; an unguarded pattern structurally identical to an earlier arm (duplicate literal,
  duplicate range, or a struct/tuple pattern with the same structure). An or-pattern arm is
  reachable if at least one of its alternatives is reachable; E1031 is not reported merely because
  an individual alternative is covered.

Fallback arm = an unguarded irrefutable pattern.

### Diagnostics

| Code  | Meaning                                                                                 |
| ----- | --------------------------------------------------------------------------------------- |
| E1030 | Pattern set is not exhaustive (missing variants are listed)                             |
| E1031 | Unreachable pattern (after a fallback arm / duplicate variant / duplicate literal)      |
| E1032 | Duplicate pattern binding (the same binding name appears more than once in one pattern) |
| E1033 | Inconsistent or-pattern bindings (alternatives have different binding-name sets)        |
| E1034 | Struct pattern is missing fields                                                        |
| E3008 | IR-layer safety net retained (defensive branch, unreachable in normal programs)         |

### Boundaries with Assignment/Lambda (Anti-Confusion Note)

- Pattern binding ≠ assignment: introducing a new name vs. rewriting an existing name (E2010/`mut`);
- An or-pattern ≈ an extension of lambda application (semantic model), but it is implemented as
  inline jumps rather than closure calls;
- Literal patterns compile to an Eq + conditional-jump chain—the intuition of an “optimized if/elif”
  applies to literals; what match adds is shape discrimination and unpacked binding.

## Implementation Points

- parser: `parse_pattern` (variant-call reconstruction / struct-pattern `Ident { .. }` branch /
  restoration of nested or-patterns), `parse_match` or-pattern chain finalization + guards (the
  `no_fat_arrow` flag prevents `=>` from being treated as a lambda infix operator)
- typecheck: `check_match_expr` unified arm loop + `check_pattern` recursive checker (binding
  registration, guard Bool validation, exhaustiveness accounting)
- ir_gen: `compile_pattern` recursive pattern compiler + `sum_type_variants` mirror carrying payload
  types and `sum_type_param_names` (payload types are substituted according to the scrutinee’s
  arguments)
- test corpus: `02-type-system/aggregates/pattern_destructure.yx`, `pattern_or_guard.yx`; unit tests
  for E1030/E1031/E1032/E1033/E1034 (rfc011b.rs)

## Open Questions

- [x] Identifier pattern: bind a new variable or match an existing value? → **Bind** (the
      discriminant position is resolved by lookup in the variant table, with no capitalization
      convention); matching an existing value is delegated to a guard.
- [x] Scope of exhaustiveness: → **Fully exhaustive** (owner decision on 2026-09-27)—a non-sum type
      without a fallback arm also produces E1030, with only Bool’s two literal arms and Void as
      enumerable exceptions.
- [x] Should the stub’s erroneous match on a loaded 0 produce a compile-time error during the
      transition before it is fixed? → Yes (the #330 safety net); it has now been entirely replaced
      with real encoding.
- [ ] Is struct-pattern `..` field elision (partial fields + fallback) needed? (It affects the
      field-coverage rules.)
- [ ] Generic struct patterns (`Box { v, n }` on a `Box(Int)` value) remain undecided—currently
      rejected upfront by typecheck.
- [ ] `non_exhaustive`-style attributes (the breaking radius of extending std variant sets for user
      matches) remain undecided.

## Related

- The evolution section of RFC-013, “Runtime Error Values and Code Propagation”
  (`Error { kind, message }` depends on this RFC)
- RFC-036 Testing Model (how to write matches when test assertions exercise error branches)
- RFC-011b Phase 2 (`?` interfaceization and moving Result/Option into std: exhaustiveness checking
  over this RFC’s variant set follows the `sum_types` mirror, so the determination does not depend
  on type ownership)

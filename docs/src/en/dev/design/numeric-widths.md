---
title: 'Numeric Width and Conversion Design (B1)'
description:
  'Coordinated design of the B1 width lattice, explicit lossy conversions, T2+ overflow semantics,
  and refined types in the standard library'
---

# Numeric Width and Conversion Design (B1)

> Status: design draft. This document is a coordination draft, not the RFC proper; the normative
> language rules are those in the amendments to
> [RFC-010](../../rfc/accepted/010-unified-type-syntax.md) and
> [RFC-011](../../rfc/accepted/011-generic-type-system.md).
>
> Related: [Verification Core Design Outline](./verification.md) §1.2.1, §3.2, §9.3;
> [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md) §4, §8;
> [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md) §5.8; the phase contracts of
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).
>
> Confirmed baseline: **B1 width lattice**, **T2+ runtime wrap + NoOverflow within proof
> boundaries**, and **default refined types in the standard library**. Items still awaiting
> adjudication are concentrated in Section 16.

## 1. Scope and Non-Goals

### 1.1 Scope

This design covers numeric type widths, conversions, operators, literals, overflow, and their
interfaces with the IR, runtime, FFI, and proof system:

- Widths: `Int8`, `Int16`, `Int32`, `Int64`, `Float32`, `Float64`;
- Aliases: `Int` = `Int64`, `Float` = `Float64`;
- Operators: arithmetic, comparison, bitwise, and shift operations;
- Sites: literals, assignments, arguments, returns, fields, container elements, constant folding,
  and FFI;
- Compiler artifacts: IR, bytecode, interpreter, and AOT/LLVM;
- Verification layer: refinement predicates, proof obligations, SMT/bit-vectors, and proof search;
- Standard library: default refined types, checked/wrapping operations, and a proof library.

### 1.2 Non-Goals

- Unsigned integers and `Int128`: the current SPEC explicitly has no such type names (see the
  [Type System Reference](../../reference/language-spec/type-system.md)); this design does not add
  them.
- Decimal, fixed-point, and arbitrary-precision integers: outside the scope of this design. If the
  proof layer requires non-wrapping mathematical integers, they should be handled through a separate
  type/library design.
- Units, dimensions, and quotient types: these belong to L4 domain libraries; this design retains
  only width and precision interfaces.
- Width polymorphism (`forall w. Int(w)`): unsupported in v1; see §6.3.
- Automatic runtime overflow traps: ruled out; see §8.

## 2. Current-State Audit

### 2.1 Confirmed Facts

| Location           | Current behavior                                                                                                   | Evidence                                        |
| ------------------ | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| `MonoType`         | `Int(usize)` and `Float(usize)` carry the width; the `Int`/`Float` aliases resolve to 64 bits                      | `src/frontend/core/types/mono.rs`               |
| Arithmetic result  | `Int ⊕ Int` returns the left operand's type; `Float ⊕ Float` does likewise                                         | `arithmetic_result_ty`                          |
| Mixed Int/Float    | The result is always `Float(64)`                                                                                   | `arithmetic_result_ty`                          |
| Equality           | `unify` requires `n1 == n2` for `Int(n1)` and `Int(n2)`                                                            | `TypeConstraintSolver::unify`                   |
| Operator interface | Built-in scalar matching compares variants and is width-insensitive                                                | `operator_interfaces`                           |
| Literals           | Integer literals default to `Int(64)`; expected-type propagation is limited                                        | Inference/signature path                        |
| Interpreter        | `RuntimeValue::Int(i64)` provides a unified representation; `int_op` uses checked operations only for i64 overflow | `src/backends/interpreter/executor/executor.rs` |
| `Cast` instruction | Converts by runtime type_id (Int/Float/Bool/String/Char/Void), not by numeric width                                | `src/backends/interpreter/executor/ops/misc.rs` |
| Refinement proofs  | Only `Refined`/evidence/specification sites enter the proof pipeline; ordinary `Int64` generates no obligations    | `src/frontend/core/sema/layers/predicate.rs`    |

### 2.2 Reproduced Leaks (C-03)

| Scenario                                    | Current behavior                                  | Expected                                                                                     |
| ------------------------------------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `(a: Int32, b: Int64) -> Int32 = a + b`     | Passes                                            | Under B1, `a + b` is `Int64`; returning `Int32` requires explicit narrowing, otherwise E1002 |
| `(a: Int32, b: Int64) -> Int64 = a + b`     | Reports E1012 found int32                         | Under B1, the result should be `Int64` and pass                                              |
| `(a: Int32) -> Void = { b: Float64 = a }`   | Passes                                            | An explicit conversion is required, otherwise an error is reported                           |
| Refinement obligations after branch merging | Silently skipped                                  | An error must be reported when the obligation cannot be proved (P1-03)                       |
| Unknown type from `dict.new()`              | IR lowers to `TypeRef("?")`, and the check passes | The verification site rejects it (P1-04)                                                     |
| Bare SMT `unsat` / Bool proof function      | Allowed through directly                          | A kernel certificate/proof artifact is required; otherwise Unproven (P2)                     |

### 2.3 Test Matrix Still Required

The current-state audit also needs to cover:

- 4 Int widths × 4 Int widths;
- 2 Float widths × 2 Float widths;
- Int × Float;
- Operators `+ - * / %`, comparisons, bitwise operations, and shifts;
- Literals, assignments, arguments, returns, fields, container elements, and constant folding;
- IR value types, interpreter results, AOT results, and FFI boundaries;
- Whether each site enters the proof system and whether it generates `NoOverflow`/`InRange`.

Audit results will be entered in Appendix A. Until the matrix is complete, the rule tables in this
design count only as “proposals pending validation.”

## 3. Type Model

### 3.1 Widths and Aliases

- Numeric types are **concrete types with distinct identities**: `Int(8)`, `Int(16)`, `Int(32)`,
  `Int(64)`, `Float(32)`, and `Float(64)`.
- `Int` is an alias for `Int64`, and `Float` is an alias for `Float64`; aliases do not create new
  types.
- There is no `Uint` and no `Int128`; use a library type or a future design when a wider integer is
  needed.
- Numeric types carry no nominal provenance; they are distinguished by name and width.

### 3.2 Partial Order and Join

Widths within the same family are ordered by value range/precision:

```text
Int8 < Int16 < Int32 < Int64
Float32 < Float64
```

Join rules:

| Left       | Right      | Result                                |
| ---------- | ---------- | ------------------------------------- |
| `Int(a)`   | `Int(b)`   | `Int(max(a,b))`                       |
| `Float(a)` | `Float(b)` | `Float(max(a,b))`                     |
| `Int`      | `Float`    | No join; explicit conversion required |

`Int ⊕ Float` has no defined implicit result. Mixed arithmetic must use explicit conversion to avoid
silent precision loss; this distinguishes B1 from C-style usual arithmetic conversions.

### 3.3 Subtyping

`T ⊑ U` holds only for upward widening within the same family:

- `Int(a) ⊑ Int(b)` when `a <= b`;
- `Float(a) ⊑ Float(b)` when `a <= b`;
- It does not hold across families;
- It does not hold for narrowing; an explicit conversion is required.

## 4. Conversions

### 4.1 Classification

| Category          | Example                              | Implicit  | Semantics                                                                |
| ----------------- | ------------------------------------ | --------- | ------------------------------------------------------------------------ |
| Lossless widening | `Int32 → Int64`, `Float32 → Float64` | Allowed   | Insert `Widen`                                                           |
| Lossy narrowing   | `Int64 → Int32`, `Float64 → Float32` | Forbidden | `as` truncation/rounding, or checked conversion                          |
| Int → Float       | `Int64 → Float64`                    | Forbidden | May lose precision; verification requires proof or explicit acceptance   |
| Float → Int       | `Float64 → Int64`                    | Forbidden | Truncation/rounding rules to be determined separately; checked preferred |

### 4.2 Conversion Matrix

| From → To             | Ordinary code            | Verified code                                           |
| --------------------- | ------------------------ | ------------------------------------------------------- |
| Same-family widening  | Implicit                 | Implicit; generates a `Widen` item                      |
| Same-family narrowing | Explicit `as` or checked | Checked, or prove `InRange`                             |
| Int → Float           | Explicit `to_float`/`as` | Prove exact representability, or explicitly accept loss |
| Float → Int           | Explicit `as` or checked | Checked, or prove truncation semantics                  |

### 4.3 Two Exits from Narrowing

- `x as Int32`: explicit truncation/wrapping. It is available in ordinary code, but verified code
  treats it as a low-level escape hatch, and lossy conversions require a separate audit.
- `to_int32_checked(x)`: returns `Option(Int32)` or `Result`; callers must handle `None`. Verified
  code should prefer this form.
- `InRange`/`FitsInt32` refinement: proves that the value lies within the target width's range,
  permitting an implicit/checked conversion.

## 5. Literals and Constant Evaluation

- With an expected numeric type, a literal takes the expected type and undergoes a range check; an
  out-of-range value reports E4011.
- Without an expected type, integers default to `Int64` and floating-point literals default to
  `Float64`.
- Under an `Int32` expectation, `1` is an `Int32`; it does not first become `Int64` and then undergo
  narrowing.
- A floating-point literal under a `Float32` expectation is checked for exact representability. If
  it is not exactly representable, ordinary code may round it, while verified code requires explicit
  acceptance.
- Constant folding evaluates at the target width; overflow is reported as E4011 at compile time and
  is not deferred to runtime.

## 6. Operators and Inference

### 6.1 Result Types

| Operator                     | Rule                                                                                                                       |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Arithmetic `+ - * / %`       | Same-family join; both operands are widened to the result; the result type is no longer the left operand's type            |
| Comparison `== != < <= > >=` | Same-family join; result is `Bool`                                                                                         |
| Bitwise `&\|\^`              | Int only; result is the join                                                                                               |
| Shift `<< >>`                | The left operand determines the result width; the right operand uses Int; out-of-range shift counts are defined separately |

Integer division truncates. A constant division by zero reports E4011, while a runtime division by
zero reports E6001. Floating-point division follows IEEE semantics.

### 6.2 Operator Dispatch

v1 uses a **single built-in join table**:

- Look up by operand width/family to obtain the result type and the widenings to insert;
- Do not fix types by operand position;
- Do not write separate width mappings in multiple modules;
- Once GATs/type families mature in the future, the table may move to a type-level `Widen` function,
  with no semantic change.

### 6.3 Generic Numeric Values

v1 supports only concrete widths plus defaulting:

- Numeric literals in generic functions default to `Int64`/`Float64`;
- When another width is needed, annotate it explicitly or have it propagated from the call site;
- Width polymorphism `forall w. Int(w)` and width-constraint solving are deferred to a later design.
  No width variables are introduced currently, to prevent the inference scope from getting out of
  control.

## 7. Assignments, Arguments, Returns, and Fields

- For target type `U` and source type `T`, require `T ⊑ U` or an explicit conversion.
- Otherwise, report E1002 with wording that says “narrowing from Int64 to Int32 requires an explicit
  `as` or checked conversion.”
- Container elements, array lengths, and FFI parameters/returns follow the same rule.
- Function return and parameter positions do not permit implicit narrowing; upward widening is
  allowed.

## 8. Overflow: T2+

### 8.1 Proof Boundaries

The proof system is entered only at the following sites:

- Constraints on `Refined` types;
- Evidence field/construction-site obligations;
- Parameters, returns, and bodies of proof functions;
- Specification/type-family bodies, contracts, loop invariants, and termination measures.

Ordinary `Int64` has no refinement vocabulary and therefore does not enter the proof system.

### 8.2 Outside the Boundary

- `Int(w)` is a machine integer; `+ - *` wrap modulo 2^w;
- Runtime traps are not inserted automatically;
- No `NoOverflow` VC is generated;
- Overflow detectable during constant folding reports E4011 at compile time;
- `checked_*` returns `Option`, while `wrapping_*` explicitly declares wrapping.

### 8.3 Inside the Boundary

- Arithmetic in refinements/specifications is interpreted as mathematical integers;
- When arithmetic enters a proof goal, a `NoOverflow` side condition is generated as needed;
- Narrowing generates `InRange`;
- Failure to prove is a compile-time error of the E4023/E2031 kind, not a runtime error;
- Explicit `Wrapping`/bit-vector mode does not generate `NoOverflow` and is interpreted as
  `bvadd`/`bvmul`.

“On demand” means that the proof goal or symbolic execution must actually use the arithmetic; it
does not mean generating a condition for every `+` in a function body.

### 8.4 Runtime Representation

v1 recommends **canonical i64 + width semantics** (see Q6):

- The interpreter retains `RuntimeValue::Int(i64)`, but every `Int(w)` value must be within the
  range for `w` at type boundaries;
- Operations, assignments, and casts mask or truncate to the width;
- Debug assertions and tests lock in the invariant that “every `Int(w)` value is in range”;
- Integer widths in AOT/LLVM must agree with the type layer, or their equivalence must be explicitly
  proved;
- If a value-level width representation is needed later, it should have a separate design; this
  design must not mix two representations.

## 9. Compiler and Standard Library Boundaries

### 9.1 Core/Compiler

Only the following mechanisms are retained:

- Numeric types and widths, joins, casts, and wrap runtime semantics;
- Literal range checking and constant folding;
- Refinement type checking, VC generation, and the kernel;
- The lookup mechanism used by the registry-based verification prelude.

The compiler does not know the business meaning of `Positive`, `Money`, or `NoOverflow`.

### 9.2 Standard Library

Default refined types, checked/wrapping operations, and proof lemmas all live in `std.int`:

```yaoxiang
Positive: (x: Int64) -> Type = { x > 0 }
NonNegative: (x: Int64) -> Type = { x >= 0 }
NonZero: (x: Int64) -> Type = { x != 0 }

FitsInt32: (x: Int64) -> Type = {
    x >= -2147483648 && x <= 2147483647
}
```

`NoOverflow` also belongs in the standard library. Its definition requires a non-wrapping arithmetic
foundation; v1 uses a bit-vector formula. Signed addition overflow can be determined using two's
complement, where `result = a + b` is the post-wrap result:

```text
overflow(a, b) = ((a ^ result) & (b ^ result)) < 0
NoOverflowAdd(a, b) = !overflow(a, b)
```

Int8/16/32 can first be widened to Int64 and then range-checked; Int64 uses the bit-vector formula.
The multiplication-overflow formula is more complex, so `NoOverflowMul64` may initially be
registered as a library lemma and handled in a later design; v1 should not pretend to cover it.

### 9.3 Registry-Based Verification Prelude

std exports a predicate table with fixed names/signatures:

- `NoOverflowAdd8/16/32/64`, `NoOverflowSub8/16/32/64`, `NoOverflowMul8/16/32/64`;
- `FitsInt8/16/32` (source type `Int64`);
- `FitsFloat32` (source type `Float64`).

When the compiler encounters arithmetic in a proof context, it looks up by “result width + operator”
and generates an application of the corresponding predicate. Names and signatures are a stable
contract (fully qualified names; aliases do not change identity); std defines the predicates and
supplies the lemmas. In verification mode, if the prelude has not been loaded, the compiler reports
an error directly rather than silently skipping it.

### 9.4 Proof Library

`@std/int` provides lemmas:

```text
no_overflow_add32_of_le: ...
fits_int32_of_bounds: ...
add_comm: ...
```

Lemmas are checked by the kernel; the compiler does not hard-code proofs.

## 10. IR, Bytecode, Interpreter, and AOT

- IR value types retain `Int(w)`/`Float(w)`;
- Explicit `Widen`/`Narrow`/`IntToFloat`/`FloatToInt` nodes are inserted;
- The existing `Cast` instruction performs only runtime type_id conversion and is not a numeric
  width conversion; new numeric cast semantics or a new instruction is required;
- When the interpreter uses a unified i64 representation, it applies a per-width mask at every type
  boundary;
- Verify AOT/LLVM integer widths point by point: i8/i16/i32/i64 must agree with the type layer, or
  their equivalence must be explicitly proved;
- FFI maps exactly according to the C ABI, with explicit conversions at boundaries.

## 11. FFI and std

- C `int` → `Int32`, `long` → `Int64`, `float` → `Float32`, `double` → `Float64`;
- FFI arguments/returns do not permit implicit narrowing/widening; use explicit conversions at the
  boundary;
- `std.int` provides `checked_*`, `wrapping_*`, conversion functions, and refined types;
- The standard library's own specifications and lemmas go through the verification layer rather than
  compiler special cases.

## 12. Verification Layer Interactions

- Within proof boundaries, arithmetic is interpreted as mathematical integers, with `NoOverflow` as
  a side condition;
- Outside proof boundaries, machine integers wrap and no VC is generated;
- Bit-vector mode is used for explicit `Wrapping` or specifications that require modular arithmetic;
- SMT/search: interval analysis first discharges simple cases; complex cases proceed through linear
  arithmetic/bit-vectors;
- Failure to prove is `Unproven`, with diagnostics containing the proposition, reason, and location;
- The only exit for `Proved` is the kernel; a producer submits only candidates.

## 13. Diagnostics

| Scenario                                                        | Code                                       |
| --------------------------------------------------------------- | ------------------------------------------ |
| Width mismatch/implicit narrowing                               | E1002                                      |
| Literal/constant overflow                                       | E4011                                      |
| `NoOverflow`/`InRange` cannot be proved within proof boundaries | E4023 (general) or E2031 (refinement path) |
| Division by zero (constant)                                     | E4010                                      |
| Division by zero (runtime)                                      | E6001                                      |

No new diagnostic codes are introduced. If the implementation finds that a dedicated code is needed,
register it under RFC-013 and add a separate entry.

## 14. Migration and Baseline

- Behavior of code using a single width remains unchanged;
- Under B1, mixed-width code may begin to fail or have its result type changed; classify each case
  as either a “bug fix” or an “intended break”;
- Corpus diffs and IR snapshots are regenerated in the same commit, with manual diff review;
- The `Int`/`Float` aliases remain 64-bit and do not change the existing defaults;
- Ordinary code does not generate `NoOverflow` VCs; verified code gains obligations, which must be
  recorded in the migration table.

## 15. Coverage Matrix and Acceptance

The rows/columns of the coverage matrix are:

- Rows: `Int8/16/32/64`, `Float32/64`, and Int×Float;
- Columns: literals, `+ - * / %`, comparisons, bitwise operations, shifts, assignments, arguments,
  returns, fields, constant folding, IR, interpreter, AOT, FFI, refinement predicates, `NoOverflow`,
  `InRange`, and checked/wrapping.

Every cell must specify “rule + test + gate”; cells without a rule/test must be explicitly
registered as “unsupported.” Acceptance of B1 is not “addition passes,” but matrix closure.

## 16. Open Questions and Pending Decisions

| #   | Question                      | Options                                      | Recommendation                             |
| --- | ----------------------------- | -------------------------------------------- | ------------------------------------------ |
| Q1  | Should Int↔Float be explicit? | Explicit / implicit conversion to Float64    | Explicit                                   |
| Q2  | Narrowing exit                | Only `as` / only checked / both              | Both                                       |
| Q3  | Generic numeric values        | Concrete widths in v1 / width polymorphism   | Concrete widths in v1                      |
| Q4  | `NoOverflowMul64`             | Bit-vector formula / library lemma / MathInt | Start with a library lemma; complete later |
| Q5  | Overflow in ordinary code     | No VC / optional lint / default error        | No VC + optional lint                      |
| Q6  | Runtime representation        | Canonical i64 + mask / value-level width     | Canonical i64 + mask (v1)                  |
| Q7  | Out-of-range shifts           | Truncate / error / checked                   | To be decided                              |
| Q8  | `as` from float to integer    | Truncate / round / checked                   | Prioritize checked; `as` truncates         |

## Appendix A: Current-State Probe Table

To be completed. Record probe commands, source code, and actual output in the C-03 format; do not
include private paths.

## Appendix B: Width/Join Matrix

| Left \ Right | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| ------------ | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8         | Int8  | Int16 | Int32 | Int64 | Error   | Error   |
| Int16        | Int16 | Int16 | Int32 | Int64 | Error   | Error   |
| Int32        | Int32 | Int32 | Int32 | Int64 | Error   | Error   |
| Int64        | Int64 | Int64 | Int64 | Int64 | Error   | Error   |
| Float32      | Error | Error | Error | Error | Float32 | Float64 |
| Float64      | Error | Error | Error | Error | Float64 | Float64 |

## Appendix C: `std.int` Predicate Signatures (Draft)

```text
Positive: (x: Int64) -> Type
NonNegative: (x: Int64) -> Type
NonZero: (x: Int64) -> Type
FitsInt8: (x: Int64) -> Type
FitsInt16: (x: Int64) -> Type
FitsInt32: (x: Int64) -> Type
FitsFloat32: (x: Float64) -> Type
NoOverflowAdd8/16/32/64: (a: Intw, b: Intw) -> Type
NoOverflowSub8/16/32/64: (a: Intw, b: Intw) -> Type
NoOverflowMul8/16/32/64: (a: Intw, b: Intw) -> Type
```

Signatures will be adjusted during the implementation round to reflect the actual type
parameters/width parameters; names and fully qualified identity remain stable.

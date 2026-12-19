---
title: 'Numeric Widths and Conversion Design (B1)'
description:
  'Coordinated design of the B1 width lattice, explicit lossy conversions, T2+ overflow semantics,
  and refinement types in the standard library'
---

# Numeric Widths and Conversion Design (B1)

> Status: design draft. This document is a coordination draft, not the text of an RFC;
> language-visible rules are governed by the amendments to
> [RFC-010](../../rfc/accepted/010-unified-type-syntax.md),
> [RFC-011](../../rfc/accepted/011-generic-type-system.md).
>
> Related: [Verification Core Design Outline](./verification.md) §1.2.1, §3.2, §9.3;
> [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md) §4, §8;
> [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md) §5.8; the phase contracts of
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).
>
> Confirmed baseline: **B1 width lattice**, **T2+ runtime wrap + NoOverflow within proof
> boundaries**, **default refinement types in the standard library**. Items still awaiting a
> decision are concentrated in Section 16.

## 1. Scope and Non-Goals

### 1.1 Scope

This design covers the widths, conversions, operators, literals, and overflow behavior of numeric
types, as well as their interfaces with the IR, runtime, FFI, and proof system:

- Widths: `Int8`, `Int16`, `Int32`, `Int64`, `Float32`, `Float64`;
- Aliases: `Int` = `Int64`, `Float` = `Float64`;
- Operators: arithmetic, comparison, bitwise, and shift;
- Positions: literals, assignments, parameters, returns, fields, container elements, constant
  folding, and FFI;
- Compiler outputs: IR, bytecode, interpreter, and AOT/LLVM;
- Verification layer: refinement predicates, proof obligations, SMT/bit-vector reasoning, and proof
  search;
- Standard library: default refinement types, checked/wrapping operations, and a proof library.

### 1.2 Non-Goals

- Unsigned integer types and `Int128`: the current SPEC explicitly has no such type names (see the
  [Type System Reference](../../reference/language-spec/type-system.md)), and this design does not
  add them.
- Decimal, fixed-point, and arbitrary-precision integers: outside the scope of this design. If the
  proof layer requires non-wrapping mathematical integers, they should be designed separately as an
  independent type/library.
- Units, dimensions, and quotient types: these belong to L4 domain libraries; this design retains
  only the width and precision interfaces.
- Width polymorphism (`forall w. Int(w)`): unsupported in v1; see §6.3.
- Automatic runtime overflow traps: the decision is not to use them; see §8.

## 2. Current-State Audit

### 2.1 Confirmed Facts

| Location                           | Current behavior                                                                                                                                                            | Evidence                                        |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| `MonoType`                         | `Int(usize)` and `Float(usize)` carry the width; the `Int`/`Float` aliases resolve to 64 bits                                                                               | `src/frontend/core/types/mono.rs`               |
| Arithmetic result                  | `Int ⊕ Int` returns the left operand's type; `Float ⊕ Float` does the same                                                                                                  | `arithmetic_result_ty`                          |
| Mixed Int/Float                    | The result is always `Float(64)`                                                                                                                                            | `arithmetic_result_ty`                          |
| Equality                           | `unify` requires `n1 == n2` for `Int(n1)` and `Int(n2)`                                                                                                                     | `TypeConstraintSolver::unify`                   |
| Operator interface                 | Built-in scalar matching compares variants and is width-insensitive                                                                                                         | `operator_interfaces`                           |
| Literals                           | Integer literals default to `Int(64)`; literals for widths other than 64 bits are rejected at return, annotation, and argument positions, with no expected-type propagation | Appendix A.5                                    |
| Assignment                         | Integer assignment accepts only the same width; `Int8/16/32/64 → Float32/64` is accepted (implicit Int→Float); there is no widening between Float widths                    | Appendix A.4                                    |
| Parameters                         | Different integer widths are rejected; `Int32 → Float64` is accepted; `Float32 → Float64` is rejected                                                                       | Appendix A.4                                    |
| Fields                             | Only exactly matching types are accepted; both `Int32 → Int64` and `Int32 → Float64` are rejected                                                                           | Appendix A.4                                    |
| Container construction             | `Vec(T)(a)` does not check the element type: both String in `Vec(Int64)` and Int64 in `Vec(Int32)` pass                                                                     | Appendix A.4                                    |
| Constant overflow/division by zero | `x: Int64 = MAX; x + 1` passes; `1 / 0` passes; neither is reported at compile time                                                                                         | Appendix A.6                                    |
| `as`                               | Parsing succeeds, but IR generation reports E3005 unhandled expression                                                                                                      | Appendix A.6                                    |
| Interpreter                        | `RuntimeValue::Int(i64)` is the unified representation; `int_op` uses checked operations, covering only i64 overflow                                                        | `src/backends/interpreter/executor/executor.rs` |
| `Cast` instruction                 | Converts according to the runtime type_id (Int/Float/Bool/String/Char/Void), not according to numeric width                                                                 | `src/backends/interpreter/executor/ops/misc.rs` |
| Refinement proofs                  | Only `Refined`/evidence/specification positions enter the proof pipeline; ordinary `Int64` generates no obligations                                                         | `src/frontend/core/sema/layers/predicate.rs`    |

### 2.2 Reproduced Leaks (C-03)

| Scenario                                  | Current behavior                             | Expected                                                                                     |
| ----------------------------------------- | -------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `(a: Int32, b: Int64) -> Int32 = a + b`   | Passes                                       | Under B1, `a + b` is `Int64`; returning `Int32` requires explicit narrowing, otherwise E1002 |
| `(a: Int32, b: Int64) -> Int64 = a + b`   | Reports E1012 found int32                    | Under B1, the result should be `Int64`, and the program should pass                          |
| `(a: Int32) -> Void = { b: Float64 = a }` | Passes                                       | An explicit conversion is required, otherwise an error is reported                           |
| Refinement obligations after a merge      | Silently skipped                             | An error must be reported if it cannot be proven (P1-03)                                     |
| Unknown type of `dict.new()`              | IR receives `TypeRef("?")`, and check passes | The verification position must reject it (P1-04)                                             |
| Bare SMT `unsat` / Bool proof function    | Allowed through directly                     | A kernel certificate/proof item is required, otherwise Unproven (P2)                         |

### 2.3 Audit Scope and Remaining Work

The type-checking surfaces covered in Appendix A are:

- 4 Int widths × 4 Int widths, 2 Float widths × 2, and Int × Float;
- Operators `+ - * / %`, comparison, bitwise, and shift (representative width pairs);
- Literals, assignment, return, parameters, fields, container construction, constant
  overflow/division by zero, and `as`.

Still required:

- IR value types, interpreter runtime values, and AOT widths;
- Overflow behavior in constant folding (whether it wraps and at which layer);
- Actual Float32 storage and arithmetic precision;
- FFI boundary widths;
- Whether each position enters the proof system and whether it generates `NoOverflow`/`InRange`.

The conclusions in Appendix A form the before baseline for the B1 rules; the rule tables must not be
based on current behavior.

## 3. Type Model

### 3.1 Widths and Aliases

- Numeric types are **concrete types with distinct identities**: `Int(8)`, `Int(16)`, `Int(32)`,
  `Int(64)`, `Float(32)`, and `Float(64)`.
- `Int` is an alias for `Int64`, and `Float` is an alias for `Float64`; aliases do not create new
  types.
- There is no `Uint` and no `Int128`; use a library type or a future design when a wider integer is
  required.
- Numeric types have no nominal hierarchy; they are distinguished by name and width.

### 3.2 Partial Order and Join

Widths within the same family are ordered by value range/precision:

```text
Int8 < Int16 < Int32 < Int64
Float32 < Float64
```

Join rules:

| Left       | Right      | Result                                      |
| ---------- | ---------- | ------------------------------------------- |
| `Int(a)`   | `Int(b)`   | `Int(max(a,b))`                             |
| `Float(a)` | `Float(b)` | `Float(max(a,b))`                           |
| `Int`      | `Float`    | No join; an explicit conversion is required |

`Int ⊕ Float` does not define an implicit result. Mixed arithmetic must use an explicit conversion
to avoid silently losing precision. This is the boundary between B1 and C-style usual arithmetic
conversions.

### 3.3 Subtyping

`T ⊑ U` holds only for upward widening within the same family:

- `Int(a) ⊑ Int(b)` when `a <= b`;
- `Float(a) ⊑ Float(b)` when `a <= b`;
- It does not hold across families;
- Narrowing does not hold and requires an explicit conversion.

## 4. Conversions

### 4.1 Classification

| Category          | Example                              | Implicit   | Semantics                                                                       |
| ----------------- | ------------------------------------ | ---------- | ------------------------------------------------------------------------------- |
| lossless widening | `Int32 → Int64`, `Float32 → Float64` | Allowed    | Insert `Widen`                                                                  |
| lossy narrowing   | `Int64 → Int32`, `Float64 → Float32` | Prohibited | `as` truncates/rounds, or use a checked conversion                              |
| Int → Float       | `Int64 → Float64`                    | Prohibited | Precision may be lost; verification requires proof or explicit acceptance       |
| Float → Int       | `Float64 → Int64`                    | Prohibited | Truncation/rounding rules are to be determined; checked conversion is preferred |

### 4.2 Conversion Matrix

| From → To          | Ordinary code            | Verification code                                           |
| ------------------ | ------------------------ | ----------------------------------------------------------- |
| Same-family widen  | Implicit                 | Implicit; generates a `Widen` term                          |
| Same-family narrow | Explicit `as` or checked | Checked, or prove `InRange`                                 |
| Int → Float        | Explicit `to_float`/`as` | Prove exact representability, or explicitly accept the loss |
| Float → Int        | Explicit `as` or checked | Checked, or prove the truncation semantics                  |

### 4.3 Two Outlets for Narrowing

- `x as Int32`: explicit truncation/wraparound. It may be used in ordinary code, while verification
  code treats it as a low-level escape hatch; lossy conversions require separate auditing.
- `to_int32_checked(x)`: returns `Option(Int32)` or `Result`; the caller must handle `None`.
  Verification code should prefer this form.
- `InRange`/`FitsInt32` refinements: prove that the value lies within the target width's range,
  allowing an implicit/checked conversion.

Current status: `as` parses successfully, but IR generation reports E3005 `unhandled expression`
(Appendix A.6). When implementing B1, numeric casts must first be lowered to IR nodes; otherwise,
`as` is only a syntactic placeholder.

## 5. Literals and Constant Evaluation

- With an expected numeric type: the literal takes that type and is range-checked; an out-of-range
  value reports E4011.
- Without an expected type: integers default to `Int64`, and floating-point values default to
  `Float64`.
- A literal `1` under an `Int32` expectation is an `Int32`, not an `Int64` followed by narrowing.
- Under a `Float32` expectation, a floating-point literal is checked for exact representability; if
  it is not exactly representable, ordinary code may round it, while verification code requires
  explicit acceptance.
- Constant folding evaluates at the target width; compile-time overflow reports E4011 rather than
  being deferred to runtime.

## 6. Operators and Inference

### 6.1 Result Types

| Operator                     | Rule                                                                                                                        |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Arithmetic `+ - * / %`       | Same-family join; widen both operands to the result; the result type is no longer taken from the left operand               |
| Comparison `== != < <= > >=` | Same-family join; result is `Bool`                                                                                          |
| Bitwise `&\|\^`              | Int only; the result is the join                                                                                            |
| Shift `<< >>`                | The left operand determines the result width; the right operand uses Int; out-of-range shift amounts are defined separately |

Integer division truncates: `/` truncates toward zero; `%` is modulo, with the result sign following
the divisor (RFC-011b). Constant division by zero is an error, and runtime division by zero reports
E6001. Floating-point division follows IEEE semantics. The verification layer explicitly rewrites
`/` and `%` according to their respective semantics (§12).

### 6.2 Operator Dispatch

v1 uses a **single built-in join table**:

- Look up the table by operand width/family to obtain the result type and any inserted widen
  operations;
- Do not determine types by operand position;
- Do not maintain separate width mappings in multiple modules;
- Once GATs/type families mature, the table may be migrated to a type-level `Widen` function, but
  the semantics remain unchanged.

### 6.3 Generic Numerics

v1 supports only concrete widths plus defaulting:

- Numeric literals in generic functions default to `Int64`/`Float64`;
- Other widths require explicit annotations. The mechanism for “propagation from the call site” is
  undecided—immediately defaulting to `Int64` causes a call site monomorphized to `Int32` to trigger
  narrowing at return and assignment positions; see Q10;
- Width polymorphism `forall w. Int(w)` and width-constraint solving are deferred to a later design.
  Width variables are not introduced now, to prevent the inference scope from getting out of
  control.

## 7. Assignment, Parameters, Returns, and Fields

- For target type `U` and source type `T`, require `T ⊑ U`, or use an explicit conversion.
- Otherwise, report E1002 with a message stating, “A conversion from Int64 to Int32 requires an
  explicit `as` or checked conversion.”
- Container elements, array lengths, and FFI parameters/returns follow the same rule.
- Currently, `Vec(T)(...)` does not check element types (Appendix A.4); B1 must add an element-type
  check at the container construction entry point and must not rely on the constructor to admit the
  value.
- Function return and parameter positions do not permit implicit narrowing; upward widening is
  permitted.

## 8. Overflow: T2+

### 8.1 Proof Boundary

The proof system enters only in the following positions:

- Constraints on `Refined` types;
- Obligations at evidence fields/construction points;
- Parameters, returns, and bodies of proof functions;
- Specification/type-family bodies, contracts, loop invariants, and termination measures.

Ordinary `Int64` has no refinement terms and does not enter the proof system.

### 8.2 Outside the Boundary

- `Int(w)` is a machine integer; `+ - *` wraps modulo 2^w;
- Runtime traps are not inserted automatically;
- No `NoOverflow` VC is generated;
- Overflow detectable at compile time through constant folding reports E4011;
- `checked_*` returns `Option`, and `wrapping_*` explicitly declares wraparound.

### 8.3 Inside the Boundary

- Arithmetic in refinements/specifications is interpreted as mathematical integers;
- When arithmetic enters a proof goal, a `NoOverflow` side condition is generated as needed;
- Narrowing generates `InRange`;
- Failure to prove is a compile-time error (such as E4023/E2031), not a runtime error;
- Explicit `Wrapping`/bit-vector mode does not generate `NoOverflow` and is interpreted according to
  `bvadd`/`bvmul`.

“As needed” means that the condition is generated only when a proof goal/symbolic execution actually
uses the arithmetic, not for every `+` in a function body.

### 8.4 Runtime Representation

v1 recommends **canonical i64 + width semantics** (see Q6):

- The interpreter retains `RuntimeValue::Int(i64)`, but every `Int(w)` value must lie within the
  range for `w` at type boundaries;
- Operations, assignments, and casts wrap according to width: truncate to `w` bits, then sign-extend
  signed types (masking alone turns negative numbers into huge positive numbers);
- Debug assertions and tests pin down the invariant that every `Int(w)` value is within range;
- AOT/LLVM integer widths must match the type layer, or equivalence must be explicitly proven;
- If a value-level width representation is required later, it should be designed separately; this
  design must not mix two representations.

## 9. Compiler and Standard Library Boundaries

### 9.1 Core/Compiler

Retain only the following mechanisms:

- Numeric types and widths, join, cast, and runtime wrap semantics;
- Literal range checks and constant folding;
- Refinement type checking, VC generation, and the kernel;
- The lookup mechanism for the registry-style verification prelude.

The compiler does not know the business meaning of `Positive`, `Money`, or `NoOverflow`.

### 9.2 Standard Library

Default refinement types, checked/wrapping operations, and proof lemmas live in `std.int`:

```yaoxiang
Positive: (x: Int64) -> Type = { x > 0 }
NonNegative: (x: Int64) -> Type = { x >= 0 }
NonZero: (x: Int64) -> Type = { x != 0 }

FitsInt32: (x: Int64) -> Type = {
    x >= -2147483648 and x <= 2147483647
}
```

`NoOverflow` also belongs in the standard library. Its definition requires a non-wrapping arithmetic
foundation; v1 uses a bit-vector formula: signed addition overflow can be detected using two's
complement, where `result = a + b` is the wrapped result:

```text
overflow(a, b) = ((a ^ result) & (b ^ result)) < 0
NoOverflowAdd(a, b) = !overflow(a, b)
```

Int8/16/32 can first be widened to Int64 and then range-checked; Int64 uses the bit-vector formula.
The multiplication overflow formula is more complex. `NoOverflowMul64` may first be registered as a
library lemma and handled in a later design; v1 must not pretend to cover it.

### 9.3 Registry-Style Verification Prelude

std exports a predicate table with fixed names/signatures:

- `NoOverflowAdd8/16/32/64`, `NoOverflowSub8/16/32/64`, `NoOverflowMul8/16/32/64`;
- `FitsInt8/16/32` (source type `Int64`);
- `FitsFloat32` (source type `Float64`).

When the compiler encounters arithmetic in a proof context, it looks up the table by “result width +
operator” and generates an application of the corresponding predicate. Names and signatures form a
stable contract (fully qualified names; aliases do not change identity); std is responsible for the
definitions and lemmas. If verification mode runs without the prelude loaded, it reports an error
directly rather than silently skipping the check.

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
- Insert explicit `Widen`/`Narrow`/`IntToFloat`/`FloatToInt` nodes;
- The existing `Cast` instruction performs only runtime type_id conversion, not numeric width
  conversion; a new numeric cast semantic or instruction is required;
- When the interpreter uses a unified i64 representation, every type boundary wraps according to
  width and performs sign extension (§8.4);
- AOT/LLVM integer widths must be verified point by point: i8/i16/i32/i64 must match the type layer,
  or equivalence must be explicitly proven;
- FFI maps exactly to the C ABI, with explicit conversions at the boundary.

## 11. FFI and std

- C `int` → `Int32`, `long` → `Int64`, `float` → `Float32`, and `double` → `Float64`;
- FFI parameters/returns do not perform implicit narrowing/widening; use explicit conversions at the
  boundary;
- `std.int` provides `checked_*`, `wrapping_*`, conversion functions, and refinement types;
- The standard library's own specifications and lemmas go through the verification layer rather than
  relying on compiler special cases.

## 12. Interaction with the Verification Layer

- Within the proof boundary, arithmetic is interpreted as mathematical integers; `NoOverflow` serves
  as a side condition;
- Outside the proof boundary, machine integers wrap, with no VC;
- Bit-vector mode is used for explicit `Wrapping` or specifications that require modular arithmetic;
- SMT/search: interval analysis discharges simple cases first; complex cases use linear
  arithmetic/bit-vectors;
- Failure to prove yields `Unproven`; the diagnostic includes the proposition, reason, and location;
- The only exit from `Proved` is the kernel; the producer submits only a candidate.

- SMT encoding is faithful to the language evaluation semantics for each operator: the same set of
  values evaluated separately through compile-time evaluation and SMT evaluation must produce the
  same result. Operators whose semantics differ are not translated, and any obligation containing
  one returns `Unproven` (RFC-027 §8.3). For negative operands, both `/` and `%` differ from
  SMT-LIB's `div` and `mod`, so they are operators that must be explicitly rewritten.

## 13. Diagnostics

| Scenario                                                          | Diagnostic code                               |
| ----------------------------------------------------------------- | --------------------------------------------- |
| Width mismatch/implicit narrowing                                 | E1002                                         |
| Literal/constant overflow                                         | E4011                                         |
| `NoOverflow`/`InRange` cannot be proved within the proof boundary | E4023 (general) or E2031 (refinement channel) |
| Division by zero (constant)                                       | E4010                                         |
| Division by zero (runtime)                                        | E6001                                         |

No new diagnostic codes are introduced. If an implementation determines that a dedicated code is
required, register it under RFC-013 and add it as a separate entry.

## 14. Migration and Baseline

- Behavior remains unchanged for code using the same width;
- Mixed-width code may begin to fail or may produce different result types under B1; classify each
  case as either a “bug fix” or an “intentional break”;
- Corpus differential testing and IR snapshots are regenerated in the same commit, and the diff is
  reviewed manually;
- The `Int`/`Float` aliases remain 64 bits and do not change the existing defaults;
- Ordinary code does not generate `NoOverflow` VCs; verification code gains obligations, which must
  be recorded in the migration table.

## 15. Coverage Matrix and Acceptance

The rows/columns of the coverage matrix are:

- Rows: `Int8/16/32/64`, `Float32/64`, and Int×Float;
- Columns: literals, `+ - * / %`, comparison, bitwise, shift, assignment, parameters, returns,
  fields, constant folding, IR, interpreter, AOT, FFI, refinement predicates, `NoOverflow`,
  `InRange`, and checked/wrapping.

Every cell must specify a “rule + test + gate”; a cell without a rule/test must be explicitly
registered as “unsupported”. B1 acceptance means closing the matrix, not merely making addition
pass.

## 16. Open Questions and Pending Decisions

| #   | Question                                           | Options                                                                                                                                                                          | Recommendation                                                                      |
| --- | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Q1  | Should Int↔Float be explicit?                      | Explicit / implicit conversion to Float64                                                                                                                                        | Explicit                                                                            |
| Q2  | Narrowing outlets                                  | Only `as` / only checked / both                                                                                                                                                  | Both                                                                                |
| Q3  | Generic numerics                                   | Concrete widths in v1 / width polymorphism                                                                                                                                       | Concrete widths in v1                                                               |
| Q4  | `NoOverflowMul64`                                  | Bit-vector formula / library lemma / MathInt                                                                                                                                     | Start with a library lemma, complete it later                                       |
| Q5  | Overflow in ordinary code                          | No VC / optional lint / error by default                                                                                                                                         | No VC + optional lint                                                               |
| Q6  | Runtime representation                             | Canonical i64 + mask / value-level width                                                                                                                                         | Canonical i64 + mask (v1)                                                           |
| Q7  | Out-of-range shifts                                | Truncation / error / checked                                                                                                                                                     | To be determined                                                                    |
| Q8  | `as` from Float to Int                             | Truncation / rounding / checked                                                                                                                                                  | Checked first; `as` truncates                                                       |
| Q9  | Negative-operand semantics for integer `/` and `%` | Both truncate toward zero / both floor / preserve current behavior (`/` truncates toward zero, `%` takes the sign of the divisor, and the exact-division identity does not hold) | Decided: preserve current behavior and document it in the language reference (§6.1) |
| Q10 | Numeric literals in generic contexts               | Immediately default to `Int64` / use the expected type after monomorphization                                                                                                    | To be determined (§6.3)                                                             |

## Appendix A: Current-State Probe Table

### A.1 Method

- Probe date: 2026-12-11; code baseline: `935df4612`; command:
  `target/debug/yaoxiang-rs.exe check --json --no-progress <file>`.
- Each probe is a minimal `.yx` file; probe files are placed only in a local temporary directory and
  are not committed; the table below contains the results themselves.
- There are 626 probes in total: 555 in the main matrix (width pairs × operators / positions /
  literals) + 71 supplemental probes (assignment, annotations, arguments, containers, and
  constants).
- How to read the result type: write the expected type as an unrelated type, such as `Bool`, and
  read the actual type from E1012's `found '<type>'`; `OK` means that the probe passed with that
  expected type.
- This is an audit of “current behavior,” not a specification; Sections 3–8 of this document are
  authoritative.

### A.2 Result Type of `+`

| Left \ Right | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| ------------ | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8         | int8    | int8    | int8    | int8    | float64 | float64 |
| Int16        | int16   | int16   | int16   | int16   | float64 | float64 |
| Int32        | int32   | int32   | int32   | int32   | float64 | float64 |
| Int64        | int64   | int64   | int64   | int64   | float64 | float64 |
| Float32      | float64 | float64 | float64 | float64 | float32 | float32 |
| Float64      | float64 | float64 | float64 | float64 | float64 | float64 |

Same-family arithmetic takes the left operand; Int×Float is always `Float64`; even when `Float32` is
the right operand, the result falls back to the left operand.

### A.3 Operator Results (Representative Width Pairs)

| Width pair       | `+ - * / %` | `& \| ^`   | `<< >>`    | `< ==` |
| ---------------- | ----------- | ---------- | ---------- | ------ |
| Int32, Int32     | int32       | int32      | int32      | bool   |
| Int32, Int64     | int32       | int32      | int32      | E1002  |
| Int64, Int32     | int64       | int64      | int64      | E1002  |
| Int64, Int64     | int64       | int64      | int64      | bool   |
| Float32, Float32 | float32     | Not tested | Not tested | bool   |
| Float32, Float64 | float32     | Not tested | Not tested | E1002  |
| Float64, Float32 | float64     | Not tested | Not tested | E1002  |
| Int32, Float64   | float64     | Not tested | Not tested | E1002  |
| Float64, Int32   | float64     | Not tested | Not tested | E1002  |

Comparison yields `Bool` for the same family and the same width; mixed Int widths and Int/Float
comparisons both produce E1002.

### A.4 Positions

**Return position** (6×6; off-diagonal entries show the `found` type from E1012, i.e. no implicit
conversion):

| Source \ Target | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| --------------- | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8            | OK      | int8    | int8    | int8    | int8    | int8    |
| Int16           | int16   | OK      | int16   | int16   | int16   | int16   |
| Int32           | int32   | int32   | OK      | int32   | int32   | int32   |
| Int64           | int64   | int64   | int64   | OK      | int64   | int64   |
| Float32         | float32 | float32 | float32 | float32 | OK      | float32 |
| Float64         | float64 | float64 | float64 | float64 | float32 | OK      |

**Assignment position** (`x: target = source value`):

| Source \ Target | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| --------------- | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8            | OK    | E1002 | E1002 | E1002 | OK      | OK      |
| Int16           | E1002 | OK    | E1002 | E1002 | OK      | OK      |
| Int32           | E1002 | E1002 | OK    | E1002 | OK      | OK      |
| Int64           | E1002 | E1002 | E1002 | OK    | OK      | OK      |
| Float32         | E1002 | E1002 | E1002 | E1002 | OK      | E1002   |
| Float64         | E1002 | E1002 | E1002 | E1002 | E1002   | OK      |

There is no implicit widening between integer widths; Int→Float assignments are instead accepted;
there is no widening between Float widths.

**Parameters / Fields / Containers** (representative conversions):

| Conversion        | Return  | Assignment | Parameter | Field | `Vec(T)(v)` |
| ----------------- | ------- | ---------- | --------- | ----- | ----------- |
| Int32 → Int64     | int32   | E1002      | E1002     | E1002 | OK          |
| Int64 → Int32     | int64   | E1002      | E1002     | E1002 | OK          |
| Int32 → Float64   | int32   | OK         | OK        | E1002 | OK          |
| Float32 → Float64 | float32 | E1002      | E1002     | E1002 | OK          |
| Float64 → Float32 | float64 | E1002      | E1002     | E1002 | OK          |

Container construction does not check element types: both String in `Vec(Int64)` and Int64 in
`Vec(Int32)` pass; `[1, 2]` is inferred as `Vec(Int64)` when `Vec(Int32)` is expected.

### A.5 Literals

| Expected type                 | Return position     | Annotation position | Argument position   |
| ----------------------------- | ------------------- | ------------------- | ------------------- |
| `Int8 = 127`                  | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int16 = 32767`               | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int32 = 2147483647`          | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int64 = 9223372036854775807` | OK                  | OK                  | OK                  |
| `Float32 = 1.5`               | E1002 found float64 | E1002 found float64 | E1002 found float64 |
| `Float64 = 1.5`               | OK                  | OK                  | OK                  |
| `Int = 1`                     | OK                  | —                   | —                   |
| `Float = 1.5`                 | OK                  | —                   | —                   |

Literals recognize only `Int64`/`Float64`; there is no expected-type propagation and no width-based
range check.

### A.6 Special Probes

| Probe                                    | Current result                                                          |
| ---------------------------------------- | ----------------------------------------------------------------------- |
| `x: Int64 = MAX; x + 1`                  | Passes; no compile-time overflow diagnostic                             |
| `1 / 0` (`Int64`)                        | Passes; no compile-time division-by-zero diagnostic                     |
| `2147483647 + 1` (no annotation)         | Inferred as `Int64`; not an `Int32` overflow probe                      |
| `a: Int32 << b: Int64`                   | Result `Int32`                                                          |
| `a: Int64 << b: Int32`                   | Result `Int64`                                                          |
| `a as Int32` / `as Int64` / `as Float64` | Parses successfully; IR generation reports E3005 `unhandled expression` |
| `Float32 + Float64`                      | Result `Float32` (left operand)                                         |
| `Int32 < Int64`                          | E1002                                                                   |

### A.7 Conclusions

The current implementation is neither B1 nor a uniform “left operand” rule:

1. Same-family arithmetic takes the left operand; Int×Float is always `Float64`;
2. Return/field positions accept only exactly matching types; assignment/parameter positions accept
   Int→Float but not integer widening;
3. There is no widening between Float widths (`Float32 → Float64` is also rejected);
4. Literals recognize only 64 bits, with no expected-type propagation;
5. `Vec(T)(...)` does not check element types; this is an independent type-system hole;
6. Int64 constant overflow/division by zero is not reported at compile time;
7. `as` syntax exists, but the IR implementation is missing.

These form the before baseline for the B1 rules; the rule tables must not be based on current
behavior.

### A.8 Remaining Work

- IR value types, interpreter runtime values, and AOT widths;
- Overflow behavior in constant folding (whether it wraps and at which layer);
- Actual Float32 storage and arithmetic precision;
- FFI boundary widths;
- The missing type check for container constructors.

## Appendix B: Width/Join Matrix

| Left \ Right | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| ------------ | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8         | Int8  | Int16 | Int32 | Int64 | Error   | Error   |
| Int16        | Int16 | Int16 | Int32 | Int64 | Error   | Error   |
| Int32        | Int32 | Int32 | Int32 | Int64 | Error   | Error   |
| Int64        | Int64 | Int64 | Int64 | Int64 | Error   | Error   |
| Float32      | Error | Error | Error | Error | Float32 | Float64 |
| Float64      | Error | Error | Error | Error | Float64 | Float64 |

## Appendix C: std.int Predicate Signatures (Draft)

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

Signatures will be adjusted during implementation to reflect the actual type parameters/width
parameters; names and fully qualified identity remain stable.

---
title: 'Numeric Widths and Conversion Design (B1)'
description:
  'Coordinated design of the B1 width lattice, explicit lossy conversions, T2+ overflow semantics,
  and refined types in the standard library'
---

# Numeric Widths and Conversion Design (B1)

> Status: Design draft. This document is a coordination draft, not the body of an RFC; the
> language-visible rules are governed by the amendments to
> [RFC-010](../../rfc/accepted/010-unified-type-syntax.md) and
> [RFC-011](../../rfc/accepted/011-generic-type-system.md).
>
> Related: [Verification Core Design Outline](./verification.md) §1.2.1, §3.2, §9.3;
> [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md) §4, §8;
> [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md) §5.8; the stage contracts of
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).
>
> Confirmed baseline: **the B1 width lattice**, **T2+ runtime wrap + NoOverflow within proof
> boundaries**, and **default refined types belong to the standard library**. The remaining
> undecided items are concentrated in Section 16.

## 1. Scope and Non-Goals

### 1.1 Scope

This design covers the widths, conversions, operators, literals, and overflow behavior of numeric
types, as well as their interfaces with IR, the runtime, FFI, and the proof system:

- Widths: `Int8`, `Int16`, `Int32`, `Int64`, `Float32`, `Float64`;
- Aliases: `Int` = `Int64`, `Float` = `Float64`;
- Operators: arithmetic, comparison, bitwise, and shift operations;
- Positions: literals, assignments, arguments, returns, fields, container elements, constant
  folding, and FFI;
- Compilation artifacts: IR, bytecode, the interpreter, and AOT/LLVM;
- Verification layer: refinement predicates, proof obligations, SMT/bit vectors, and proof search;
- Standard library: default refined types, checked/wrapping operations, and proof libraries.

### 1.2 Non-Goals

- Unsigned integers and `Int128`: the current SPEC explicitly has no such type names (see the
  [Type System Reference](../../reference/language-spec/type-system.md)); this design does not add
  them.
- Decimal, fixed-point, and arbitrary-precision integers: these are outside this design's scope. If
  the proof layer requires non-wrapping mathematical integers, they should be addressed in a
  separate design as an independent type/library.
- Units, dimensions, and quotient types: these belong to L4 domain libraries; this design retains
  only the width and precision interfaces.
- Width polymorphism (`forall w. Int(w)`): unsupported in v1; see §6.3.
- Automatic runtime overflow traps: the decision has been made not to adopt them; see §8.

## 2. Current-State Audit

### 2.1 Confirmed Facts

| Position                           | Current Behavior                                                                                                                                           | Evidence                                        |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| `MonoType`                         | `Int(usize)` and `Float(usize)` carry the width; the `Int`/`Float` aliases resolve to 64 bits                                                              | `src/frontend/core/types/mono.rs`               |
| Arithmetic result                  | `Int ⊕ Int` returns the left operand's type; `Float ⊕ Float` does the same                                                                                 | `arithmetic_result_ty`                          |
| Mixed Int/Float                    | The result is always `Float(64)`                                                                                                                           | `arithmetic_result_ty`                          |
| Equality                           | `unify` requires `n1 == n2` for `Int(n1)` and `Int(n2)`                                                                                                    | `TypeConstraintSolver::unify`                   |
| Operator interface                 | Built-in scalar matching compares variants and is width-insensitive                                                                                        | `operator_interfaces`                           |
| Literals                           | Integer literals default to `Int(64)`; non-64-bit literals are rejected at return, annotation, and argument positions, with no expected-type propagation   | Appendix A.5                                    |
| Assignment                         | Integer assignment accepts only identical widths; `Int8/16/32/64 → Float32/64` is accepted (implicit Int→Float); there is no widening between Float widths | Appendix A.4                                    |
| Arguments                          | Different integer widths are rejected; `Int32 → Float64` is accepted; `Float32 → Float64` is rejected                                                      | Appendix A.4                                    |
| Fields                             | Only exactly identical types are accepted; both `Int32 → Int64` and `Int32 → Float64` are rejected                                                         | Appendix A.4                                    |
| Container construction             | `Vec(T)(a)` does not check the element type: both String in `Vec(Int64)` and Int64 in `Vec(Int32)` pass                                                    | Appendix A.4                                    |
| Constant overflow/division by zero | `x: Int64 = MAX; x + 1` passes; `1 / 0` passes; no compile-time diagnostic is issued                                                                       | Appendix A.6                                    |
| `as`                               | Parsing succeeds, but IR generation reports E3005 unhandled expression                                                                                     | Appendix A.6                                    |
| Interpreter                        | `RuntimeValue::Int(i64)` provides a unified representation; `int_op` uses checked operations only for i64 overflow                                         | `src/backends/interpreter/executor/executor.rs` |
| `Cast` instruction                 | Converts according to the runtime type_id (Int/Float/Bool/String/Char/Void), rather than performing numeric width conversions                              | `src/backends/interpreter/executor/ops/misc.rs` |
| Refinement proofs                  | Only `Refined`/evidence/specification positions enter the proof pipeline; ordinary `Int64` generates no obligations                                        | `src/frontend/core/sema/layers/predicate.rs`    |

### 2.2 Reproduced Leaks (C-03)

| Scenario                                  | Current Behavior                                 | Expected                                                                                                 |
| ----------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------- |
| `(a: Int32, b: Int64) -> Int32 = a + b`   | Passes                                           | Under B1, `a + b` is `Int64`; returning `Int32` requires explicit narrowing, otherwise E1002 is reported |
| `(a: Int32, b: Int64) -> Int64 = a + b`   | Reports E1012 found int32                        | Under B1, the result should be `Int64`, and the code should pass                                         |
| `(a: Int32) -> Void = { b: Float64 = a }` | Passes                                           | An explicit conversion is required, otherwise an error is reported                                       |
| Post-merge refinement obligations         | Silently skipped                                 | An error must be reported if they cannot be proved (P1-03)                                               |
| Unknown type from `dict.new()`            | IR receives `TypeRef("?")`, and the check passes | Rejected at the verification position (P1-04)                                                            |
| Bare SMT `unsat` / Bool proof functions   | Allowed through                                  | A kernel certificate/proof item is required, otherwise Unproven (P2)                                     |

### 2.3 Audit Scope and Outstanding Items

The type-checking surfaces covered in Appendix A include:

- 4 Int widths × 4 Int widths, 2 Float widths × 2, and Int × Float;
- Operators `+ - * / %`, comparisons, bitwise operations, and shifts (representative width pairs);
- Literals, assignments, returns, arguments, fields, container construction, constant
  overflow/division by zero, and `as`.

Outstanding items:

- IR value types, interpreter runtime values, and AOT widths;
- Overflow values from constant folding (whether they wrap and at which layer);
- The actual storage/operation precision of Float32;
- FFI boundary widths;
- Whether each position enters the proof system and whether it generates `NoOverflow`/`InRange`.

The conclusions in Appendix A constitute the pre-B1 baseline. The rule tables must not be based on
current behavior.

## 3. Type Model

### 3.1 Widths and Aliases

- Numeric types are **concrete types with distinct identities**: `Int(8)`, `Int(16)`, `Int(32)`,
  `Int(64)`, `Float(32)`, and `Float(64)`.
- `Int` is an alias for `Int64`, and `Float` is an alias for `Float64`; aliases do not create new
  types.
- There is no `Uint` and no `Int128`; use a library type or a future design when a wider integer is
  needed.
- Numeric types have no nominal affiliation; they are distinguished by name/width.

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

`Int ⊕ Float` defines no implicit result. Mixed arithmetic requires an explicit conversion to
prevent silent loss of precision. This is the boundary between B1 and C-style usual arithmetic
conversions.

### 3.3 Subtyping

`T ⊑ U` holds only for upward widening within the same family:

- `Int(a) ⊑ Int(b)` when `a <= b`;
- `Float(a) ⊑ Float(b)` when `a <= b`;
- It does not hold across families;
- Narrowing does not hold and requires an explicit conversion.

## 4. Conversions

### 4.1 Classification

| Category          | Example                              | Implicit   | Semantics                                                                   |
| ----------------- | ------------------------------------ | ---------- | --------------------------------------------------------------------------- |
| lossless widening | `Int32 → Int64`, `Float32 → Float64` | Allowed    | Inserts `Widen`                                                             |
| lossy narrowing   | `Int64 → Int32`, `Float64 → Float32` | Prohibited | `as` truncates/rounds, or use checked                                       |
| Int → Float       | `Int64 → Float64`                    | Prohibited | Precision may be lost; verification requires a proof or explicit acceptance |
| Float → Int       | `Float64 → Int64`                    | Prohibited | The truncation/rounding rule remains to be determined; checked is preferred |

### 4.2 Conversion Matrix

| From → To             | Regular Code             | Verification Code                                           |
| --------------------- | ------------------------ | ----------------------------------------------------------- |
| Same-family widening  | Implicit                 | Implicit; generates a `Widen` item                          |
| Same-family narrowing | Explicit `as` or checked | Checked, or prove `InRange`                                 |
| Int → Float           | Explicit `to_float`/`as` | Prove exact representability, or explicitly accept the loss |
| Float → Int           | Explicit `as` or checked | Checked, or prove the truncation semantics                  |

### 4.3 Two Exits for Narrowing

- `x as Int32`: explicit truncation/wrapping. It is available in regular code, but verification code
  treats it as a low-level escape hatch; lossy conversions through it require a separate audit.
- `to_int32_checked(x)`: returns `Option(Int32)` or `Result`; the caller must handle `None`.
  Verification code prefers this form.
- `InRange`/`FitsInt32` refinement: proves that the value lies within the target width's range,
  allowing implicit/checked conversions.

Current status: `as` parses successfully, but IR generation reports E3005 `unhandled expression`
(Appendix A.6). When implementing B1, numeric casts must first be lowered to IR nodes; otherwise,
`as` remains merely a syntactic placeholder.

## 5. Literals and Constant Evaluation

- With an expected numeric type: the literal adopts the expected type and is range-checked; an
  out-of-range value reports E4011.
- Without an expected type: integers default to `Int64`, and floating-point values default to
  `Float64`.
- Under an `Int32` expectation, `1` is an `Int32`; it is not first an `Int64` that is subsequently
  narrowed.
- Under a `Float32` expectation, a floating-point literal is checked for exact representability. If
  it is not exactly representable, regular code permits rounding, while verification code requires
  explicit acceptance.
- Constant folding is evaluated at the target width; overflow reports E4011 at compile time and is
  not deferred to runtime.

## 6. Operators and Inference

### 6.1 Result Types

| Operator                     | Rule                                                                                                                        |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Arithmetic `+ - * / %`       | Same-family join; both operands are widened to the result; the result type no longer takes the left operand's type          |
| Comparison `== != < <= > >=` | Same-family join; the result is `Bool`                                                                                      |
| Bitwise `&\|\^`              | Only Int is allowed; the result is the join                                                                                 |
| Shift `<< >>`                | The left operand determines the result width; the right operand uses Int; out-of-range shift amounts are defined separately |

Integer division truncates; a constant division by zero is an error, while a runtime division by
zero reports E6001. Floating-point division follows IEEE semantics. The SPEC does not currently
specify how `/` truncates for negative operands or what sign the remainder from `%` has (Q9); until
this is specified, the verification layer does not translate `/` or `%` (§12).

### 6.2 Operator Dispatch

v1 uses **a single built-in join table**:

- Look up the table by operand width/family to obtain the result type and any inserted widening;
- Do not type the operands by position;
- Do not duplicate width mappings across multiple modules;
- In the future, once GATs/type families are mature, the table may be migrated to a type-level
  `Widen` function, with no semantic change.

### 6.3 Generic Numeric Types

v1 supports only concrete widths plus defaulting:

- Numeric literals in generic functions default to `Int64`/`Float64`;
- Other widths require explicit annotations. The mechanism for "propagation from the call site"
  remains undecided—immediately defaulting to `Int64` causes a call site monomorphized to `Int32` to
  trigger narrowing at the return and assignment positions; see Q10;
- Width polymorphism `forall w. Int(w)` and width constraint solving are deferred to a later design.
  Width variables are not introduced at present, to prevent inference from becoming unconstrained.

## 7. Assignments, Arguments, Returns, and Fields

- For target type `U` and source type `T`, require `T ⊑ U` or an explicit conversion.
- Otherwise, report E1002 with a message stating that “narrowing from Int64 to Int32 requires an
  explicit `as` or checked conversion.”
- Container elements, array lengths, and FFI arguments/returns follow the same rule.
- Currently, `Vec(T)(...)` does not check element types (Appendix A.4). B1 must add element type
  checking at the container construction entry point and must not rely on the constructor to let
  invalid values through.
- Function return and argument positions do not permit implicit narrowing; upward widening is
  allowed.

## 8. Overflow: T2+

### 8.1 Proof Boundary

The proof system is entered only at the following positions:

- Constraints on `Refined` types;
- Obligations at evidence fields/construction points;
- Parameters, returns, and bodies of proof functions;
- Specifications/type family bodies, contracts, loop invariants, and termination measures.

Ordinary `Int64` has no refinement terms and does not enter the proof system.

### 8.2 Outside the Boundary

- `Int(w)` is a machine integer; `+ - *` wrap modulo 2^w;
- Runtime traps are not inserted automatically;
- No `NoOverflow` VC is generated;
- Overflow that constant folding can detect at compile time reports E4011;
- `checked_*` returns `Option`, while `wrapping_*` explicitly declares wrapping.

### 8.3 Inside the Boundary

- Arithmetic in refinements/specifications is interpreted as mathematical integers;
- When arithmetic enters a proof goal, a `NoOverflow` side condition is generated as needed;
- Narrowing generates `InRange`;
- Failure to prove is a compile-time error (such as E4023/E2031), not a runtime error;
- Explicit `Wrapping`/bit-vector mode does not generate `NoOverflow` and is interpreted using
  `bvadd`/`bvmul`.

“As needed” means that the generation occurs only when the proof goal/symbolic execution actually
uses the arithmetic, not for every `+` in a function body.

### 8.4 Runtime Representation

v1 recommends **a canonical i64 plus width semantics** (see Q6):

- The interpreter retains `RuntimeValue::Int(i64)`, but every `Int(w)` value must be within the
  range of `w` at type boundaries;
- Operations, assignments, and casts wrap according to the width: truncate to `w` bits and then
  sign-extend for signed types, because masking alone would turn negative numbers into huge positive
  numbers;
- Debug assertions and tests pin down the requirement that every `Int(w)` value is within range;
- AOT/LLVM integer widths must agree with the type layer, or equivalence must be explicitly proved;
- If a value-level width representation is later needed, address it in a separate design and do not
  mix two representations within this design.

## 9. Compiler and Standard Library Boundary

### 9.1 Core/Compiler

Only the mechanisms are retained:

- Numeric types and widths, join, casts, and wrap runtime semantics;
- Literal range checking and constant folding;
- Refinement type checking, VC generation, and the kernel;
- The lookup mechanism for the registry-based validation prelude.

The compiler does not know the business meaning of `Positive`, `Money`, or `NoOverflow`.

### 9.2 Standard Library

Default refined types, checked/wrapping operations, and proof lemmas are provided in `std.int`:

```yaoxiang
Positive: (x: Int64) -> Type = { x > 0 }
NonNegative: (x: Int64) -> Type = { x >= 0 }
NonZero: (x: Int64) -> Type = { x != 0 }

FitsInt32: (x: Int64) -> Type = {
    x >= -2147483648 and x <= 2147483647
}
```

`NoOverflow` is also provided by the standard library. Its definition requires an arithmetic
foundation that does not wrap; v1 uses a bit-vector formula: signed addition overflow can be
detected using two's-complement arithmetic, where `result = a + b` is the wrapped result:

```text
overflow(a, b) = ((a ^ result) & (b ^ result)) < 0
NoOverflowAdd(a, b) = !overflow(a, b)
```

Int8/16/32 can first be widened to Int64 and then range-checked; Int64 uses the bit-vector formula.
The multiplication overflow formula is more complex. `NoOverflowMul64` may initially be registered
as a library lemma/deferred to a later design, rather than pretending that v1 covers it.

### 9.3 Registry-Based Validation Prelude

The standard library exports a predicate table with fixed names/signatures:

- `NoOverflowAdd8/16/32/64`, `NoOverflowSub8/16/32/64`, `NoOverflowMul8/16/32/64`;
- `FitsInt8/16/32` (source type `Int64`);
- `FitsFloat32` (source type `Float64`).

When the compiler encounters arithmetic in a proof context, it looks up the table by “result width +
operator” and generates an application of the corresponding predicate. The names and signatures are
stable contracts (fully qualified names; aliases do not change identity); the standard library is
responsible for definitions and lemmas. If the prelude is not loaded in validation mode, the
compiler reports an error directly and does not silently skip validation.

### 9.4 Proof Library

`@std/int` provides lemmas:

```text
no_overflow_add32_of_le: ...
fits_int32_of_bounds: ...
add_comm: ...
```

The kernel checks the lemmas; the compiler does not hardcode proofs.

## 10. IR, Bytecode, Interpreter, and AOT

- IR value types retain `Int(w)`/`Float(w)`;
- Insert explicit `Widen`/`Narrow`/`IntToFloat`/`FloatToInt` nodes;
- The existing `Cast` instruction only performs runtime type_id conversions and is not a numeric
  width conversion; new numeric cast semantics or a new instruction are required;
- When the interpreter uses a unified i64 representation, each type boundary wraps according to the
  width and performs sign extension (§8.4);
- Verify AOT/LLVM integer widths point by point: i8/i16/i32/i64 must agree with the type layer, or
  equivalence must be explicitly proved;
- FFI follows an exact C ABI mapping, with explicit conversions at the boundary.

## 11. FFI and the Standard Library

- C `int` → `Int32`, `long` → `Int64`, `float` → `Float32`, and `double` → `Float64`;
- FFI arguments/returns do not perform implicit narrowing/widening; use explicit conversions at the
  boundary;
- `std.int` provides `checked_*`, `wrapping_*`, conversion functions, and refined types;
- The standard library's own specifications and lemmas pass through the verification layer and do
  not rely on compiler special cases.

## 12. Interaction with the Verification Layer

- Inside the proof boundary, arithmetic is interpreted as mathematical integers, with `NoOverflow`
  as a side condition;
- Outside the proof boundary, machine integers wrap and there are no VCs;
- Bit-vector mode is used for explicit `Wrapping` or specifications that require modular arithmetic;
- For SMT/search, interval analysis first discharges simple cases; complex cases use linear
  arithmetic/bit vectors;
- Failure to prove yields `Unproven`, with diagnostics containing the proposition, reason, and
  location;
- The only exit through `Proved` is the kernel; the producer only submits candidates.

- SMT encoding must faithfully preserve the language's evaluation semantics for each operator: the
  same set of values must produce identical results when evaluated at compile time and through SMT.
  Operators with inconsistent semantics are not translated, and any obligation containing them
  returns `Unproven` (RFC-027 §8.3). Integer `/` and `%` remain untranslated until the semantics for
  negative operands are specified.

## 13. Diagnostics

| Scenario                                                          | Code                                          |
| ----------------------------------------------------------------- | --------------------------------------------- |
| Width mismatch/implicit narrowing                                 | E1002                                         |
| Literal/constant overflow                                         | E4011                                         |
| `NoOverflow`/`InRange` cannot be proved inside the proof boundary | E4023 (general) or E2031 (refinement channel) |
| Division by zero (constant)                                       | E4010                                         |
| Division by zero (runtime)                                        | E6001                                         |

No new code is introduced. If implementation reveals a need for a dedicated code, register it under
RFC-013 and add a separate entry.

## 14. Migration and Baseline

- Behavior remains unchanged for code using identical widths;
- Mixed-width code may begin to fail or produce a different result type under B1; classify each case
  as either a “bug fix” or an “intended break”;
- Regenerate corpus differentials and IR snapshots in the same commit, and manually review the diff;
- The `Int`/`Float` aliases remain 64-bit and do not change the existing defaults;
- Regular code does not generate `NoOverflow` VCs; verification code introduces additional
  obligations, which must be recorded in the migration table.

## 15. Coverage Matrix and Acceptance

The rows/columns of the coverage matrix are:

- Rows: `Int8/16/32/64`, `Float32/64`, and Int×Float;
- Columns: literals, `+ - * / %`, comparisons, bitwise operations, shifts, assignments, arguments,
  returns, fields, constant folding, IR, the interpreter, AOT, FFI, refinement predicates,
  `NoOverflow`, `InRange`, and checked/wrapping operations.

Every cell must specify a “rule + test + gate”; cells without a rule/test are explicitly registered
as “unsupported.” B1 acceptance does not mean merely that addition works; it means that the matrix
is closed.

## 16. Open Questions and Pending Decisions

| #   | Question                                               | Options                                                                                                                                                                                  | Recommendation                                                                                   |
| --- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Q1  | Should Int↔Float be explicit?                          | Explicit / implicit conversion to Float64                                                                                                                                                | Explicit                                                                                         |
| Q2  | Narrowing exit                                         | Only `as` / only checked / both                                                                                                                                                          | Both                                                                                             |
| Q3  | Generic numeric types                                  | Concrete widths in v1 / width polymorphism                                                                                                                                               | Concrete widths in v1                                                                            |
| Q4  | `NoOverflowMul64`                                      | Bit-vector formula / library lemma / MathInt                                                                                                                                             | Start with a library lemma and complete it later                                                 |
| Q5  | Overflow in regular code                               | No VC / optional lint / default error                                                                                                                                                    | No VC + optional lint                                                                            |
| Q6  | Runtime representation                                 | Canonical i64 + mask / value-level width                                                                                                                                                 | Canonical i64 + mask (v1)                                                                        |
| Q7  | Out-of-range shifts                                    | Truncate / error / checked                                                                                                                                                               | To be determined                                                                                 |
| Q8  | `as` from float to integer                             | Truncate / round / checked                                                                                                                                                               | Prefer checked; `as` truncates                                                                   |
| Q9  | Semantics of negative operands for integer `/` and `%` | Both truncate toward zero / both round down / maintain current behavior (`/` truncates toward zero, `%` produces a nonnegative remainder, and the exact-division identity does not hold) | Pending decision; until specified, the verification layer does not translate these two operators |
| Q10 | Numeric literals in generic contexts                   | Immediately default to `Int64` / type according to the expected type after monomorphization                                                                                              | Pending decision (§6.3)                                                                          |

## Appendix A: Current-State Probe Table

### A.1 Method

- Probe date: 2026-12-11; code baseline `935df4612`; command:
  `target/debug/yaoxiang-rs.exe check --json --no-progress <file>`.
- Each probe is a minimal `.yx` file. Probe files are placed only in a local temporary directory and
  are not committed; the table below contains the results themselves.
- There are 626 probes in total: 555 in the main matrix (width pairs ×
  operators/positions/literals) + 71 supplementary probes (assignments, annotations, arguments,
  containers, and constants).
- To read the result type: write the expected type as an unrelated type (such as `Bool`) and read
  the actual type from E1012's `found '<type>'`; `OK` means that the probe passes with that expected
  type.
- This is an audit of “current behavior,” not a specification; the specification is defined in §§3–8
  of this document.

### A.2 Result Type of `+`

| Left \ Right | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| ------------ | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8         | int8    | int8    | int8    | int8    | float64 | float64 |
| Int16        | int16   | int16   | int16   | int16   | float64 | float64 |
| Int32        | int32   | int32   | int32   | int32   | float64 | float64 |
| Int64        | int64   | int64   | int64   | int64   | float64 | float64 |
| Float32      | float64 | float64 | float64 | float64 | float32 | float32 |
| Float64      | float64 | float64 | float64 | float64 | float64 | float64 |

Same-family arithmetic takes the left operand. Int×Float is always `Float64`; when `Float32` is the
right operand, it also falls back to the left operand.

### A.3 Operator Results (Representative Width Pairs)

| Width Pair       | `+ - * / %` | `& \| ^`   | `<< >>`    | `< ==` |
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

Comparisons of the same family and width yield `Bool`; mixed Int widths or Int/Float comparisons
produce E1002.

### A.4 Positions

**Return positions** (6×6; off-diagonal entries give E1012's `found`, meaning that there is no
implicit conversion):

| Source \ Target | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| --------------- | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8            | OK      | int8    | int8    | int8    | int8    | int8    |
| Int16           | int16   | OK      | int16   | int16   | int16   | int16   |
| Int32           | int32   | int32   | OK      | int32   | int32   | int32   |
| Int64           | int64   | int64   | int64   | OK      | int64   | int64   |
| Float32         | float32 | float32 | float32 | float32 | OK      | float32 |
| Float64         | float64 | float64 | float64 | float64 | float64 | OK      |

**Assignment positions** (`x: Target = SourceValue`):

| Source \ Target | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| --------------- | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8            | OK    | E1002 | E1002 | E1002 | OK      | OK      |
| Int16           | E1002 | OK    | E1002 | E1002 | OK      | OK      |
| Int32           | E1002 | E1002 | OK    | E1002 | OK      | OK      |
| Int64           | E1002 | E1002 | E1002 | OK    | OK      | OK      |
| Float32         | E1002 | E1002 | E1002 | E1002 | OK      | E1002   |
| Float64         | E1002 | E1002 | E1002 | E1002 | E1002   | OK      |

There is no implicit widening between integer widths. Int→Float assignments are instead accepted,
and Float widths do not widen.

**Arguments / Fields / Containers** (representative conversions):

| Conversion        | Return  | Assignment | Argument | Field | `Vec(T)(v)` |
| ----------------- | ------- | ---------- | -------- | ----- | ----------- |
| Int32 → Int64     | int32   | E1002      | E1002    | E1002 | OK          |
| Int64 → Int32     | int64   | E1002      | E1002    | E1002 | OK          |
| Int32 → Float64   | int32   | OK         | OK       | E1002 | OK          |
| Float32 → Float64 | float32 | E1002      | E1002    | E1002 | OK          |
| Float64 → Float32 | float64 | E1002      | E1002    | E1002 | OK          |

Container construction does not check element types: both String in `Vec(Int64)` and Int64 in
`Vec(Int32)` pass; `[1, 2]` is inferred as `Vec(Int64)` under a `Vec(Int32)` expectation.

### A.5 Literals

| Expected Type                 | Return Position     | Annotation Position | Argument Position   |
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
range checking.

### A.6 Special Probes

| Probe                                    | Current Result                                                       |
| ---------------------------------------- | -------------------------------------------------------------------- |
| `x: Int64 = MAX; x + 1`                  | Passes; no compile-time overflow diagnostic                          |
| `1 / 0` (`Int64`)                        | Passes; no compile-time division-by-zero diagnostic                  |
| `2147483647 + 1` (no annotation)         | Infers `Int64`; not an Int32 overflow probe                          |
| `a: Int32 << b: Int64`                   | Result is `Int32`                                                    |
| `a: Int64 << b: Int32`                   | Result is `Int64`                                                    |
| `a as Int32` / `as Int64` / `as Float64` | Parsing succeeds; IR generation reports E3005 `unhandled expression` |
| `Float32 + Float64`                      | Result is `Float32` (left operand)                                   |
| `Int32 < Int64`                          | E1002                                                                |

### A.7 Conclusions

The current implementation is neither B1 nor a uniform “left operand” rule:

1. Same-family arithmetic takes the left operand; Int×Float is always `Float64`;
2. Returns/fields accept only exactly identical types; assignments/arguments accept Int→Float but do
   not accept integer widening;
3. Float widths do not widen (`Float32 → Float64` is also rejected);
4. Literals recognize only 64-bit types, with no expected-type propagation;
5. `Vec(T)(...)` does not check element types and is an independent type hole;
6. Int64 constant overflow/division by zero is not reported at compile time;
7. The `as` syntax exists, but the IR implementation is missing.

These constitute the pre-B1 baseline for the B1 rules; the rule tables cannot be based on current
behavior.

### A.8 Outstanding Items

- IR value types, interpreter runtime values, and AOT widths;
- Overflow values from constant folding (whether they wrap and at which layer);
- The actual storage/operation precision of Float32;
- FFI boundary widths;
- The type-checking gap in container constructors.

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

The signatures will be adjusted during the implementation round to reflect the actual type
parameters/width parameters; the names and fully qualified identities remain stable.

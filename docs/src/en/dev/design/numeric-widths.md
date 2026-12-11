---
title: 'Numeric Widths and Conversion Design (B1)'
description:
  'Coordinated design of the B1 width lattice, explicit lossy conversions, T2+ overflow semantics,
  and refined types in the standard library'
---

# Numeric Widths and Conversion Design (B1)

> Status: Design draft. This document is a coordination draft, not the body of an RFC;
> language-visible rules are governed by the revisions to
> [RFC-010](../../rfc/accepted/010-unified-type-syntax.md) and
> [RFC-011](../../rfc/accepted/011-generic-type-system.md).
>
> Related: [Verification Core Design Outline](./verification.md) §1.2.1, §3.2, §9.3;
> [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md) §4, §8;
> [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md) §5.8; the phase contract in
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).
>
> Confirmed baseline: **B1 width lattice**, **T2+ runtime wrap + NoOverflow within the proof
> boundary**, and **default refined types belong to the standard library**. Items awaiting
> adjudication are concentrated in Section 16.

## 1. Scope and Non-Goals

### 1.1 Scope

This design covers the widths, conversions, operators, literals, and overflow of numeric types, as
well as their interfaces with the IR, runtime, FFI, and proof system:

- Widths: `Int8`, `Int16`, `Int32`, `Int64`, `Float32`, `Float64`;
- Aliases: `Int` = `Int64`, `Float` = `Float64`;
- Operators: arithmetic, comparison, bitwise, and shift;
- Positions: literals, assignments, parameters, returns, fields, container elements, constant
  folding, and FFI;
- Compilation outputs: IR, bytecode, interpreter, and AOT/LLVM;
- Verification layer: refinement predicates, proof obligations, SMT/bit-vectors, and proof search;
- Standard library: default refined types, checked/wrapping operations, and the proof library.

### 1.2 Non-Goals

- Unsigned integers and `Int128`: the current SPEC explicitly has no such type names (see the
  [Type System Reference](../../reference/language-spec/type-system.md)), and this design does not
  add them.
- Decimal, fixed-point, and arbitrary-precision integers: these are outside this design's scope. If
  the proof layer requires non-wrapping mathematical integers, they should be designed separately as
  independent types/library facilities.
- Units, dimensions, and quotient types: these belong to the L4 domain library; this design retains
  only width and precision interfaces.
- Width polymorphism (`forall w. Int(w)`): unsupported in v1; see §6.3.
- Automatic runtime overflow traps: adoption has been rejected; see §8.

## 2. Current-State Audit

### 2.1 Confirmed Facts

| Location                           | Current Behavior                                                                                                                                         | Evidence                                        |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| `MonoType`                         | `Int(usize)` and `Float(usize)` carry the width; the `Int`/`Float` aliases resolve to 64 bits                                                            | `src/frontend/core/types/mono.rs`               |
| Arithmetic result                  | `Int ⊕ Int` returns the left operand's type; `Float ⊕ Float` behaves the same way                                                                        | `arithmetic_result_ty`                          |
| Mixed Int/Float                    | The result is always `Float(64)`                                                                                                                         | `arithmetic_result_ty`                          |
| Equality                           | `unify` requires `n1 == n2` for `Int(n1)` and `Int(n2)`                                                                                                  | `TypeConstraintSolver::unify`                   |
| Operator interface                 | Built-in scalar matching compares variants and is width-insensitive                                                                                      | `operator_interfaces`                           |
| Literals                           | Integer literals default to `Int(64)`; non-64-bit literals are rejected in return, annotation, and argument positions, with no expected-type propagation | Appendix A.5                                    |
| Assignment                         | Integer assignment accepts only the same width; `Int8/16/32/64 → Float32/64` is accepted (implicit Int→Float); there is no widening between Float widths | Appendix A.4                                    |
| Parameters                         | Different integer widths are rejected; `Int32 → Float64` is accepted; `Float32 → Float64` is rejected                                                    | Appendix A.4                                    |
| Fields                             | Only exactly identical types are accepted; both `Int32 → Int64` and `Int32 → Float64` are rejected                                                       | Appendix A.4                                    |
| Container construction             | `Vec(T)(a)` does not check the element type: both String in `Vec(Int64)` and Int64 in `Vec(Int32)` pass                                                  | Appendix A.4                                    |
| Constant overflow/division by zero | `x: Int64 = MAX; x + 1` passes; `1 / 0` passes; no compile-time error is reported                                                                        | Appendix A.6                                    |
| `as`                               | Parsing succeeds, but IR generation reports E3005 unhandled expression                                                                                   | Appendix A.6                                    |
| Interpreter                        | `RuntimeValue::Int(i64)` provides a unified representation; `int_op` uses checked operations but only covers i64 overflow                                | `src/backends/interpreter/executor/executor.rs` |
| `Cast` instruction                 | Converts according to the runtime type_id (Int/Float/Bool/String/Char/Void), not according to numeric width                                              | `src/backends/interpreter/executor/ops/misc.rs` |
| Refinement proofs                  | Only `Refined`/evidence/specification locations enter the proof pipeline; ordinary `Int64` generates no obligations                                      | `src/frontend/core/sema/layers/predicate.rs`    |

### 2.2 Reproduced Leaks (C-03)

| Scenario                                  | Current Behavior                                 | Expected                                                                                     |
| ----------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------- |
| `(a: Int32, b: Int64) -> Int32 = a + b`   | Passes                                           | Under B1, `a + b` is `Int64`; returning `Int32` requires explicit narrowing, otherwise E1002 |
| `(a: Int32, b: Int64) -> Int64 = a + b`   | Reports E1012 found int32                        | Under B1, the result should be `Int64`, and the program should pass                          |
| `(a: Int32) -> Void = { b: Float64 = a }` | Passes                                           | Explicit conversion is required, otherwise an error is reported                              |
| Refinement obligations after a merge      | Silently skipped                                 | If they cannot be proved, an error must be reported (P1-03)                                  |
| Unknown type from `dict.new()`            | The IR uses `TypeRef("?")`, and the check passes | The verification position must reject it (P1-04)                                             |
| Bare SMT `unsat` / Bool proof function    | Allowed directly                                 | A kernel certificate/proof term is required, otherwise Unproven (P2)                         |

### 2.3 Audit Scope and Follow-Ups

The type-checking surfaces covered in Appendix A include:

- 4 Int widths × 4 Int widths, 2 Float widths × 2, and Int × Float;
- the operators `+ - * / %`, comparisons, bitwise operations, and shifts (representative width
  pairs);
- literals, assignments, returns, parameters, fields, container construction, constant
  overflow/division by zero, and `as`.

Follow-ups:

- IR value types, interpreter runtime values, and AOT widths;
- overflow values from constant folding (whether they wrap and at which layer);
- the actual storage/arithmetic precision of Float32;
- FFI boundary widths;
- whether each position enters the proof system and whether it generates `NoOverflow`/`InRange`.

The conclusions in Appendix A constitute the “before” baseline for the B1 rules; the rule tables are
not based on current behavior.

## 3. Type Model

### 3.1 Widths and Aliases

- Numeric types are **concrete types with distinct identities**: `Int(8)`, `Int(16)`, `Int(32)`,
  `Int(64)`, `Float(32)`, and `Float(64)`.
- `Int` is an alias for `Int64`, and `Float` is an alias for `Float64`; aliases do not create new
  types.
- There is no `Uint` and no `Int128`; use a library type or a future design when a wider integer is
  required.
- Numeric types have no nominal provenance; they are distinguished by name and width.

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

`Int ⊕ Float` has no implicit result type. Mixed arithmetic must use an explicit conversion to avoid
silently losing precision; this is the boundary between B1 and C-style usual arithmetic conversions.

### 3.3 Subtyping

`T ⊑ U` holds only when widening upward within the same family:

- `Int(a) ⊑ Int(b)` when `a <= b`;
- `Float(a) ⊑ Float(b)` when `a <= b`;
- it does not hold across families;
- narrowing does not hold and requires an explicit conversion.

## 4. Conversions

### 4.1 Classification

| Category          | Example                              | Implicit  | Semantics                                                              |
| ----------------- | ------------------------------------ | --------- | ---------------------------------------------------------------------- |
| lossless widening | `Int32 → Int64`, `Float32 → Float64` | Allowed   | Insert `Widen`                                                         |
| lossy narrowing   | `Int64 → Int32`, `Float64 → Float32` | Forbidden | `as` truncates/rounds, or use checked conversion                       |
| Int → Float       | `Int64 → Float64`                    | Forbidden | Precision may be lost; verification requires proof/explicit acceptance |
| Float → Int       | `Float64 → Int64`                    | Forbidden | Truncation/rounding rules are TBD; checked conversion is preferred     |

### 4.2 Conversion Matrix

| From → To          | Ordinary Code            | Verified Code                                               |
| ------------------ | ------------------------ | ----------------------------------------------------------- |
| Same-family widen  | Implicit                 | Implicit; generate a `Widen` term                           |
| Same-family narrow | Explicit `as` or checked | Checked, or prove `InRange`                                 |
| Int → Float        | Explicit `to_float`/`as` | Prove exact representability, or explicitly accept the loss |
| Float → Int        | Explicit `as` or checked | Checked, or prove the truncation semantics                  |

### 4.3 Two Exit Points for Narrowing

- `x as Int32`: explicit truncation/wrapping. It is available in ordinary code, but verified code
  treats it as a low-level escape hatch; lossy conversions require separate auditing.
- `to_int32_checked(x)`: returns `Option(Int32)` or `Result`; the caller must handle `None`.
  Verified code should prefer this form.
- `InRange`/`FitsInt32` refinement: proves that the value is within the target width's range and
  permits implicit/checked conversion.

Current status: `as` parses successfully, but IR generation reports E3005 `unhandled expression`
(Appendix A.6); when implementing B1, numeric casts must first be lowered to IR nodes; otherwise,
`as` is only a syntactic placeholder.

## 5. Literals and Constant Evaluation

- With an expected numeric type: the literal takes the expected type and undergoes a range check; an
  out-of-range value reports E4011.
- Without an expected type: integers default to `Int64`, and floating-point values default to
  `Float64`.
- Under an `Int32` expectation, `1` is an `Int32`; it is not first an `Int64` that is subsequently
  narrowed.
- Under a `Float32` expectation, a floating-point literal is checked for exact representability; if
  it is not exactly representable, ordinary code permits rounding, while verified code requires
  explicit acceptance.
- Constant folding evaluates at the target width; overflow reports E4011 at compile time and is not
  deferred to runtime.

## 6. Operators and Inference

### 6.1 Result Types

| Operator                     | Rule                                                                                                                                     |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Arithmetic `+ - * / %`       | Same-family join; both operands are widened to the result; the result type is no longer taken from the left operand                      |
| Comparison `== != < <= > >=` | Same-family join; the result is `Bool`                                                                                                   |
| Bitwise `&\|\^`              | Only Int is allowed; the result uses join                                                                                                |
| Shift `<< >>`                | The left operand determines the result width; the right operand uses Int; the shift amount's out-of-range behavior is defined separately |

Integer division truncates; constant division by zero reports an error, while runtime division by
zero reports E6001. Floating-point division follows IEEE semantics.

### 6.2 Operator Dispatch

v1 adopts **a single built-in join table**:

- Look up the table by operand width/family to obtain the result type and the widening to insert;
- Do not determine the result type from an operand's position;
- Do not duplicate width mappings across multiple modules;
- Once GATs/type families mature, the table may be moved to a type-level `Widen` function, without
  changing the semantics.

### 6.3 Generic Numeric Types

v1 supports only concrete widths plus defaulting:

- Numeric literals in generic functions default to `Int64`/`Float64`;
- Other widths require an explicit annotation or propagation from the call site;
- Width polymorphism such as `forall w. Int(w)` and width constraint solving are deferred to a later
  design; width variables are not introduced currently, to prevent inference from getting out of
  control.

## 7. Assignment, Parameters, Returns, and Fields

- For target type `U` and source type `T`: require `T ⊑ U`, or use an explicit conversion.
- Otherwise, report E1002, with text stating that “an explicit `as` or checked conversion is
  required from Int64 to Int32.”
- Container elements, array lengths, and FFI parameter/return positions follow the same rule.
- Currently, `Vec(T)(...)` does not check element types (Appendix A.4); B1 must add element-type
  checking at the container construction entry point and must not rely on the constructor allowing
  the program through.
- Function return and parameter positions do not permit implicit narrowing; upward widening is
  allowed.

## 8. Overflow: T2+

### 8.1 Proof Boundary

The proof system enters only in the following locations:

- Constraints of `Refined` types;
- Evidence field/construction-point obligations;
- Parameters, returns, and bodies of proof functions;
- Specification/type-family bodies, contracts, loop invariants, and termination measures.

An ordinary `Int64` has no refinement terms and does not enter the proof system.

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
- Failure to prove is a compile-time error (such as E4023/E2031), not a runtime error;
- Explicit `Wrapping`/bit-vector mode does not generate `NoOverflow` and is interpreted in terms of
  `bvadd`/`bvmul`.

“As needed” means that the condition is generated only when a proof goal or symbolic execution
actually uses the arithmetic, rather than for every `+` in a function body.

### 8.4 Runtime Representation

v1 recommends **a canonical i64 + width semantics** (see Q6):

- Retain the interpreter's `RuntimeValue::Int(i64)`, but every `Int(w)` value must be within the
  range for `w` at type boundaries;
- Operations, assignments, and casts mask/truncate according to the width;
- Debug assertions and tests pin down the invariant that every `Int(w)` value is within range;
- Integer widths in AOT/LLVM must match the type layer, or equivalence must be explicitly proved;
- If a value-level width representation is needed later, design it separately and do not mix two
  representations within this design.

## 9. Compiler and Standard Library Boundary

### 9.1 Core/Compiler

Retain only the mechanisms:

- Numeric types and widths, join, casts, and wrap runtime semantics;
- Literal range checks and constant folding;
- Refined type checking, VC generation, and the kernel;
- The lookup mechanism for a registry-based validation prelude.

The compiler does not know the business meaning of `Positive`, `Money`, or `NoOverflow`.

### 9.2 Standard Library

Default refined types, checked/wrapping operations, and proof lemmas all reside in `std.int`:

```yaoxiang
Positive: (x: Int64) -> Type = { x > 0 }
NonNegative: (x: Int64) -> Type = { x >= 0 }
NonZero: (x: Int64) -> Type = { x != 0 }

FitsInt32: (x: Int64) -> Type = {
    x >= -2147483648 && x <= 2147483647
}
```

`NoOverflow` also belongs in the standard library. Its definition requires a non-wrapping arithmetic
foundation; v1 uses a bit-vector formula: signed addition overflow can be determined using two's
complement, and `result = a + b` is the wrapped result:

```text
overflow(a, b) = ((a ^ result) & (b ^ result)) < 0
NoOverflowAdd(a, b) = !overflow(a, b)
```

Int8/16/32 may first be widened to Int64 and then range-checked; Int64 uses the bit-vector formula.
The multiplication overflow formula is more complex, so `NoOverflowMul64` may initially be
registered as a library lemma/future design rather than pretending that v1 covers it.

### 9.3 Registry-Based Validation Prelude

std exports a table of predicates with fixed names and signatures:

- `NoOverflowAdd8/16/32/64`, `NoOverflowSub8/16/32/64`, `NoOverflowMul8/16/32/64`;
- `FitsInt8/16/32` (source type `Int64`);
- `FitsFloat32` (source type `Float64`).

When the compiler encounters arithmetic in a proof context, it looks up the table by “result width +
operator” and generates an application of the corresponding predicate. The names and signatures are
a stable contract (fully qualified names; aliases do not change identity); std is responsible for
the definitions and lemmas; verification mode reports an error directly when the prelude is not
loaded and does not silently skip it.

### 9.4 Proof Library

`@std/int` provides lemmas:

```text
no_overflow_add32_of_le: ...
fits_int32_of_bounds: ...
add_comm: ...
```

The kernel checks the lemmas; the compiler does not hard-code proofs.

## 10. IR, Bytecode, Interpreter, and AOT

- IR value types retain `Int(w)`/`Float(w)`;
- Insert explicit `Widen`/`Narrow`/`IntToFloat`/`FloatToInt` nodes;
- The existing `Cast` instruction only performs runtime type_id conversion and is not a numeric
  width conversion; new numeric cast semantics or a new instruction is required;
- When the interpreter uses a unified i64 representation, mask each type boundary according to its
  width;
- Verify integer widths point by point in AOT/LLVM: i8/i16/i32/i64 must match the type layer, or
  equivalence must be explicitly proved;
- Map FFI exactly according to the C ABI and use explicit conversions at the boundary.

## 11. FFI and std

- C `int` → `Int32`, `long` → `Int64`, `float` → `Float32`, and `double` → `Float64`;
- FFI parameters/returns do not permit implicit narrowing/widening; use explicit conversions at the
  boundary;
- `std.int` provides `checked_*`, `wrapping_*`, conversion functions, and refined types;
- The standard library's own specifications and lemmas pass through the verification layer and do
  not rely on compiler special cases.

## 12. Interaction with the Verification Layer

- Within the proof boundary, arithmetic is interpreted as mathematical integers, with `NoOverflow`
  as a side condition;
- Outside the proof boundary, machine integers wrap and no VC is generated;
- Bit-vector mode is used for explicit `Wrapping` or specifications that require modular arithmetic;
- For SMT/search, interval analysis first discharges simple cases; complex cases use linear
  arithmetic/bit-vectors;
- Failure to prove produces `Unproven`, with a diagnostic containing the proposition, reason, and
  location;
- The only way to produce `Proved` is through the kernel; producers only submit candidates.

## 13. Diagnostics

| Scenario                                                          | Code                                          |
| ----------------------------------------------------------------- | --------------------------------------------- |
| Width mismatch/implicit narrowing                                 | E1002                                         |
| Literal/constant overflow                                         | E4011                                         |
| `NoOverflow`/`InRange` within the proof boundary cannot be proved | E4023 (general) or E2031 (refinement channel) |
| Division by zero (constant)                                       | E4010                                         |
| Division by zero (runtime)                                        | E6001                                         |

No new codes are introduced; if implementation reveals a need for a dedicated code, register it
under RFC-013 and create a separate entry.

## 14. Migration and Baseline

- Behavior of same-width code remains unchanged;
- Mixed-width code may fail or have a different result type under B1; classify each case as either a
  “bug fix” or an “intentional break”;
- Regenerate corpus differential tests and IR snapshots in the same commit and manually review the
  diff;
- The `Int`/`Float` aliases remain 64-bit and do not change the existing defaults;
- Ordinary code does not generate `NoOverflow` VCs; verified code gains obligations, which must be
  recorded in the migration table.

## 15. Coverage Matrix and Acceptance

The rows/columns of the coverage matrix are:

- Rows: `Int8/16/32/64`, `Float32/64`, and Int×Float;
- Columns: literals, `+ - * / %`, comparisons, bitwise operations, shifts, assignments, parameters,
  returns, fields, constant folding, IR, interpreter, AOT, FFI, refinement predicates, `NoOverflow`,
  `InRange`, and checked/wrapping.

Every cell must specify a “rule + test + gate”; any cell without a rule/test must be explicitly
registered as “unsupported”. B1 acceptance does not mean that “addition works”; it means that the
matrix is closed.

## 16. Open Questions and Pending Decisions

| #   | Question                      | Options                                      | Recommendation                                   |
| --- | ----------------------------- | -------------------------------------------- | ------------------------------------------------ |
| Q1  | Should Int↔Float be explicit? | Explicit / implicit conversion to Float64    | Explicit                                         |
| Q2  | Narrowing exit points         | `as` only / checked only / both              | Both                                             |
| Q3  | Generic numeric types         | Concrete widths in v1 / width polymorphism   | Concrete widths in v1                            |
| Q4  | `NoOverflowMul64`             | Bit-vector formula / library lemma / MathInt | Start with a library lemma and complete it later |
| Q5  | Overflow in ordinary code     | No VC / optional lint / default error        | No VC + optional lint                            |
| Q6  | Runtime representation        | Canonical i64 + mask / value-level width     | Canonical i64 + mask (v1)                        |
| Q7  | Out-of-range shift            | Truncate / error / checked                   | TBD                                              |
| Q8  | `as` from float to integer    | Truncate / round / checked                   | Checked first; `as` truncates                    |

## Appendix A: Current-State Probe Table

### A.1 Method

- Probe date: 2026-12-11; code baseline `935df4612`; command:
  `target/debug/yaoxiang-rs.exe check --json --no-progress <file>`.
- Each probe is a minimal `.yx` file; probe files are written only to a local temporary directory
  and are not committed; the table below contains the results themselves.
- There are 626 entries in total: 555 in the main matrix (width pairs × operators / positions /
  literals) + 71 supplementary entries (assignments, annotations, arguments, containers, and
  constants).
- To read the result type: write the expected type as an unrelated type such as `Bool`, then read
  the actual type from E1012's `found '<type>'`; `OK` means that the probe passed under that
  expected type.
- This is an audit of “current behavior,” not a specification; Sections 3–8 of this document define
  the specification.

### A.2 Result Type of `+`

| Left \ Right | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| ------------ | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8         | int8    | int8    | int8    | int8    | float64 | float64 |
| Int16        | int16   | int16   | int16   | int16   | float64 | float64 |
| Int32        | int32   | int32   | int32   | int32   | float64 | float64 |
| Int64        | int64   | int64   | int64   | int64   | float64 | float64 |
| Float32      | float64 | float64 | float64 | float64 | float32 | float32 |
| Float64      | float64 | float64 | float64 | float64 | float64 | float64 |

Same-family arithmetic takes the left operand; Int×Float is always `Float64`; when `Float32` is the
right operand, the result also falls back to the left operand.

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

Comparisons between the same family at the same width produce `Bool`; comparisons between mixed Int
widths or between Int and Float produce E1002.

### A.4 Positions

**Return position** (6×6; off-diagonal entries give E1012's `found`, meaning there is no implicit
conversion):

| Source \ Target | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| --------------- | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8            | OK      | int8    | int8    | int8    | int8    | int8    |
| Int16           | int16   | OK      | int16   | int16   | int16   | int16   |
| Int32           | int32   | int32   | OK      | int32   | int32   | int32   |
| Int64           | int64   | int64   | int64   | OK      | int64   | int64   |
| Float32         | float32 | float32 | float32 | float32 | OK      | float32 |
| Float64         | float64 | float64 | float64 | float64 | float64 | OK      |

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

Container construction has no element-type check: both String in `Vec(Int64)` and Int64 in
`Vec(Int32)` pass; under an expected type of `Vec(Int32)`, `[1, 2]` is inferred as `Vec(Int64)`.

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
range check.

### A.6 Special Probes

| Probe                                    | Current Result                                                           |
| ---------------------------------------- | ------------------------------------------------------------------------ |
| `x: Int64 = MAX; x + 1`                  | Passes; no overflow is reported at compile time                          |
| `1 / 0` (`Int64`)                        | Passes; no division-by-zero error is reported at compile time            |
| `2147483647 + 1` (no annotation)         | Infers `Int64`; this is not an Int32 overflow probe                      |
| `a: Int32 << b: Int64`                   | Result is `Int32`                                                        |
| `a: Int64 << b: Int32`                   | Result is `Int64`                                                        |
| `a as Int32` / `as Int64` / `as Float64` | Parsing succeeds, but IR generation reports E3005 `unhandled expression` |
| `Float32 + Float64`                      | Result is `Float32` (left operand)                                       |
| `Int32 < Int64`                          | E1002                                                                    |

### A.7 Conclusions

The current implementation is neither B1 nor a uniform “left operand” rule:

1. Same-family arithmetic takes the left operand; Int×Float is always `Float64`;
2. Returns/fields accept only exactly identical types; assignments/parameters accept Int→Float but
   do not accept integer widening;
3. There is no widening between Float widths (even `Float32 → Float64` is rejected);
4. Literals recognize only 64-bit types, with no expected-type propagation;
5. `Vec(T)(...)` does not check element types, which is an independent type-system hole;
6. Int64 constant overflow/division by zero is not reported at compile time;
7. The `as` syntax exists, but IR does not implement it.

These constitute the “before” baseline for the B1 rules; the rule tables cannot be based on current
behavior.

### A.8 Follow-Ups

- IR value types, interpreter runtime values, and AOT widths;
- overflow values from constant folding (whether they wrap and at which layer);
- the actual storage/arithmetic precision of Float32;
- FFI boundary widths;
- the type-checking gap in container constructors.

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

The signatures will be adjusted during the implementation round according to the actual type
parameters/width parameters; the names and fully qualified identities remain stable.

---
title:
  'RFC 022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)'
status: 'Deprecated'
author: 'Chen Xu'
created: '2026-03-16'
updated: '2026-06-07 (Deprecated: superseded by the compile-time evaluation type system)'
---

> **⚠️ Deprecated (DEPRECATED)**
>
> This RFC has been superseded by
> **[RFC-027: Compile-Time Evaluation Types and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md)**.
>
> **Reason for deprecation**: 022 designed specifications as bolted-on syntax in the form of `//!`
> comments, which runs counter to the fundamental principle of the Curry-Howard isomorphism—"No
> `//!` comments. No separate specification language. Everything is within the type system." The new
> design treats compile-time evaluation types as first-class citizens and replaces comment-based
> specifications with a unified compile-time Boolean evaluation pipeline. The split Debug/Release
> verification modes have also been replaced by a unified three-level True/False/Unknown
> return-value model.
>
> This document is retained for historical reference only.

---

# RFC 022: Hoare Logic Static Verification Support (Specification Comments and Specification Types) [Deprecated]

> **References**:
>
> - [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md)
> - [RFC-011: Generic System Design](../accepted/011-generic-type-system.md)
> - [RFC-009: Ownership Model](../accepted/009-ownership-model.md)

## Summary

This RFC proposes introducing a **Hoare logic static verification mechanism** into the YaoXiang
language, allowing developers to write preconditions, postconditions, and loop invariants in
comments in the form of `//!` or `/*! ... !*/`. Mandatory static verification is performed during a
Debug Build, and a Release Build may proceed only after verification succeeds. During a Release
Build, specification comments are ignored (with zero overhead), and verification caches are cleared.
Specifications themselves are treated as part of the type system, forming "specification types" such
as `Requires(P)` and `Ensures(P)`, which users can extend. This design aims to preserve the
simplicity of the language while providing high-reliability guarantees for critical code and
integrating seamlessly with YaoXiang's unified type model.

## Motivation

### Why Is This Feature/Change Needed?

YaoXiang already guarantees memory safety and thread safety through its ownership model (RFC-009)
and concurrency model (RFC-001), but logical correctness still depends on testing. Logical errors
can have catastrophic consequences in systems programming and safety-critical domains such as
aerospace, finance, and operating-system kernels. Existing approaches, such as Rust's borrow
checker, cannot catch such errors. Hoare logic provides a mathematical means of proof, but
traditional formal verification tools often require a separate specification language and have a
steep learning curve.

### Current Problems

- Logical correctness can only be validated through testing and cannot be guaranteed at compile time
- Critical systems code lacks a means of formal verification
- Existing formal verification tools have a steep learning curve and are disconnected from
  mainstream programming languages

## Proposal

### Core Design

Our goal is to design a **lightweight, language-integrated** static verification scheme:

- **Debug Builds require verification**: Developers write specifications for modules that require
  high reliability, and a Release Build can proceed only after they pass verification during a Debug
  Build
- **Elegant syntax**: Uses `//!` comments, introduces no new keywords, and can be recognized by
  editor syntax highlighting
- **Integrated with the type system**: Specifications become part of the type, participate in type
  checking, and support user-defined specification types
- **Provable and testable**: Specifications can be statically proven or degraded to runtime
  assertions, enabling gradual adoption

### 1. Specification Comment Syntax

At the beginning of a function body or loop body, use `//!` for a single line or `/*! ... !*/` for
multiple lines to write specifications.

#### 1.1 Unified Specification Syntax

Specifications use YaoXiang's unified `name: Type = expression` syntax model and integrate fully
with the type system:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0
    //! ensures: GreaterOrEqual(result, arr[0..n])
    //! ensures: ExistsMax(result, arr[0..n])
    // Implementation...
}
```

- A specification is essentially a **type declaration**, with a Boolean expression on the right-hand
  side
- The left-hand side is a specification type instance and may have type parameters
- The special variable `result` can be used to represent the return value

#### 1.2 Loop Specifications

```yaoxiang
while i < n {
    /*! invariant: Bounds[i, n] = 0 <= i <= n
                  && SumInvariant[s, arr[0..i]] !*/
    s = s + arr[i]
    i = i + 1
}
```

#### 1.3 Specification Expressions

The Boolean expression on the right-hand side of a specification uses YaoXiang expression syntax and
supports:

- Arithmetic, comparison, and logical operations
- Quantifiers: `forall i in 0..n: P(i)` and `exists i in 0..n: P(i)`—logical constructs built into
  the language
- Function calls, which must be pure functions

### 2. Specification Type System

Specification types are essentially ordinary YaoXiang types and are fully consistent with the
unified syntax model.

#### 2.1 Built-in Specification Types

The compiler provides the following common specification types, which can be used directly in
specifications:

```yaoxiang
// Built-in specification type definitions
NonEmpty: (T: Type) -> Type = { len: T; len > 0 }
Positive: Type = { x: Int; x > 0 }
GreaterOrEqual: (T: Type) -> Type = { result: T, arr: Array(T); result >= arr[0] && forall i in 1..arr.len: result >= arr[i] }
Bounds: (T: Type) -> Type = { i: T, n: T; 0 <= i && i <= n }
SumInvariant: (T: Type) -> Type = { s: T, arr: Array(T); s == sum(arr[0..i]) }

// Quantifier constructs (built into the language, not functions)
forall: (start: Int, end: Int, pred: (Int) -> Bool) -> Bool
exists: (start: Int, end: Int, pred: (Int) -> Bool) -> Bool
```

#### 2.2 User-defined Specification Types

Exactly like ordinary type definitions, users can define their own specification types:

```yaoxiang
// Define a positive integer specification
Positive: Type = { x: Int; x > 0 }

// Define a sorted array specification
Sorted: (T: Ord) -> Type = {
    arr: Array(T);
    forall i in 0..arr.len-1: arr[i] <= arr[i+1]
}

// Define a maximum value specification
ExistsMax: (T: Ord) -> Type = {
    result: T, arr: Array(T);
    exists i in 0..arr.len: result == arr[i]
    && forall j in 0..arr.len: result >= arr[j]
}
```

Using custom specifications:

```yaoxiang
sqrt: (x: Positive) -> Float = {
    //! ensures: SquareRootResult(result, x) = result * result <= x && (result+1)*(result+1) > x
    // Implementation...
}

binary_search: (T: Ord) -> ((arr: Sorted(Array(T)), key: T) -> Option(Index)) = {
    //! ensures: SearchResult(result, arr, key)
    // Implementation...
}
```

Like other types, specification types support generic parameters and type constraints and can
participate in type inference.

### 3. Compilation Modes

| Mode                 | Behavior                                                                                                                                                     | Option                                        |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------- |
| **Debug Build**      | Parse specifications, generate verification conditions, and invoke an SMT solver to prove them; a Release Build may proceed only after verification succeeds | `yaoxiangc --debug source.yx`                 |
| **Release Build**    | Ignore all `//!` comments and generate no code; clear all verification caches; enable aggressive optimizations                                               | `yaoxiangc --release source.yx`               |
| **Runtime checking** | Convert specifications into runtime assertions and panic when a specification is violated                                                                    | `yaoxiangc --enable-runtime-checks source.yx` |

In verification mode, if a proof fails, the compiler reports an error and may provide a
counterexample, such as input values.

### 4. Verification Mechanism

The compiler converts specifications into verification conditions (VCs) and sends them to an
integrated SMT solver such as Z3. The verification process is approximately as follows:

1. Collect a function's `requires` and `ensures` specifications and a loop's `invariant`
2. Generate loop-invariant proof obligations for each loop: the invariant must hold before entering
   the loop, be preserved after every iteration, and imply the postcondition after the loop exits
3. Convert the function body into a logical formula and combine it with the specifications to form
   verification conditions
4. Invoke the SMT solver to check satisfiability

If the solver returns `unsat` (unsatisfiable), the specification holds; otherwise, a counterexample
is reported.

### 5. Integration with Testing

Runtime checking mode can convert specifications into assertions for testing. Combined with
specification coverage tooling, it can assess how thoroughly tests cover the specifications. Future
work may consider specification-mining tools that automatically infer candidate specifications from
tests.

### 6. Editor Support

`//!` and `/*! ... !*/` can be recognized by editors as special comments and assigned a different
color, such as purple, to distinguish them from ordinary comments. The language server can provide
specification hover information, completion, and verification error reporting.

## Detailed Design

### Syntax Changes

| Before                          | After                                                |
| ------------------------------- | ---------------------------------------------------- |
| No specification comment syntax | Allow `//!` and `/*! ... !*/` specification comments |

### 7.1 Syntax Extension

Based on the existing syntax (RFC-010), zero or more `//!` or `/*! ... !*/` comments may appear at
the beginning of function bodies and loop bodies. Specification syntax is consistent with the
unified type syntax:

```
spec_comment     ::= ('//!' spec_line) | ('/*!' spec_block '!*/')
spec_line        ::= spec_name ':' type_expr '=' expr
spec_name        ::= 'requires' | 'ensures' | 'invariant'
spec_block       ::= (spec_name ':' type_expr '=' expr ';')*
```

- A specification is essentially a type declaration:
  `specification name: specification type = Boolean expression`
- `type_expr` is a specification type expression and may have type parameters
- `expr` uses YaoXiang expression syntax and supports quantifiers

### 7.2 Type Checking

In verification mode, the compiler converts specification comments into corresponding specification
type instances and records them in the metadata of the function or loop.

### 7.3 Verification Condition Generation

Using weakest-precondition or strongest-postcondition calculi, combined with loop invariants, the
compiler generates first-order logical formulas. The generated VCs use the SMT-LIB format and invoke
an external solver.

### 7.4 Error Reporting

If a proof fails, the solver may provide a model serving as a counterexample. The compiler should
convert these counterexamples into a readable form, such as concrete input values, to help users
debug the issue.

### 7.5 Runtime Checking

In `--enable-runtime-checks` mode, the compiler converts specifications into `assert` statements:

- `requires`: Insert `assert(cond)` at the function entry
- `ensures`: Insert `assert(cond)` before every function return point, replacing `result` with the
  actual return value
- `invariant`: Insert `assert(cond)` at the beginning of the loop body

### 7.6 Integration with Existing Designs

- **Ownership model**: Expressions in specifications obey ownership rules and can only read, not
  write (pure functions), thereby avoiding side effects
- **Generic system**: Specification types support generic parameters, such as `Requires(P)`, and can
  be combined with generic functions and types
- **Dependent types**: Values in specifications naturally depend on types, such as the array length
  `n`

### Type System Impact

- Specification types are ordinary YaoXiang types and are consistent with the unified syntax model
- The compiler provides common built-in specification types, including `Positive`, `NonEmpty`, and
  `GreaterOrEqual`
- Users can define custom specification types through ordinary type definitions
- Specification types can have generic parameters and support type constraints

### Runtime Behavior

- **Debug Build**: Invokes an SMT solver for static verification, increasing compilation time;
  caches verification results after successful validation
- **Release Build**: Ignores specification comments with zero runtime overhead; clears all
  verification caches; enables aggressive optimizations such as Span cache invalidation
- **Runtime checking mode**: Generates assert statements to detect violations at runtime

### Compiler Changes

- Parser: Recognizes specification comment syntax
- Semantic analysis: Collects specifications and converts them into specification types
- Verification backend: Generates verification conditions and invokes an SMT solver
- Code generation: Supports runtime checking mode

### Backward Compatibility

- ✅ Fully backward compatible
- Specification comments are ignored during ordinary compilation and do not affect existing code
- Specifications are ignored during a Release Build, with no additional overhead

## Trade-offs

### Advantages

- **Debug Build verification**: Mandatory verification during a Debug Build ensures logical
  correctness
- **Elegant syntax**: Pure comments require no new keywords and are editor-friendly
- **Integration with the type system**: Specifications are types and are extensible
- **Gradual adoption**: Adoption can progress from runtime checks to static verification
- **Improved reliability**: Captures logical errors that are difficult to detect through testing

### Disadvantages

- **Compilation time**: Verification mode may significantly increase compilation time
- **Learning curve**: Developers must learn how to write effective specifications and quantifiers
- **SMT solver limitations**: Some complex properties may not be automatically provable

## Alternatives

| Alternative                                        | Advantages                            | Disadvantages                                                     |
| -------------------------------------------------- | ------------------------------------- | ----------------------------------------------------------------- |
| New keywords, such as `requires`                   | Intuitive syntax                      | Introduces new keywords and undermines simplicity                 |
| Separate specification files, such as CVL          | Separates specifications from code    | Increases the number of files and makes synchronization difficult |
| Runtime assertions only                            | Simple to implement                   | Cannot provide static guarantees                                  |
| **This approach (comments + specification types)** | Balances simplicity and functionality | Requires editor support                                           |

## Implementation Strategy

### Phase Breakdown

| Phase                                 | Content                                                                                                                                                                                                                                      |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1: Basic Support**            | Extend the parser to recognize `//!` and `/*! ... !*/` comments and attach them to AST nodes; collect specifications in verification mode and generate simple verification conditions (arithmetic comparisons only); integrate the Z3 solver |
| **Phase 2: Quantifier Support**       | Support quantifier expressions and translate them to SMT-LIB `forall`/`exists`; provide IDE highlighting and hover information for specifications                                                                                            |
| **Phase 3: Optimization and Tooling** | Support incremental verification and cache verified modules; provide specification coverage reports and specification-mining tools that generate candidate specifications from tests                                                         |

### Dependencies

- RFC-009: Ownership Model—Specification expressions require pure-function semantics
- RFC-010: Unified Type Syntax—The specification type system is based on the type system
- RFC-011: Generic System Design—Specification types support generic parameters

### Risks

1. **Complexity of SMT solver integration**: Integrating solvers such as Z3 may present technical
   challenges
   - Mitigation: Use mature Rust Z3 bindings and gradually expand the supported expression types

2. **Difficulty debugging failed proofs**: When the SMT solver cannot prove a specification, users
   may have difficulty understanding the reason
   - Mitigation: Provide clear error messages and counterexample explanations

3. **Performance overhead**: Verification mode may significantly increase compilation time
   - Mitigation: Implement incremental verification and caching mechanisms

## Open Questions

- [ ] **Scope of quantifier support**: Are nested quantifiers supported? Are higher-order
      quantifiers supported?
- [ ] **Loop invariant inference**: Will the compiler automatically infer simple invariants?
- [ ] **Counterexample format for failed proofs**: What is the most effective way to present
      counterexamples?
- [ ] **Integration with other verification tools**: Should integration with proof assistants such
      as Coq and Lean be considered?

## References

- [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md)
- [RFC-011: Generic System Design](../accepted/011-generic-type-system.md)
- [RFC-009: Ownership Model](../accepted/009-ownership-model.md)
- [JML Reference Manual](https://www.openjml.org/)
- [The SPARK Toolset](https://www.adacore.com/about-spark)
- [Z3 SMT Solver](https://github.com/Z3Prover/z3)

---

## Lifecycle and Destination

```
┌─────────────┐
│   草案      │  ← 作者创建
└──────┬──────┘
       │
       ▼
┌─────────────┐
│  审核中     │  ← 社区讨论
└──────┬──────┘
       │
       ├──────────────────┐
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│  已接受     │    │  已拒绝     │
└──────┬──────┘    └──────┬──────┘
       │                  │
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│ accepted/  │    │    rfc/     │
│ (正式设计)  │    │ (保留原位)  │
└─────────────┘    └─────────────┘
```

### Status Description

| Status           | Location                | Description                                                |
| ---------------- | ----------------------- | ---------------------------------------------------------- |
| **Draft**        | `docs/design/rfc/`      | Author's draft, awaiting submission for review             |
| **Under Review** | `docs/design/rfc/`      | Open to community discussion and feedback                  |
| **Accepted**     | `docs/design/accepted/` | Becomes a formal design document and enters implementation |
| **Rejected**     | `docs/design/rfc/`      | Retained in the RFC directory, with its status updated     |

### Actions After Acceptance

1. Move the RFC to the `docs/design/accepted/` directory
2. Update the filename to a descriptive name, such as `hoare-logic-static-verification.md`
3. Update the status to "Official"
4. Update the status to "Accepted" and add the acceptance date

### Actions After Rejection

1. Retain the RFC in the `docs/design/rfc/` directory
2. Add the rejection reason and date at the top of the file
3. Update the status to "Rejected"

---
title: 'RFC-011: Generic System Design - Zero-Cost Abstractions and Macro Replacement'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-02-14'
updated: '2026-12-18 (type contracts, general lowering, and cross-task capability wiring)'
issue: '#128, #640'
issues_impl:
  - '#45'
  - '#46'
  - '#73'
  - '#90'
  - '#96'
  - '#40'
  - '#151'
pr_impl:
  - '#122'
---

# RFC-011: Generic System Design - Zero-Cost Abstractions and Macro Replacement

> **Implementation Status**: The joint revision for #640 has been accepted, but the migration of
> C1's type contracts and general lowering has not yet begun. The implementation status of existing
> features in this document is unchanged by the revision's status.

## Abstract

This document defines the **generic system design** of the YaoXiang language. It uses powerful
generics to achieve zero-cost abstraction, reduces reliance on macros through compile-time
optimization, and provides a dead code elimination mechanism.

**Core Design**:

- **Unified signature syntax**: Generic parameters `(T: Type, R: Type) -> ...` use the same syntax
  as ordinary parameters
- **Type self-description mechanism**: `Type` is a language-level special entity, and `Type`
  positions in signatures are inferred and filled automatically
- **Type constraints**: Multiple constraints such as `T: Dup + Add`, and function type constraints
- **Ownership and resource contracts**: Move, ValueCopy, Dup, Clone, and Drop are determined by the
  type; aggregate derivation and cross-module signature reuse use the same constraint representation
- **Cross-task capability TaskSafe**: Aggregates and task environments are recursively derived
  automatically; library types expose implementations; generic constraints are written as
  `T: TaskSafe`
- **Associated types**:
  `Iterator: (Item: Type) -> Type = { next: () -> Option(Item), has_next: () -> Bool }`
- **Compile-time generics**: `N: Int` generic value parameters, instantiated with compile-time
  constants
- **Conditional types**: `If: (C: Bool, T: Type, E: Type) -> Type` type-level computation and type
  families

**Value**:

- Zero-cost abstraction: compile-time monomorphization with no runtime overhead
- Dead code elimination: instantiation graph analysis + LLVM optimization
- Macro replacement: generics replace 90% of macro use cases
- Type safety: compile-time checking and IDE-friendly diagnostics
- **Explicit over implicit**: `Type` is self-describing, and the compiler infers it automatically

## Reference Documents

This document's design is based on the following documents:

| Document                                                                                                 | Relationship              | Description                                                                         |
| -------------------------------------------------------------------------------------------------------- | ------------------------- | ----------------------------------------------------------------------------------- |
| [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)                                               | **Syntax basis**          | Integrates generic syntax with the unified `name: type = value` model               |
| [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)                                               | **Call syntax**           | Section 6: generic call syntax—unified `()` application; `[]` is completely removed |
| [RFC-009: Ownership Model](009-ownership-model.md)                                                       | **Type system**           | Move/ValueCopy/Dup/Clone/Drop and generic constraints                               |
| [RFC-024: Structured Parallelism Semantics Based on spawn](024-concurrency-model.md)                     | **Execution model**       | TaskScope, Future, and TaskSafe                                                     |
| [RFC-008: Runtime Model](008-runtime-concurrency-model.md)                                               | **Compiler architecture** | Generic monomorphization and compile-time optimization strategies                   |
| The type universe idea (see the identically named section below)                                         | **Theoretical core**      | Type universe hierarchy model and value-dependent type design                       |
| [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md) | **Termination checking**  | Automatic measure synthesis and compile-time evaluation safety guarantees           |

## The Type Universe Idea and Value-Dependent Types

YaoXiang's generic system is built on the **type universe idea**, a mental model that unifies all
concepts in the language into a layered structure. Its central innovation is elevating
**value-dependent types** to first-class citizens at the Type2 layer.

### What Are Value-Dependent Types?

A **value-dependent type** is a type that depends on one or more **values**, rather than only on
other types. These values can be evaluated at compile time, providing type-safety guarantees during
compilation.

```yaoxiang
# Traditional generics: type parameter
List: (T: Type) -> Type

# Value-dependent types: value parameter
Array: (T: Type, N: Int) -> Type  # Array type depends on length value N
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type  # Matrix type depends on number of rows and columns
```

### Layering of Container Type Names

The language layer has three container concepts. The ownership of length information is their
fundamental distinction:

| Type          | Length        | Semantics                                            | Underlying implementation                         |
| ------------- | ------------- | ---------------------------------------------------- | ------------------------------------------------- |
| `Array(T, N)` | Type          | **Fixed-length** array, with N in the type           | Core primitive (stack/inline preferred)           |
| `Vec(T)`      | Runtime value | **Primitive buffer with runtime length**, growable   | Core primitive (contiguous heap buffer)           |
| `List(T)`     | Runtime value | Growable-list annotation with the source name `List` | Same as `Vec(T)` (source-name landing normalized) |

The division of responsibility among the three is:

- **`Array(T, N)` is the only form that places length in the type**—because length is a compile-time
  constant, out-of-bounds failures can be rejected at compile time (`a[5]` when `a: Array(Int, 3)`
  is a direct compile-time error; see “Compile-Time Dimension Validation” below).
- **`Vec(T)` is the minimal foundation for runtime-length data**—it provides only four capabilities:
  allocation, length retrieval, reading and writing, and growth. Capacity policy, growth factor, and
  shrinking behavior are intentionally unspecified. It is the raw material for building other
  containers.
- **`List(T)` is not a type independent of `Vec(T)`**—since commit 22a67d93, `std/list.yx` is
  implemented entirely on `Vec(T)` and no longer defines a `List` record; the source name `List`
  uniformly lands in the `Vec` domain of the type system (#403 landing normalization). The library
  owns all growable semantics, including when to grow, how much to grow, and whether sharing is
  possible. The compiler does not participate.

The construction form of `Vec(T)` has two layers: type parameters first, then construction
arguments:

```yaoxiang
# Empty construction—length 0, elements appended later
v = Vec(Int)()

# Element construction—length determined by number of elements
w = Vec(Int)(1, 2, 3)          # Length 3

# Slot allocation—allocate n zero-value slots
buf = Vec(Int)(len=64)         # Length 64, all elements are zero values
```

> Slot allocation uses the **field-name form** (`len=`) rather than the positional form: a
> positional single integer would be ambiguous with a “single-element vector” (`Vec(Int)(64)` cannot
> distinguish “length 64” from “one element whose value is 64”). This is consistent with the unified
> generic construction rule: field-name arguments are bound by name and are not affected by
> positional inference.
>
> This is the only primitive required for library-level growth—`std.list`'s `push` writes directly
> at the end of the buffer (`Vec` growth leaves gaps), while expansion and relocation are performed
> by the library on the `Vec` primitive:
>
> ```yaoxiang
> new_data = Vec(T)(len=self.length * 2)
> ```
>
> All decisions about when to grow, how much to grow, and whether to shrink are made by `std.list`.
> `Vec` does not implement a capacity policy.

Moving upward from the foundation, performance decreases while flexibility increases: `Array` >
`Vec`.

> Naming rationale: `Vec`/`vector` refer to a growable sequence with runtime length in mainstream
> languages (Rust/C++), whereas `Array` has a fixed length.

### Core Advantages of Value-Dependent Types

Compared with traditional generics, YaoXiang's value-dependent types offer the following core
advantages:

| Feature                  | Traditional generics (C++/Rust)                            | YaoXiang value-dependent types                                   |
| ------------------------ | ---------------------------------------------------------- | ---------------------------------------------------------------- |
| Values a type depends on | Depends only on type parameters                            | May depend on any value, including the result of a function call |
| Compile-time evaluation  | C++ templates require manual specialization; Rust has none | Automatic compile-time evaluation with guaranteed termination    |
| Type-level computation   | Template metaprogramming (complex/dangerous)               | Unified type-level computation engine                            |
| Type safety              | None in C++; limited in Rust                               | Complete type safety with compile-time checking                  |
| Dimension validation     | Runtime checks or manual specialization                    | Compile-time dimension validation with no runtime overhead       |

### The Type Universe Hierarchy and Value-Dependent Types

The type universe idea divides language concepts into different layers according to semantic role.
Value-dependent types reside at the **Type2 layer**:

| Layer     | Role                                                  | Examples                                                                                                        |
| --------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Type-1    | Values                                                | `42`, `factorial(5)`, the function itself                                                                       |
| Type0     | Metatype keyword                                      | `Type`                                                                                                          |
| Type1     | Concrete types                                        | `Int`, `String`, `Array(Int, 3)`                                                                                |
| **Type2** | **Functions/type constructors/value-dependent types** | `add: (Int, Int) -> Int`, `Array: (T: Type, N: Int) -> Type`, `Matrix: (T: Type, Rows: Int, Cols: Int) -> Type` |

**Key design**: Functions, type constructors, and value-dependent types at the Type2 layer use
**unified syntax**; all have the form `(params) -> result`:

- Ordinary function: `(Int, Int) -> Int` → the result is a value
- Type constructor: `(T: Type) -> Type` → the result is a type
- Value-dependent type: `(T: Type, N: Int) -> Type` → the result is a type that depends on value
  parameter N

> **Curry-Howard correspondence**: This unification is not an accident. The Curry-Howard
> correspondence states that “types are propositions and programs are proofs”—the function type
> `A → B` corresponds to the logical implication “if A, then B”; the generic type
> `(T: Type) -> Type` corresponds to universal quantification, “for every type T”; and the
> value-dependent type `(n: Int) -> Type` corresponds to “for every integer n, there exists a type.”
> YaoXiang unifies functions, type constructors, and value-dependent types at the Type2 layer,
> essentially unifying “proof” and “computation” as the same concept—**constructive proof**. This is
> the direct expression of the Curry-Howard correspondence in language design: one form,
> `(params) -> result`, carries both logical propositions and computational processes.

### Compile-Time Determinism Guarantees

The type universe idea requires that **everything at the Type level is determined at compile time**.

```yaoxiang
# Compile-time dimension validation example
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows),
    # Compile-time check: dimensions must be positive
    _assert: Assert(Rows > 0),
    _assert: Assert(Cols > 0),
}

# Create a 3x3 identity matrix - performed at compile time
identity: (T: Add + Zero + One, N: Int) -> ((size: N) -> Matrix(T, N, N)) = {
    matrix = Matrix(T, N, N)()
    # ...
}

# Compile-time computation: factorial(3) = 6; array size determined at compile time
arr: Array(Int, factorial(3)) = Array(Int, 6)()
```

The compiler automatically:

1. Detects function calls in type positions
2. Performs compile-time termination checking on the function (see the termination-checking
   mechanism below)
3. Evaluates it at compile time
4. Embeds the result in the generated type

### Use Cases for Value-Dependent Types

#### Compile-Time Dimension Validation

```yaoxiang
# Matrix multiplication: compile-time validation of matching dimensions
multiply: (T: Add + Multiply + Zero,
           Rows: Int, Cols: Int, M: Int) -> ((
    a: Matrix(T, Rows, Cols),
    b: Matrix(T, Cols, M)
) -> Matrix(T, Rows, M)) = {
    # Compile-time check: a.Cols == b.Rows, otherwise compile error
    result = Matrix(T, Rows, M)()
    # ...
}

# Errors are caught at compile time:
# multiply(matrix_2x3, matrix_4x2)  # Compile error: 2 != 4
```

#### Type-Safe Array Sizes

```yaoxiang
# Array size is a compile-time constant
Array: (T: Type, N: Int) -> Type = {
    data: Array(T, N),
    length: N,
}

# N is a compile-time constant and can be used in type-level computation
first_three: Array(Int, 3) = Array(Int, 3)(1, 2, 3)
# first_three.length == 3 (known at compile time)
```

#### Compile-Time Coverage Goal for Boundary Failures

> **Implementation status note**: Container types have been de-specialized—`Array(T, N)` is a const
> generic constructor, and literal-context landing and `in` membership predicates have been
> implemented. The N and element type at the `Array(T, N)` literal landing site are enforced by
> compile-time validation (E1002), so **N is trusted**—the mechanism in this section can be built on
> “annotation N == runtime length.” The current `[]` out-of-bounds error (E6003) and missing Dict
> key (E6008) are **runtime errors during the transition**; value-dependent types in this section
> are the target mechanism for moving these boundary failures to **compile time**:
>
> - Const index: `a[5]` (where 5 is a compile-time constant) is rejected at compile time when
>   `a: Array(Int, 3)`;
> - Value index: `a[i]` requires the precondition `i < len(a)`, proven by the value-dependent type
>   contract;
> - The `in` predicate is the foundation of Hoare-logic preconditions: `n in 1..10` and
>   `x in some_set` are both compile-time-provable propositions.
>
> The complete design of refinement types will be added to this section when implemented.

#### Conditional Types

```yaoxiang
# Type-level If
If: (C: Bool, T: Type, E: Type) -> Type = match C {
    True => T,
    False => E,
}

# Type family
AsString: (T: Type) -> Type = match T {
    Int => String,
    Float => String,
    Bool => String,
    _ => String,
}
```

#### Generic Functions

```yaoxiang
# map: generic function; type parameters T and R are determined at compile time
map: (T: Type, R: Type) -> (
    (list: List(T), f: (x: T) -> R) -> List(R)
) = (list, f) => {
    result = List(R)()
    for x in list {
        result.push(f(x))
    }
    return result
}

# Usage is fully transparent; types are inferred automatically
numbers = List(Int)()   # Value construction uses the two-layer form (see §9.1); populate elements with push
numbers.push(1)
numbers.push(2)
numbers.push(3)
doubled = map(numbers, (x) => x * 2)  # Inferred as map[Int, Int]
```

### Comparison with Other Languages

| Feature                                                       | C++ templates          | Rust generics  | Haskell GADT   | **YaoXiang**                                                               |
| ------------------------------------------------------------- | ---------------------- | -------------- | -------------- | -------------------------------------------------------------------------- |
| Type parameters                                               | ✅                     | ✅             | ✅             | ✅                                                                         |
| Value-dependent types                                         | ❌                     | ❌             | ✅             | ✅                                                                         |
| Compile-time evaluation                                       | Template instantiation | ❌             | ✅             | ✅                                                                         |
| Termination guarantee                                         | ❌                     | ❌             | ❌ (dangerous) | ✅ (automatic measure exploration + explicit measure, RFC-027)             |
| Type safety                                                   | ❌ (macro expansion)   | ✅             | ✅             | ✅                                                                         |
| Unified syntax                                                | ❌                     | ❌             | ❌             | ✅                                                                         |
| Compile-time dimension validation                             | Manual specialization  | Runtime checks | Type families  | Automatic compile-time validation                                          |
| Semi-automatic termination annotation (`decreases/invariant`) | ❌                     | ❌             | ❌             | ❌ (no annotation syntax; explicit measures are written in type positions) |

### Termination Checking Mechanism (Unified with RFC-027)

Compile-time evaluation of value-dependent types must **guarantee termination**; otherwise the type
system could enter an infinite loop. Termination checking is performed by RFC-027's compile-time
proof pipeline with **automatic processing preferred**—the compiler first explores measures
automatically, allowing recursive functions and loops that can be proven to terminate; if
exploration fails and no explicit measure is provided, a compile error is reported (RFC-027 §6.9
defines the explicit measure fallback in type positions). **No annotation syntax escape hatch is
provided**: RFC-022's `//! decreases` and `/*! invariant !*/` directives were deprecated along with
RFC-022, and the rule is that the type annotation itself serves as the measure.

> **Trigger criterion (RFC-027 §7)**: Termination obligations are triggered by **refined
> types**—refining a type places it in verification mode. Ordinary types that are not refined do not
> enter verification mode and generate no termination obligation.

#### Termination Checking for Recursive Functions

For recursive functions with refined signatures, the compiler checks whether recursive-call
arguments strictly decrease on every recursive path (RFC-027 §6.7). No specification comments are
required:

```yaoxiang
# Recursion with a refined signature: no //! requires/ensures/decreases; the compiler automatically explores the decrease
factorial: (n: NonNegative(n)) -> Int = {
    if n <= 1 { return 1 }
    return n * factorial(n - 1)  # Compiler explores: n-1 < n → decrease → termination
}
```

| Scenario                                                                                       | Behavior                               |
| ---------------------------------------------------------------------------------------------- | -------------------------------------- |
| The compiler can explore a decrease (such as `n-1`)                                            | Pass                                   |
| Exploration fails, but the type position provides a measure (§6.9)                             | Pass if the SMT solver proves it       |
| Exploration fails and there is no explicit measure, or the SMT solver proves the measure false | Compile error                          |
| The signature has no refinement and does not enter verification mode                           | No termination obligation is generated |

#### Termination Checking for Loops

Loops do not require `: Invariant(...)` or `: decreases(...)` annotations. A refined type annotation
on a variable (such as `UpTo(n)`) simultaneously provides the loop invariant and measure boundary.
The compiler tries four measure-exploration strategies in priority order and stops when it finds one
(RFC-027 §6.1–6.5):

1. **Automatic synthesis of a linear ranking function**—extract variable bounds from type
   annotations, enumerate linear combinations, and use the SMT solver to verify that m ≥ 0 and that
   m' < m on every path
2. **Predicate violation counting** (experimental)—extract `violation_count` from a target type
   definition (such as `Sorted`), covering adjacent swaps/moves
3. **Bounded increment/decrement patterns**—`v += const` → measure `upper - v` (a degenerate form of
   strategy 1 and the fastest path)
4. **Multiplicative scaling measure templates**—`v *= const` (const > 1) → measure
   `ceil(log_const(upper / v))`

```yaoxiang
sum: (arr: Array(Int, n)) -> Int = {
    mut i: UpTo(arr.len) = 0   # Type annotation gives upper bound arr.len and lower bound 0 → enters verification mode
    while i < arr.len {
        # Compiler automatically explores: measure arr.len - i, strictly decreases by 1 on each iteration → termination proven
        s += arr[i]; i += 1
    }
    return s
}
```

When exploration fails, a loop binding can be given an explicit measure in its type position
(RFC-027 §6.9):

```yaoxiang
loop: (n: Int) -> Int = {
    mut i = 0
    // The loop body is a `{}` block, whose value is given by the tail expression (spec §2.9): after the assignment statement at the end of the body, `i` must also be written;
    // otherwise the block value is `Void`, and returning `Void` from `-> Int` is invalid.
    acc: Terminates(n - i) = while i < n { i = i + 1; i }
    return acc
}
```

#### Termination-Checking Workflow

```
┌─────────────────────────────────────────────────────────────┐
│  类型检查阶段                                                │
│  遇到带精化类型的位置（参数精化、返回精化、变量精化）      │
└─────────────────────────┬───────────────────────────────────┘
                          ▼
┌─────────────────────────────────────────────────────────────┐
│  1. 终止检查（RFC-027 证明管道，全自动优先）                 │
│     - 递归函数：检查参数在每条递归路径上严格递减             │
│     - 循环：四种度量探索策略（线性秩/违反计数/有界模式/      │
│       乘法缩放），SMT 验证递减                                │
│     - 探索不出 → 可由程序员在类型位给出测度（Terminates）   │
│     - 无测度 / 测度被 SMT 判伪 → 编译错误（硬边界）          │
└─────────────────────────┬───────────────────────────────────┘
                          ▼
┌─────────────────────────────────────────────────────────────┐
│  2. 编译期求值（由内置解释器执行）                           │
│     - 纯函数：直接求值                                       │
│     - 副作用：编译错误（类型位置必须无副作用）                │
└─────────────────────────┬───────────────────────────────────┘
                          ▼
┌─────────────────────────────────────────────────────────────┐
│  3. 结果嵌入类型                                            │
│     - Array(Int, factorial(5)) → Array(Int, 120)             │
│     - Matrix(Float, 3, 3) → 具体类型                        │
└─────────────────────────────────────────────────────────────┘
```

#### Advantages

- **Safety**: Ensures that compile-time evaluation necessarily terminates, preventing the type
  system from entering an infinite loop
- **Unification**: Termination checking and correctness verification (VC generation) share the same
  compile-time proof pipeline (RFC-027), with no separate specification syntax
- **Automatic processing preferred**: The compiler automatically explores measures from type
  annotations and passes the proof whenever possible; if exploration fails, a measure can be
  provided in a type position (`Terminates`), which is still determined by the SMT solver—no
  manually written `decreases` syntax is required

## Motivation

### Why Do We Need a Strong Generic System?

Generics in current mainstream languages have limitations:

| Language     | Generic capabilities      | Problem                                                                                           |
| ------------ | ------------------------- | ------------------------------------------------------------------------------------------------- |
| Java         | Bounded types             | Compile-time monomorphization without generic specialization                                      |
| C#           | Generic constraints       | Runtime type checking with performance overhead                                                   |
| Rust         | Generics + Trait          | The Trait system is complex and has a steep learning curve                                        |
| C++          | Templates                 | Template specialization is complex and produces poor compile errors                               |
| **YaoXiang** | **Value-dependent types** | **Types can depend on values, with compile-time dimension validation and termination guarantees** |

### The Core Tension

1. **Performance vs flexibility**: Runtime flexibility vs compile-time optimization
2. **Complexity vs simplicity**: A powerful type system vs ease of use
3. **Macros vs generics**: Macro code generation vs generic type safety
4. **Value dependency vs type safety**: Traditional generics cannot validate dimensions at compile
   time

### Core Advantages of Value-Dependent Types

YaoXiang's **value-dependent types** are the core advantage over traditional generics:

| Advantage                   | Description                                                                                                              |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| **Types depend on values**  | `Array: (T: Type, N: Int) -> Type` lets a type depend on a concrete value                                                |
| **Compile-time evaluation** | Function calls in type positions are evaluated at compile time, and the result is embedded directly in the type          |
| **Dimension validation**    | `Matrix(Float, 3, 3)` validates matrix dimensions at compile time                                                        |
| **Type-level computation**  | Conditional types such as `If` and `Match` support type-level computation                                                |
| **Termination guarantee**   | Compile-time termination checking through automatic measure synthesis guarantees that compile-time evaluation terminates |

```yaoxiang
# Compile-time validation that C++/Rust cannot perform
matrix: Matrix(Float, factorial(3), factorial(2)) = ...
# Compile-time computation: factorial(3) = 6, factorial(2) = 2
# The type is Matrix(Float, 6, 2)

# Dimension mismatches are caught at compile time
identity: Matrix(Float, 3, 3) = ...
# multiply(matrix_2x3, identity_3x3)  # Compile error: 2 != 3
```

### Value of the Generic System

```yaoxiang
# Example: unified API design
# map operation for different container types

# Traditional approach: implement each type separately
map_int_array: (array: Vec(Int), f: Fn(Int) -> Int) -> Vec(Int) = ...
map_string_array: (array: Vec(String), f: Fn(String) -> String) -> Vec(String) = ...
map_int_list: (list: List(Int), f: Fn(Int) -> Int) -> List(Int) = ...
map_string_list: (list: List(String), f: Fn(String) -> String) -> List(String) = ...

# Generic approach: one generic function covers all types
map: (T: Type, R: Type)(container: Container(T), f: Fn(T) -> R) -> Container(R) = {
    for item in container {
        result.push(f(item))
    }
    result
}
```

## Design Goals

### Core Goals

1. **Zero-cost abstraction** - Generic calls are equivalent to calls with concrete types
2. **Dead code elimination** - Compile-time analysis instantiates only the generics that are used
3. **Macro replacement** - Generics replace 90% of macro use cases
4. **Type safety** - Compile-time checking with no runtime type overhead
5. **IDE-friendly** - Smart suggestions and clear error messages
6. **Value-dependent types** - Types can depend on values, supporting compile-time dimension
   validation
7. **Safe compile-time evaluation** - RFC-027's automatic measure synthesis guarantees that
   compile-time evaluation terminates

### Design Principles

- **Compile-time determinism**: Generic parameters are determined at compile time
- **Monomorphization first**: Generate concrete code to avoid virtual function calls
- **Constraint-driven**: Type constraints guide instantiation
- **Platform optimization**: Specialization supports platform-specific optimizations
- **Unified type universe**: Functions, type constructors, and value-dependent types are unified at
  the Type2 layer
- **Termination guarantee**: Function calls in type positions must prove termination

## Proposal

### 1. Basic Generics

#### 1.1 Generic Type Parameters

> **Key rule**: A generic type definition **must explicitly annotate `: Type`**, otherwise HM
> inference treats it as a function.
>
> | Form                              | Meaning                             |
> | --------------------------------- | ----------------------------------- |
> | `List: (T: Type) -> Type = {...}` | ✅ Type constructor                 |
> | `List = {...}`                    | ❌ HM infers a function, not a type |

```yaoxiang
# Generic type definition (must have : Type)
Option: (T: Type) -> Type = {
    some: (T) -> Self,
    none: () -> Self
}

Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Self,
    err: (E) -> Self
}

List: (T: Type) -> Type = {
    data: Vec(T),
    length: Int,
    push: (self: List(T), item: T) -> Void,   # self is only a conventional name, not a keyword
    get: (self: List(T), index: Int) -> Option(T),
}

# Generic function (no : Type; HM infers a function)
map: (T: Type, R: Type) -> ((opt: Option(T), f: Fn(T) -> R) -> Option(R)) = {
    return match opt {
        some => Option.some(f(some)),
        none => Option.none(),
    }
}

# Generic constraint (direct expression; return may be omitted on one line)
clone: (T: Clone)(value: T) -> T = value.clone()

# Multiple type parameters
combine: (T: Type, U: Type) -> ((a: T, b: U) -> (T, U)) = (a, b)
```

### Generic Function Call Syntax

#### 1.1 Unified Signature Syntax

```yaoxiang
# Generic functions use the unified (T: Type, R: Type) signature syntax
map: (T: Type, R: Type) -> ((list: List(T), f: (x: T) -> R) -> List(R)) = ...

# Multiple type parameters
combine: (T: Type, U: Type) -> ((a: T, b: U) -> (T, U)) = (a, b)
```

#### 1.2 Type Self-Description Mechanism

`Type` is a language-level special entity. The compiler naturally recognizes `Type` positions in
signatures and automatically infers and fills them from actual argument types.

```yaoxiang
# Compiler automatically infers generic parameters
numbers: List(Int) = List(Int)()
#         ^^^^^^^^   ^^^^^^^^
#         Type declaration construction call: Int fills T, () is value construction

# Function-call inference
numbers: List(Int) = List(Int)()
f: (x: Int) -> String = (x) => x.to_string()
strings: List(String) = map(numbers, f)
# Compiler infers: T=Int, R=String
```

#### 1.3 Monomorphization

```yaoxiang
# Source code
map: (T: Type, R: Type) -> ((list: List(T), f: (x: T) -> R) -> List(R)) = {
    result: List(R) = List(R)()
    for x in list {
        result.push(f(x))
    }
    return result
}

# Use site
int_list: List(Int) = List(Int)()
doubled: List(Int) = map(int_list, (x: Int) => x * 2)  # Instantiates map[Int, Int]

string_list: List(String) = List(String)()
uppercased: List(String) = map(string_list, (s: String) => s.to_uppercase())  # Instantiates map[String, String]

# After compilation (equivalent code)
map_Int_Int: (list: List(Int), f: (Int) -> Int) -> List(Int) = {
    result: List(Int) = List(Int)()
    for x in list {
        result.push(f(x))
    }
    return result
}

map_String_String: (list: List(String), f: (String) -> String) -> List(String) = {
    result: List(String) = List(String)
    for s in list {
        result.push(f(s))
    }
    return result
}
```

#### 1.4 Explicit Filling (When Inference Fails)

````yaoxiang
# Omit Type parameters when inference is possible
numbers: List(Int) = List(Int)()
strings: List(String) = map(numbers, (x: Int) => x.to_string())

# Explicit filling is required when inference fails
# map(numbers, (x) => x)  # ❌ Error: Cannot infer R

### 2. 类型约束系统

#### 2.1 单一约束

```yaoxiang
# Basic trait definition (interface type)
Clone: Type = {
    clone: (Self) -> Self,
}

Display: Type = {
    fmt: (Self, Formatter) -> Result,
}

Debug: Type = {
    fmt: (Self, Formatter) -> Result,
}

# Using constraints: declare type constraints directly in the signature
clone: (T: Clone) -> (value: T) -> T = value.clone()

debug_print: (T: Debug)(value: T) -> Void = {
    formatter = Formatter.new()
    value.fmt(formatter)
    print(formatter.to_string())
}
````

#### 2.2 Multiple Constraints

```yaoxiang
# Multiple constraint syntax
combine: (T: Clone + Add)(a: T, b: T) -> T = {
    a.clone() + b
}

# Sorting a generic container
sort: (T: Clone + PartialOrd)(list: List(T)) -> List(T) = {
    # Implement the sorting algorithm
    result: List(T) = list.clone()
    quicksort(&mut result)
    return result
}

# Function type constraint
map: (T: Type, R: FnMut(T))(array: Vec(T), f: R) -> Vec(R) = {
    result: Vec(R) = Vec()
    for item in array {
        result.push(f(item))
    }
    return result
}

# Usage
doubled: Vec(Int) = map(Vec(1, 2, 3), (x: Int) => x * 2)  # Compiler inference
```

> **Constraint name sources (note dated 2026-09-22)**: Operator constraints such as `Add` /
> `Subtract` / `Multiply` / `Divide` / `Modulo` are defined and implemented by
> [RFC-011b: Operator Overloading and Interface-Driven Operators](011b-operator-overloading.md)—
> `T: Add` ≜ instantiation of a registered `Add(T, T, T)` interface (three type parameters, with
> result type `O` explicit). `Zero` / `One` / `PartialOrd` / `Fn` / `FnMut` currently **have no
> definition source** and are dangling constraint names awaiting implementation in separate RFCs.
> Until then, examples involving these names are conceptual only.

#### 2.3 Function Type Constraints

```yaoxiang
# Higher-order function constraints
call_twice: (T: Type, F: Fn() -> T)(f: F) -> (T, T) = (f(), f())

call_with_arg: (T: Type, U: Type, F: Fn(T) -> U)(arg: T, f: F) -> U = f(arg)

compose: (A: Type, B: Type, C: Type, F: Fn(A) -> B, G: Fn(B) -> C)(a: A, f: F, g: G) -> C = g(f(a))

# Usage example
result: Int = call_with_arg(42, (x: Int) => x * 2)  # result = 84
composed: String = compose(
    "hello",
    (s: String) => s.to_uppercase(),
    (s: String) => s + " WORLD"
)  # composed = "HELLO WORLD"
```

#### 2.4 Type-Contract-Driven Ownership and Resource Operations

Move, ValueCopy, Dup, Clone, and Drop describe the use, copying, and release of values. They are
determined by type contracts, not by concrete type names or internal representations.

| Contract      | Trigger                                                                                        | Semantics                                                                                                   |
| ------------- | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Move**      | Default for assignments, argument passing, and returns                                         | Transfers the value's representation and destructor responsibility; the source binding enters a moved state |
| **ValueCopy** | Automatically performed for primitive values during assignments, argument passing, and returns | Creates an independent copy of the value without invoking Dup                                               |
| **Dup**       | Automatically performed according to the type contract                                         | Copies a handle or token and performs the resource-management steps declared by the contract                |
| **Clone**     | Explicitly invokes `value.clone()`                                                             | Creates an independent copy according to the Clone implementation                                           |
| **Drop**      | Automatically performed when an owned value leaves its lifetime                                | Settles resources according to the type contract; aggregate values recursively settle their fields          |

`&T` copies a read-only token through Dup, while `&mut T` remains linearly exclusive. Dup and Clone
are orthogonal: the former governs copying and resource steps at use sites, while the latter is an
explicit data-copy operation. Dup does not imply that data is writable, and Clone does not
automatically give a Move type Dup.

```yaoxiang
# ValueCopy: the two values are completely independent
x: Int = 42
y = x
print(x)

# Dup: copy a read-only borrow token; the source remains frozen
view: &Point = &point
view2 = view
print(view.x)

# Clone: explicitly create an independent copy
backup = big_struct.clone()
```

##### General Lowering

The compiler performs the same general lowering during assignments, argument passing, returns,
branches and Phi merges, scope exits, closure environments, and task environments: it selects Move,
ValueCopy, or Dup according to the type contract and generates Drop at the corresponding lifecycle
endpoint.

The compiler's general Dup/Drop lowering **does not select semantics based on `Shared`, `Rc`, `Arc`,
or the names of concrete shared-library types**, nor does it treat internal reference counts, atomic
counts, or particular heap layouts as evidence of Dup. String, Bytes, containers, and
standard-library shared handles obtain copying and release semantics through public type contracts.
Library implementations may choose local counting, atomic counting, regions, or other resource
strategies, but these implementation details do not change lowering rules at call sites.

Every value that owns resources executes Drop exactly once according to its own type. Normal scope
exit, `return`, `?`, branch merging, closure-environment destruction, and TaskScope close all use
the same general settlement path.

The standard library names its shared types `std.ownership.LocalShared(T)`,
`std.ownership.AtomicShared(T)`, and `std.ownership.Weak(S)`. These names identify library types;
they do not constitute special cases for Dup/Drop in the compiler. Type usage, resources, and
cross-task capabilities are still determined by public contracts.

The VM implementation of `LocalShared(T)` uses a genuine non-atomic `Rc`, not `Arc` as its
underlying representation. This representation belongs to the library's VM implementation contract
and does not change general Dup/Drop lowering or cross-task capability checks.

##### Aggregate Derivation and Generic Constraints

Usage semantics are derived recursively by field for structs and tuples:

1. If every field is ValueCopy or Dup, the aggregate type derives Dup;
2. If any field is a Move or linear type, the aggregate type uses Move;
3. Named field types participate in the decision after expansion; cyclic definitions are
   conservatively treated as Move;
4. Enums undergo the same recursive decision over the fields of all their variants;
5. Closures and task environments undergo the same recursive decision over captured fields, without
   presuming that the entire environment is copyable;
6. Raw pointers such as `*T` carry only unsafe address semantics and do not automatically acquire
   ownership capabilities because their machine representation is copyable.

Generic aggregates express the capabilities required for derivation as type-parameter constraints
and recheck them against actual fields during instantiation. Function signatures may directly
declare `T: Dup`, `T: Clone`, or multiple constraints:

```yaoxiang
duplicate: (T: Dup)(value: T) -> (T, T) = (value, value)
clone_value: (T: Clone)(value: T) -> T = value.clone()
```

Standard-library containers provide their own copying and release semantics through public type
contracts. The derivation process does not inspect whether field types have an internal RC and does
not change its result because a type name matches a word list.

##### Cross-Module Signatures

An exported type signature carries Move, ValueCopy, Dup, Clone, and Drop capabilities, the parameter
constraints involved in aggregate derivation, Dup/Drop resource contracts, and TaskSafe. Function
and method signatures additionally carry borrow origins, field-access paths, and task-scope
constraints. The concrete liveness algorithm is specified in
[RFC-009a](009a-borrow-proof-pipeline.md).

Cross-module calls depend only on exported signatures to generate copying, release, capture, and
proof obligations; they do not inspect library implementation bodies. The compiler checks
implementations against exported contracts. If a derived result or contract changes, callers are
checked again against the new signature.

##### Cross-Task Capability TaskSafe

The cross-task capability is named `TaskSafe`. TaskSafe is an ordinary type constraint; it does not
copy `Send`/`Sync`, nor does it replace them with synonymous aliases.

- Structs, tuples, enums, closure environments, and task-capture environments derive TaskSafe
  recursively from their fields;
- Generic types express parameter constraints as `T: TaskSafe` and propagate them through exported
  signatures;
- Library types provide this capability through public implementations, and the compiler checks
  implementations against signatures;
- Move, ValueCopy, and Dup captures are checked separately against task-boundary requirements; Dup
  itself does not imply cross-task capability;
- Scope borrows through `&T` and `&mut T` must also satisfy the owner-liveness, path-exclusion, and
  TaskScope close constraints in [RFC-009a](009a-borrow-proof-pipeline.md).

When TaskSafe derivation lacks facts or evidence, it returns `Unproven`, and the compiler reports a
positional diagnostic at the task boundary. The compiler does not automatically convert values into
a shared type, select lowering based on `Rc`/`Arc` names, or use automatic serialization to bypass
proof.

##### Copy Costs, Effects, Failures, and Termination

Dup and Drop may be implemented by ordinary YaoXiang functions, including user-defined functions, or
by native implementations. Both share the same type contract, and no separate pure-function checker
is introduced. Signatures, effects, failures, and termination reuse ordinary function contracts and
RFC-027's existing proof entry points. When these facts are missing, the result is `Unproven`, and
execution is not silently permitted.

The public contracts for Dup and Drop must specify:

- Time, allocation, atomic-operation, and synchronization costs;
- Observable resource-management steps and effects;
- Failure modes and resource-settlement requirements on failure;
- Termination constraints.

Implicit Dup performs only the copying and resource-management steps declared by its contract;
effects must not be hidden outside the ordinary function contract. Partially completed resource
steps must not escape settlement, and callers can consult the copy costs and handle the public
failure semantics accordingly.

Failure semantics are exposed at the operation level:

- **Implicit Dup**: Does not return `Result` and does not invent an implicit error-return channel;
- **Safe construction**: OOM is a fatal error;
- **Weak**: Upgrade failure returns `None`;
- **Tasks**: Task creation or submission failure is represented by `SpawnError`.

### 3. Associated Types

#### 3.1 Associated Type Definitions

```yaoxiang
# Iterator trait (uses the (Item: Type) -> Type syntax)
Iterator: (Item: Type) -> Type = {
    next: (Self) -> Option(Item),
    has_next: (Self) -> Bool,
    collect: (T: Type)(Self) -> List(T),
}

# Usage
collect_all: (T: Type, I: Iterator(T))(iter: I) -> List(T) = {
    result: List(T) = List(T)
    while iter.has_next() {
        if let Some(item) = iter.next() {
            result.push(item)
        }
    }
    return result
}

# Vec's Iterator implementation
# Method-call syntax sugar: Vec.Item, Vec.next, Vec.has_next
# The iteration position is carried by the wrapper record (Vec itself is a primitive buffer with no index field)
VecIter: (T: Type) -> Type = {
    data: &Vec(T),
    index: Int,
}

VecIter.has_next: (T: Type)(self: &VecIter(T)) -> Bool = {
    return self.index < self.data.length
}

VecIter.next: (T: Type)(self: &mut VecIter(T)) -> Option(T) = {
    if self.index < self.data.length {
        item = self.data[self.index]
        self.index = self.index + 1
        return Option.some(item)
    } else {
        return Option.none()
    }
}

VecIter.Item: (T: Type)(arr: &VecIter(T)) -> T = {
    return arr.data[arr.index]
}
```

#### 3.2 Generic Associated Types (GATs)

```yaoxiang
# More complex associated types
Producer: (Item: Type) -> Type = {
    Item: T,
    produce: (Self) -> Option(Item),
}

# Associated types can be generic
Container: (Item: Type) -> Type = {
    Item: T,
    IteratorType: Iterator(Item),  # The associated type is also generic
    iter: (Self) -> IteratorType,
}

# Usage
process_container: (T: Type, C: Container(T))(container: C) -> List(T) = {
    container.iter().collect()
}
```

### 4. Compile-Time Generics

#### 4.1 Compile-Time Value Parameters

**Core design**: `Type` in a generic signature marks a type parameter. Whether a parameter annotated
with a concrete type (`Int`/`Bool`/`Float` etc.) participates in compile-time evaluation depends on
whether its value is referenced in a type position, making it value-dependent. No `const` keyword is
required.

The decision is driven by **locally readable strength declarations within the signature**: when the
author references a value parameter in a type position—`(k: N)`, `Array(T, N)`, or
`Assert(N > 0)`—that reference is a strength declaration; its **quantity is the mechanical
reading**. This is not implicit: when the author writes `n: N`, the appearance of the value name in
a type position is itself a declaration, equivalent to writing `b: Positive(b)` (RFC-027 §3.1).

Each binding infers a quantity `q ∈ {0, 1, ω}`:

- **q = 0 (zero quantity)**: The value is computed at compile time and erased at runtime, occupying
  no slot. A parameter referenced in a type position ⇒ q=0.
- **q = 1 (linear)**: Move—assignment or argument passing transfers ownership (RFC-009).
- **q = ω (free)**: ValueCopy or Dup—the binding may be used freely (RFC-009).

q continues to describe the number of uses and erasure reading of the binding, while Dup/Drop
describe runtime resource steps. The compile-time evaluation, runtime erasure, and slot rules for
q=0 remain unchanged; q=ω does not imply internal RC, data sharing, or TaskSafe, and q=1 does not
replace the Drop contract. Use analysis and resource lowering retain separate facts and converge
during type checking and code generation.

**Slot allocation uses q as its only input**. The call-site argument sequence and the
implementation-header binding sequence therefore become two **derived views** of the same function,
rather than two independent ledgers:

- **Call-site argument view** = formal parameters − type parameters (in declaration order). A q=0
  parameter still occupies one argument slot: `factorial(k - 1)` places the compile-time value in
  N's position, and the argument slot records how many values the author supplied in declaration
  order.
- **Implementation-header binding view** = formal parameters − type parameters − q=0 parameters (in
  declaration order). The implementation header binds only names for which runtime values exist:
  `= (k) => k` is valid, while `= (N, k) => k` reports E1112.

E1011 and E1112 are both counted according to the **implementation-header binding view**.

**Determining type-position references** traverses every `Type` subtree in a declaration: parameter
annotations, return types, type-body fields, the types of inner `Fn` expressions, `Assert`
predicates, and type-constructor argument positions. Namespace resolution determines whether the
reference target is a declared type or type parameter, in which case it is unrelated to the formal
parameter, or cannot be resolved despite a same-named candidate in the signature, in which case it
constitutes a strength declaration. Self-reference is handled through a monotonic fixed point, where
the set only grows and requires at most |candidates| rounds.

**Call-side obligations are checked according to declaration strength**: the validity of `f(y)`
depends on whether argument y carries **compile-time evidence** (a literal, value environment,
single-value pinning, Γ equality—see RFC-027 §12), not on a global analysis of f's declaration. When
evidence is absent, the diagnostic is reported at the call site and points to the q=0 slot visible
in f's type. Classical types with no strength declaration do not enter the proof pipeline or undergo
quantity inference, so costs scale with declaration strength.

| Form                                                       | Decision                               | Reason                                                                          |
| ---------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------- |
| `add: (a: Int, b: Int) -> Int = a + b`                     | a/b are runtime value parameters       | They appear only in value positions and do not participate in type construction |
| `Array: (T: Type, N: Int) -> Type = { data: Array(T, N) }` | N is a compile-time value parameter    | N appears in the type-constructor argument position `Array(T, N)`               |
| `factorial: (N: Int) -> (k: N) -> Int`                     | N is a compile-time value parameter    | N serves as the type of inner parameter `k`                                     |
| `Foo: (T: Type, N: Int) -> Type = { x: T }`                | N is an ordinary parameter (see below) | N is not referenced in the type body, has no strength declaration, and is q=1/ω |

> **The essence of value dependency**: A compile-time value parameter is a value-dependent type—the
> value need only be determined at compile time when it is used to **construct a type**. Its form
> (`: Int`) determines candidate eligibility, while its use in a type position determines whether it
> is a compile-time value parameter. This uses the same criterion as “function calls in type
> positions are evaluated at compile time” in “Compile-Time Determinism Guarantees” above.

```yaoxiang
# ════════════════════════════════════════════════════════
# Compile-time value parameter: N is referenced in a type position (Measure length slot)
# ════════════════════════════════════════════════════════
Measure: (T: Type, N: Int) -> Type = {
    data: Array(T, N),  # N appears in a type-constructor argument position → compile-time value parameter
    length: N,
}

# Usage: factorial(5) is evaluated in a type position (compile time), and the result 120 is embedded in the type
m: Measure(Int, factorial(5))  # Measure(Int, 120)

# ════════════════════════════════════════════════════════
# Value dependency: N serves as the type of inner parameter k
# ════════════════════════════════════════════════════════
# N is a compile-time value parameter (it appears in the type position (k: N), q=0);
# k is a runtime value parameter whose type is the literal type N (single-value type).
# Single-value pinning: k: N and N is a compile-time value ⇒ k's value is pinned by its single-value type and is known at compile time,
# so k - 1 carries compile-time evidence and can fill N's position in the recursive call.
factorial: (N: Int) -> (k: N) -> Int = {
    return match k {
        0 => 1,
        _ => k * factorial(k - 1)(k - 1)
    }
}
```

> **Handling candidates that do not qualify**: A candidate annotated with a concrete type but not
> referenced in a type position, such as N in `Foo` above, is an **ordinary parameter without a
> strength declaration** and is handled normally as q=1/ω: the function-level path occupies a
> runtime value slot; a type-constructor-path candidate with no type-body reference has no
> compile-time semantics, and the declaration side reports “type constructor parameter is not
> referenced in the type body,” suggesting that a reference be added or that the declaration be
> changed to an ordinary function. There is no longer a separate code path for candidates that do
> not qualify.

#### 4.2 Compile-Time Computation

```yaoxiang
# ════════════════════════════════════════════════════════
# Compile-time computation example
# ════════════════════════════════════════════════════════

# The compiler evaluates calls to functions with literal types at compile time
SIZE: Int = factorial(5)  # 120 at compile time

# Matrix type usage
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows),
}

# Compile-time dimension validation
identity_matrix: (T: Add + Zero + One, N: Int)(size: N) -> Matrix(T, N, N) = {
    matrix: Matrix(T, N, N) = Matrix(T, N, N)()
    for i in 0..size {
        for j in 0..size {
            if i == j {
                matrix.data[i][j] = One::one()
            } else {
                matrix.data[i][j] = Zero::zero()
            }
        }
    }
    matrix
}

# Usage: compile-time computation generates Matrix(Float, 3, 3)
identity_3x3: Matrix(Float, 3, 3) = identity_matrix(Float, 3)(3)
```

### Never and Void: ⊥ and ⊤ of the Type System

In the Curry-Howard correspondence, YaoXiang's type system provides both ⊥ (false/empty type) and ⊤
(true/Unit), represented by the built-in type names `Never` and `Void`:

**Never (⊥)** — three non-negotiable core properties:

1. **Zero constructor**: No literal or expression can produce a value of type `Never`. This is a
   meta-level property and must be built in.
2. **Explosion principle**: `Never <: T` holds for every type `T`. A `Never` value can be used as
   any type—this is why code after `assert(false)` still passes type checking, even though it is
   never executed.
3. **Divergence marker**: `f: (...) -> Never` indicates that `f` guarantees it will not return. The
   compiler uses this for dead code analysis.

`Never` is a built-in type name, not a keyword, and is transparent to the parser. Empty-sum and
type-literal syntax is not exposed.

**Void (⊤, or Unit)** — has exactly one inhabitant (the default void value) and represents the truth
proposition “always true.” `Void` is the unit of the zero-field product type, while `Never` is the
unit of the zero-variant sum type; the two are dual. `x: Void = <default>` is legal, while
`x: Never = ...` has no right-hand side to write.

#### 4.3 Compile-Time Validation (Standard Library Implementation)

```yaoxiang
# ════════════════════════════════════════════════════════
# Standard library implementation: uses conditional types
# ════════════════════════════════════════════════════════

# Standard library definitions
# IsTrue: bridge from the value universe to the type universe—maps a Bool truth value to a type
IsTrue: (b: Bool) -> Type = match b {
    true => Void,      # ⊤, has a value, and execution continues
    false => Never,    # ⊥, has no value, and diverges
}

# Assert: compile-time refinement type primitive—the type-level expression of a Bool proposition
Assert: (cond: Bool) -> Type = IsTrue(cond)
#
# cond is true  → Assert(true)  = Void    (always true, erased)
# cond is false → Assert(false) = Never   (always false, compile error/divergence)
# cond cannot be determined → the proof pipeline chooses according to the dispatch mode:
#                  CompileTime → Unknown, requires prove
#                  Runtime     → insert a check and inject a Γ assumption

# Usage 1: use as a constraint in a type definition
Bounded: (T: Type, N: Int) -> Type = {
    data: Array(T, N),
    # Compile-time check: N must be greater than 0 (Assert is in a type position)
    length: Assert(N > 0),
}

# Usage 2: use in an expression
IntArray: (N: Int) -> Type = Array(Int, N)
# Validation: the size of IntArray(10) equals sizeof(Int) * 10
Assert(size_of(IntArray(10)) == sizeof(Int) * 10)
```

#### 4.4 Compile-Time Generic Specialization

```yaoxiang
# Small-array optimization: use function overloading to implement compile-time generic specialization

# Generic implementation
sum: (T: Type, N: Int) -> ((arr: Array(T, N)) -> T) = {
    result = Zero::zero()
    for item in arr.data {
        result = result + item
    }
    return result
}

# N=1 specialization
sum: (T: Type) -> ((arr: Array(T, 1)) -> T) = arr.data[0]

# N=2 specialization
sum: (T: Type) -> ((arr: Array(T, 2)) -> T) = arr.data[0] + arr.data[1]

# Small-array loop unrolling (N <= 4)
sum: (T: Type, N: Int) -> ((arr: Array(T, N)) -> T) = {
    # Compiler optimization: unroll the loop
    return arr.data[0] + arr.data[1] + arr.data[2] + arr.data[3]
}
```

### 5. Conditional Types

> **Curry-Howard correspondence**: From the Curry-Howard perspective, conditional types are **case
> analysis** in logic. The `Bool` type corresponds to a proposition with two possible values
> (True/False), and `If` selects a different result according to the proposition's truth value—this
> is case disjunction in logic. `match C { True => T, False => E }` actually expresses: “if the
> proposition C is known to be True, the conclusion is T; if C is False, the conclusion is E.”

#### 5.1 If Conditional Types

```yaoxiang
# Type-level If
If: (C: Bool, T: Type, E: Type) -> Type = match C {
    True => T,
    False => E,
}

# Example: compile-time branch
NonEmpty: (T: Type) -> Type = If(T != Void, T, Never)

Optional: (T: Type) -> Type = If(T != Void, T, Void)

# Compile-time validation (unified with the Assert definition in §4.3)
# Assert: (cond: Bool) -> Type = IsTrue(cond)

# Usage
# Type computation: If(True, Int, String) => Int
# Type computation: If(False, Int, String) => String
```

#### 5.2 Type Families

> **Curry-Howard correspondence**: Type families are the most direct expression of “propositions as
> types.” `Add: (A: Type, B: Type) -> Type` is not “writing an addition function at the type level”;
> it is **constructing a proposition about natural-number addition**. `(Zero, B) => B` means “the
> proposition Add(Zero, B) is equivalent to B,” and `(Succ(A'), B) => Succ(Add(A', B))` means “if
> Add(A', B) holds, then Add(Succ(A'), B) also holds.” This is precisely the definition of addition
> in Peano arithmetic. The type checker verifies that this match expression type-checks, which is
> equivalent to verifying the logical consistency of the definition.

```yaoxiang
# Compile-time type conversion
AsString: (T: Type) -> Type = match T {
    Int => String,
    Float => String,
    Bool => String,
    _ => String,  # Default
}

# Type-level computation
Length: (T: Type) -> Type = match T.length {
    0 => Zero,
    1 => Succ(Zero),
    2 => Succ(Succ(Zero)),
    _ => TooLong,
}

# Type-level addition (Curry-Howard: case analysis + recursive call; termination checking is required for a complete induction)
Add: (A: Type, B: Type) -> Type = match (A, B) {
    (Zero, B) => B,
    (Succ(A'), B) => Succ(Add(A', B)),
}

# Example: compile-time computation of 2 + 3
Two: Type = Succ(Succ(Zero))
Three: Type = Succ(Succ(Succ(Zero)))
Five: Type = Add[Two, Three]  # Succ(Succ(Succ(Succ(Succ(Zero)))))
```

### 6. Function-Overload Specialization

#### 6.1 Basic Specialization

```yaoxiang
# Basic specialization: use function overloading (the compiler selects automatically)
sum: (arr: Vec(Int)) -> Int = {
    # Compiled into more efficient code
    return native_sum_int(arr.data, arr.length)
}

sum: (arr: Vec(Float)) -> Float = {
    # Use SIMD instructions
    return simd_sum_float(arr.data, arr.length)
}

# Generic implementation
sum: (T: Type) -> ((arr: Vec(T)) -> T) = {
    result = Zero::zero()
    for item in arr {
        result = result + item
    }
    return result
}
```

#### 6.2 Conditional Specialization

```yaoxiang
# Specialization approach fully conforming to RFC-010 syntax: function overloading

# Concrete type specialization
sum: (arr: Vec(Int)) -> Int = {
    return native_sum_int(arr.data, arr.length)
}

sum: (arr: Vec(Float)) -> Float = {
    return simd_sum_float(arr.data, arr.length)
}

# Generic implementation (the compiler automatically selects the optimal version)
sum: (T: Type) -> ((arr: Vec(T)) -> T) = {
    result = Zero::zero()
    for item in arr {
        result = result + item
    }
    return result
}

# Usage is fully transparent
int_arr = Vec(Int)(1, 2, 3)
float_arr = Vec(Float)(1.0, 2.0, 3.0)

# The compiler automatically selects the optimal specialization
sum(int_arr)     # Selects sum: (Vec(Int)) -> Int
sum(float_arr)    # Selects sum: (Vec(Float)) -> Float
```

#### 6.3 Perfect Integration of Function Overloading and Inlining

**Key feature**: Function overloading naturally integrates with inlining optimization to achieve
zero-cost abstraction.

```yaoxiang
# ======== Source code ========
sum: (arr: Vec(Int)) -> Int = {
    return native_sum_int(arr.data, arr.length)
}

sum: (arr: Vec(Float)) -> Float = {
    return simd_sum_float(arr.data, arr.length)
}

sum: (T: Type) -> ((arr: Vec(T)) -> T) = {
    result = Zero::zero()
    for item in arr {
        result = result + item
    }
    return result
}

# Usage
int_arr = Vec(Int)(1, 2, 3, 4, 5)
result = sum(int_arr)

# ======== After compilation (equivalent code) ========
# The compiler automatically selects the optimal specialization and then inlines it
result = native_sum_int(int_arr.data, int_arr.length)

# Completely equivalent to hand-written optimized code, with no function-call overhead!
```

**Core advantages**:

1. **Intelligent compiler selection**

   ```yaoxiang
   sum(int_arr)      # Automatically selects sum: (Vec(Int)) -> Int
   sum(float_arr)    # Automatically selects sum: (Vec(Float)) -> Float
   sum(custom_arr)  # Automatically selects sum: (T: Type) -> ((arr: Vec(T)) -> T)
   ```

2. **Inlining optimization**
   - Small functions are automatically inlined at call sites
   - Zero function-call overhead
   - Completely equivalent to hand-written optimized code

3. **Type safety**
   - Compile-time type checking
   - Zero runtime overhead
   - No virtual function tables required

4. **Perfect fit with RFC-010**

   ```yaoxiang
   # Uses the unified syntax throughout
   name: type = value
   # No new keywords such as impl or where are needed
   ```

**Practical example**:

```yaoxiang
# Performance-sensitive numerical computation
fibonacci: (n: Int) -> Int = {
    if n <= 1 { return n }
    return fibonacci(n - 1) + fibonacci(n - 2)
}

fibonacci: (n: Float) -> Float = {
    # Uses Binet's formula
    phi = (1.0 + 5.0.sqrt()) / 2.0
    return (phi.pow(n) - (-phi).pow(-n)) / 5.0.sqrt()
}

# The compiler automatically selects and inlines
fibonacci(10)      # Selects the Int version and fully inlines it
fibonacci(10.5)    # Selects the Float version and uses Binet's formula
```

**What does this mean?**

- ✅ **Generic specialization** → naturally solved by function overloading
- ✅ **Performance optimization** → completed automatically through inlining
- ✅ **Code reuse** → one function name, multiple implementations
- ✅ **Zero-cost abstraction** → compile-time polymorphism with zero runtime overhead
- ✅ **No new keywords** → fully conforms to the unified RFC-010 syntax

````

### 7. 死代码消除机制

#### 7.1 实例化图分析

```rust
// Compiler internals: build a generic instantiation dependency graph
struct InstantiationGraph {
    // Node: generic instantiation
    nodes: HashMap<InstanceKey, InstanceNode>,

    // Edge: usage relationship
    edges: HashMap<InstanceKey, Vec<InstanceKey>>,
}

struct InstanceKey {
    generic: FunctionId,  // Generic function ID
    type_args: Vec<TypeId>,  // Type parameters
    const_args: Vec<ConstId>,  // Const parameters
}

// Algorithm: reachability analysis
fn eliminate_dead_instantiations(graph: &InstantiationGraph) {
    let mut reachable = HashSet::new();

    // Start from entry points (main, exported functions, etc.)
    let entry_points = find_entry_points();
    for entry in entry_points {
        dfs_visit(entry, &graph, &mut reachable);
    }

    // Unvisited instantiations are dead code
    for node in &graph.nodes {
        if !reachable.contains(node.key) {
            eliminate(node);
        }
    }
}
````

#### 7.2 Use-Point Analysis

```yaoxiang
# Source analysis
map: (T: Type, R: Type)(list: List(T), f: Fn(T) -> R) -> List(R) = ...

# Use point 1: instantiates map(Int, Int)
int_list = List(Int)()
int_list.push(1)
int_list.push(2)
int_list.push(3)
doubled = map(int_list, (x) => x * 2)  # Requires map[Int, Int]

# Use point 2: instantiates map(String, String)
string_list = List(String)()
string_list.push("a")
string_list.push("b")
string_list.push("c")
uppercased = map(string_list, (s) => s.to_uppercase())  # Requires map[String, String]

# Unused: map[Float, Float], etc.
# These generic instantiations will not be generated

# After compilation, only the used instances are included
map_Int_Int: (list: List(Int), f: Fn(Int) -> Int) -> List(Int) = ...
map_String_String: (list: List(String), f: Fn(String) -> String) -> List(String) = ...
```

#### 7.3 Compile-Time Generic DCE

```yaoxiang
# Compile-time analysis: compile-time generic usage
Array: (T: Type, N: Int) -> Type = {
    data: Array(T, N),
}

# Actual usage
arr_10_int = Array(Int, 10)(data=[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])  # Two layers: type parameters + construction arguments
arr_100_int = Array(Int, 100)()   # Empty construction, data assigned later

# After compilation, only used Sizes are generated
Array_Int_10: (Array(Int, 10)) = ...
Array_Int_100: (Array(Int, 100)) = ...

# Unused Sizes are not generated
# Array(Int, 50) will not be generated
```

#### 7.4 Cross-Module DCE

```yaoxiang
# Module A
# A.yx
pub map: (T: Type, R: Type)(list: List(T), f: Fn(T) -> R) -> List(R) = ...

# Module B
# B.yx
use A.{map}
int_list = List(Int)()
int_list.push(1)
int_list.push(2)
int_list.push(3)
doubled = map(int_list, (x) => x * 2)  # Instantiates map(Int, Int)

# Module C
# C.yx
use A.{map}
string_list = List(String)()
string_list.push("a")
string_list.push("b")
string_list.push("c")
uppercased = map(string_list, (s) => s.to_uppercase())  # Instantiates map(String, String)

# Compilation analysis:
# - Module B uses map[Int, Int]
# - Module C uses map[String, String]
# - The compiled binary contains only these two instances
```

#### 7.5 LLVM-Level DCE

```rust
// Compilation pipeline
fn optimize_ir(ir: &mut IR) {
    // 1. Monomorphization (YaoXiang compiler)
    ir.monomorphize();

    // 2. Inlining optimization
    ir.inline_small_functions();

    // 3. Constant propagation
    ir.constant_propagation();

    // 4. Generate LLVM IR
    let llvm_ir = ir.to_llvm();

    // 5. LLVM optimization passes
    llvm_ir.add_pass(Passes::DEAD_CODE_ELIMINATION);
    llvm_ir.add_pass(Passes::INLINE_FUNCTION);
    llvm_ir.add_pass(Passes::GLOBAL_DCE);
    llvm_ir.add_pass(Passes::MERGE_FUNC);

    // 6. Run optimizations
    llvm_ir.run_optimization_passes();
}
```

### 8. Macro Replacement Strategy

#### 8.1 Code-Generation Replacement

```yaoxiang
# ❌ Macro approach: code generation
macro_rules! impl_debug {
    ($($t:ty),*) => {
        $(impl Debug for $t {
            fn fmt(&self, f: &mut Formatter) -> Result {
                write!(f, "{:?}", self)
            }
        })*
    };
}

# ✅ Generic approach: automatic derivation
# Use function overloading to derive automatically
debug_fmt: (T: fields...) -> ((self: Point(T)) -> String) = {
    return "Point { x: " + self.x.to_string() + ", y: " + self.y.to_string() + " }"
}

# Usage
p = Point { x: 1, y: 2 }
p.debug_fmt(&formatter)  # Automatically generated call
```

#### 8.2 DSL Replacement

```yaoxiang
# ❌ Macro approach: HTML DSL
html! {
    <div class="container">
        <h1> { title } </h1>
        <ul>
            { for item in items {
                <li> { item } </li>
            }}
        </ul>
    </div>
}

# ✅ Generic approach: type-safe builder
Element: Type = {
    tag: String,
    attrs: HashMap(String, String),
    children: List(Element),
    text: Option(String),
}

create_element: (tag: String) -> Element = {
    return Element(tag, HashMap::new(), List::new(), None)
}

with_class: [E: Element](elem: E, class: String) -> E = {
    elem.attrs.insert("class", class)
    return elem
}

with_text: [E: Element](elem: E, text: String) -> E = {
    return E { text: Some(text), ..elem }
}

# Build the DOM
container = create_element("div")
    |> with_class("container")
    |> with_children(List::new())

title_elem = create_element("h1") |> with_text(title)
items_li = items.map((item) =>
    create_element("li") |> with_text(item)
)
root = container |> with_children(List::new() + [title_elem, ul_elem])
```

#### 8.3 Type-Level Programming Replacement

```yaoxiang
# ❌ Macro approach: type-level computation
macro_rules! add_types {
    ($a:ty, $b:ty) => {
        ($a, $b)
    };
}

# ✅ Generic approach: conditional types
Add: (A: Type, B: Type) -> Type = match (A, B) {
    (Int, Int) => Int,
    (Float, Float) => Float,
    (Int, Float) => Float,
    (Float, Int) => Float,
    _ => TypeError,
}

# Compile-time validation
AssertAddable: (A: Type, B: Type) -> Type = If(Add(A, B) != TypeError, (A, B), compile_error("Cannot add"))

# Usage
result_type = Add[Int, Float]  # Inferred as Float
```

> **Relationship to RFC-011b (note dated 2026-09-22)**: The lifted type family `Add(A, B)` in this
> section is the type-level view of the operator interface registration table in
> [RFC-011b](011b-operator-overloading.md)—the core registration `Add(Int, Float, Float)` and this
> table's `(Int, Float) => Float` are the same rule, and each user interface instantiation adds a
> row to this table. The Peano type-level `Add` in §5.2 is pure type-level computation (the same
> name but a different concept), does not interfere with value-level operator interfaces, and uses
> the operator lookup implementation registry rather than name resolution.

### 9. Examples

#### 9.1 Complete Generic Container Example

```yaoxiang
# ======== 1. Define generic containers ========
# Use the (T: Type) -> Type syntax
Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Self,
    err: (E) -> Self,
}

Option: (T: Type) -> Type = {
    some: (T) -> Self,
    none: () -> Self,
}

List: (T: Type) -> Type = {
    data: Vec(T),
    length: Int,

    # Generic methods (T is automatically brought into scope by the outer List(T))
    push: (self: List(T), item: T) -> Void,
    pop: (self: List(T)) -> Option(T),
    map: (R: Type) -> ((self: List(T), f: (T) -> R) -> List(R)),
    filter: (self: List(T), predicate: (T) -> Bool) -> List(T),
    fold: (U: Type) -> ((self: List(T), initial: U, f: (U, T) -> U) -> U),
}

# ======== 2. Implement generic methods ========
# Function definitions are in the List namespace (the List. prefix = namespace membership)
# For list.push(item) method-call syntax to work, an explicit binding is required: List.push = push[0]
# self is only a conventional parameter name; the compiler checks types, not names

List.push: (T: Type) -> ((self: List(T), item: T) -> Void) = {
    if self.length >= self.data.length {
        # Grow
        new_data = Vec(T)(len=self.data.length * 2)
        for i in 0..self.length {
            new_data[i] = self.data[i]
        }
        self.data = new_data
    }
    self.data[self.length] = item
    self.length = self.length + 1
}

List.pop: (T: Type) -> ((self: List(T)) -> Option(T)) = {
    if self.length > 0 {
        self.length = self.length - 1
        return Option.some(self.data[self.length])
    } else {
        return Option.none()
    }
}

List.map: (T: Type, R: Type) -> ((self: List(T), f: (T) -> R) -> List(R)) = {
    result = List(R)()
    for i in 0..self.length {
        result.push(f(self.data[i]))
    }
    return result
}

List.filter: (T: Type) -> ((self: List(T), predicate: (T) -> Bool) -> List(T)) = {
    result = List(T)()
    for i in 0..self.length {
        if predicate(self.data[i]) {
            result.push(self.data[i])
        }
    }
    return result
}

List.fold: (T: Type, U: Type) -> ((self: List(T), initial: U, f: (U, T) -> U) -> U) = {
    result = initial
    for i in 0..self.length {
        result = f(result, self.data[i])
    }
    return result
}

# ======== 3. Use type constraints ========
# Implement Clone for List
List.clone: (T: Clone) -> ((self: List(T)) -> List(T)) = {
    result = List(T)()
    for i in 0..self.length {
        result.push(self.data[i].clone())
    }
    return result
}

# ======== 4. Usage examples ========
# Create a generic List
numbers = List(Int)()
numbers.push(1)
numbers.push(2)
numbers.push(3)

# Use generic methods
doubled = numbers.map((x) => x * 2)
evens = numbers.filter((x) => x % 2 == 0)

# Use fold to compute
sum = numbers.fold(0, (acc, x) => acc + x)  # sum = 6

# Generic composition
sum_of_evens = numbers
    .filter((x) => x % 2 == 0)
    .map((x) => x * 2)
    .fold(0, (acc, x) => acc + x)  # sum_of_evens = 8
```

#### 9.2 Generic Algorithm Example

```yaoxiang
# ======== 1. Generic sorting algorithm ========
Comparator: (T: Type) -> Type = {
    compare: (T, T) -> Int,  # -1 if a < b, 0 if a == b, 1 if a > b
}

# Generic quicksort
quicksort: (T: Clone) -> ((array: Vec(T), cmp: Comparator(T)) -> Vec(T)) = {
    if array.length <= 1 {
        return array.clone()
    }

    pivot = array[array.length / 2]
    left = Vec(T)()
    right = Vec(T)()

    for i in 0..array.length {
        if i == array.length / 2 {
            continue
        }
        item = array[i]
        comparison = cmp.compare(item, pivot)
        if comparison < 0 {
            left.push(item)
        } else {
            right.push(item)
        }
    }

    sorted_left = quicksort(left, cmp)
    sorted_right = quicksort(right, cmp)

    result = sorted_left.clone()
    result.push(pivot)
    result.extend(sorted_right)
    return result
}

# ======== 2. IntComparator implementation ========
# Use function overloading to implement
compare: (a: Int, b: Int) -> Int = {
    if a < b {
        return -1
    } else if a > b {
        return 1
    } else {
        return 0
    }
}

# ======== 3. Usage examples ========
# Sort an Int array
numbers = Vec(Int)(3, 1, 4, 1, 5, 9, 2, 6)
sorted = quicksort(numbers, Comparator(Int)())

# Sort a String array (requires StringComparator)
strings = Vec(String)("hello", "world", "foo", "bar")
sorted_strings = quicksort(strings, Comparator(String)())
```

#### 9.3 Compile-Time Generic Example

```yaoxiang
# ======== 1. Compile-time matrix type ========
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows),

    # Compile-time dimension validation: uses the Assert standard-library type
    _assert: Assert(Rows > 0),  # Rows > 0, otherwise compile-time error
    _assert: Assert(Cols > 0),  # Cols > 0, otherwise compile-time error

    # Matrix operations
    multiply: (M: Int) -> ((self: Matrix(T, Rows, Cols), other: Matrix(T, Cols, M)) -> Matrix(T, Rows, M)) = {
        result = Matrix(T, Rows, M)()
        for i in 0..Rows {
            for j in 0..M {
                sum = Zero::zero()
                for k in 0..Cols {
                    sum = sum + self.data[i][k] * other.data[k][j]
                }
                result.data[i][j] = sum
            }
        }
        return result
    }
}

# ======== 2. Compile-time matrix creation ========
identity: (T: Add + Multiply + One, N: Int) -> ((size: N) -> Matrix(T, N, N)) = {
    matrix = Matrix(T, N, N)()
    for i in 0..N {
        for j in 0..N {
            if i == j {
                matrix.data[i][j] = One::one()
            } else {
                matrix.data[i][j] = Zero::zero()
            }
        }
    }
    return matrix
}

# ======== 3. Usage examples ========
# Create a matrix whose size is known at compile time
# 2x3 matrix
matrix_2x3 = Matrix(Float, 2, 3)()
matrix_2x3.data[0][0] = 1.0
matrix_2x3.data[0][1] = 2.0
matrix_2x3.data[0][2] = 3.0
matrix_2x3.data[1][0] = 4.0
matrix_2x3.data[1][1] = 5.0
matrix_2x3.data[1][2] = 6.0

# 3x2 matrix
matrix_3x2 = Matrix(Float, 3, 2)()
matrix_3x2.data[0][0] = 7.0
matrix_3x2.data[0][1] = 8.0
matrix_3x2.data[1][0] = 9.0
matrix_3x2.data[1][1] = 10.0
matrix_3x2.data[2][0] = 11.0
matrix_3x2.data[2][1] = 12.0

# Matrix multiplication: 2x3 * 3x2 = 2x2
result = matrix_2x3.multiply(matrix_3x2)

# Compile-time validation: result's type is Matrix(Float, 2, 2)
# 2x2 identity matrix
identity_3x3 = identity(Float, 3)()

# Dimension mismatch: compile-time error
# bad_multiply = matrix_2x3.multiply(identity_3x3)  # Compile error: 3x3 != 2x3
```

## Trade-Offs

### Advantages

1. **Zero-cost abstraction**
   - Compile-time monomorphization with no runtime overhead
   - No virtual functions or RTTI required

2. **Dead code elimination**
   - Compile-time analysis instantiates only the generics that are used
   - Controlled code bloat

3. **Macro replacement**
   - Type-safe code generation
   - IDE-friendly, with clear error messages

4. **Compile-time computation**
   - Compile-time generics support compile-time computation
   - Dimension validation and similar features
   - No `const` keyword required; pure type constraints

### Disadvantages

1. **Compilation time**
   - Generic instantiation increases compilation time
   - Constraint solving may be slow

2. **Memory usage**
   - Compiler memory usage increases
   - Caching mechanisms require memory

3. **Implementation complexity**
   - The constraint solver is complex
   - The type-level computation engine is complex

4. **Error diagnostics**
   - Generic errors may be complex
   - Clear error messages are required

### Mitigation Measures

1. **Caching strategy**
   - Cache instantiation results
   - Use an LRU cache to limit memory usage

2. **Incremental compilation**
   - Cache compilation results
   - Perform incremental instantiation

3. **Error messages**
   - Clear error messages
   - Generic parameter inference suggestions

4. **Parallel compilation**
   - Instantiate generics in parallel
   - Solve constraints with multiple threads

## Alternatives

| Alternative         | Why it was not selected             |
| ------------------- | ----------------------------------- |
| Basic generics only | Cannot replace complex macros       |
| Macros only         | No type safety; poor error messages |
| Constraints only    | Insufficient flexibility            |
| Runtime generics    | Performance overhead                |

### Risks

| Risk                          | Impact                     | Mitigation                    |
| ----------------------------- | -------------------------- | ----------------------------- |
| Constraint-solving complexity | Excessive compilation time | Incremental solving + caching |
| Code bloat                    | Oversized binary files     | DCE + threshold control       |
| Implementation complexity     | Extended development cycle | Phased implementation         |
| Error diagnostics             | Poor user experience       | Detailed error messages       |

## Open Questions

### Pending Decisions

| Topic                  | Description                               | Status           |
| ---------------------- | ----------------------------------------- | ---------------- |
| Instantiation strategy | Eager vs Lazy vs Threshold                | Under discussion |
| Cache size             | LRU cache capacity setting                | Under discussion |
| Error diagnostics      | Level of detail in generic error messages | Under discussion |

### Future Optimizations

| Optimization                   | Value  | Implementation difficulty |
| ------------------------------ | ------ | ------------------------- |
| Instantiation graph analysis   | High   | Medium                    |
| Type-level programming DSL     | Medium | High                      |
| Generic performance benchmarks | Medium | Low                       |

## Appendix

### Syntax BNF

```bnf
# Generic parameters use the unified () syntax as part of the function type
# For example, map: (T: Type, R: Type) -> ((list: List(T), f: (T) -> R) -> List(R))

# Type constraints (within generic parameters)
type_bound ::= identifier
             | identifier '+' identifier ('+' identifier)*

# Parameter declaration (type + name)
parameter ::= identifier ':' type

parameters ::= parameter (',' parameter)*

# Function declaration: name: type = expression
# Generic parameters are the first parameter group in the function type: (T: Type) -> ((params) -> return)
function ::= identifier ':' type '=' (expression | block)

# Method declaration: Type.method: type = expression
method ::= identifier '.' identifier ':' type '=' (expression | block)

# Type definition (unified Binding syntax)
# Generic types such as List: (T: Type) -> Type = { ... }
generic_type ::= identifier ':' type '=' type_expression

# Type within generic parameters is automatically filled by the compiler from actual argument types
# For example, in map(numbers, f), T is extracted from numbers: List(Int), and R from f: (Int) -> String
```

## Lifecycle and Destination

```
┌─────────────┐
│   草案      │  ← 当前状态
└──────┬──────┘
       │
       ▼
┌─────────────┐
│  审核中     │  ← 开放社区讨论和反馈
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
│   accepted/ │    │    rfc/     │
│ (正式设计)  │    │ (保留原位)  │
└─────────────┘    └─────────────┘
```

---

## References

### Official YaoXiang Documentation

- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-009: Ownership Model](009-ownership-model.md)
- [RFC-024: Concurrency Runtime Semantics Based on spawn](024-concurrency-model.md)
- [RFC-008: Runtime Model](008-runtime-concurrency-model.md)
- [tutorial/ Tutorial](../../tutorial/index.md)

### External References

- [Rust Generic System](https://doc.rust-lang.org/book/ch10-01-syntax.html)
- [C++ Template Specialization](https://en.cppreference.com/w/cpp/language/template_specialization)
- [Haskell Type Classes](https://www.haskell.org/tutorial/classes.html)
- [Swift Generics](https://docs.swift.org/swift-book/LanguageGuide/Generics.html)
- [Monomorphization Optimization](https://llvm.org/docs/Monomorphization.html)
- [Dead Code Elimination](https://en.wikipedia.org/wiki/Dead_code_elimination)

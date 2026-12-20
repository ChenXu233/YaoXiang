---
title: 'RFC-010: Unified Type Syntax - The `name: type = value` Model'
status: 'Accepted'
author: 'Chenxu'
created: '2026-02-14'
updated: '2026-09-25'
issue: '#127'
---

# RFC-010: Unified Type Syntax - The `name: type = value` Model

## Abstract

This RFC proposes an extremely simple, unified type syntax model: **everything is
`name: type = value`**.

YaoXiang has only one form of declaration:

```
identifier : type = expression
```

Here, `type` may be any type expression, and `expression` may be any value expression. **There is no
`fn`, no `struct`, no `trait`, no `impl`, and no lowercase `type` keyword (but there is `Type` as
the metatype keyword)**.

> **Core design**: `Type` itself is a generic type. `(T: Type) -> Type` means "a type that accepts
> the type parameter T".

| Concept          | Code                                                                         |
| ---------------- | ---------------------------------------------------------------------------- |
| Variable         | `x: Int = 42`                                                                |
| Function         | `add: (a: Int, b: Int) -> Int = a + b`                                       |
| Record type      | `Point: Type = { x: Float, y: Float }`                                       |
| Interface        | `Drawable: Type = { draw: (Surface) -> Void }`                               |
| Generic type     | `List: (T: Type) -> Type = { data: Array(T), length: Int }`                  |
| Generic type     | `Map: (K: Type, V: Type) -> Type = { keys: Array(K), values: Array(V) }`     |
| Method           | `Point.draw: (p: Point, s: Surface) -> Void = ...`<br>`Point.draw = draw[0]` |
| Generic function | `map: (T: Type, R: Type) -> ((list: List(T), f: (x: T) -> R) -> List(R))`    |

**`Type` is the only metatype keyword in the language**.

> **Namespace vs. method binding**: The `Type.name` prefix indicates **namespace membership**, and
> nothing more. It does not trigger any implicit binding. For `.` call syntax such as
> `p.draw(screen)` to work, an explicit binding is required: `Point.draw = draw[0]`. See the
> "Namespace and Method Binding" section below. It is used to annotate the type hierarchy; the
> compiler automatically handles distinctions such as Type0, Type1, and Type2, transparently to
> users.

```yaoxiang
// Core syntax: unification + differentiation

// Variable
x: Int = 42

// Function (parameter names in the signature)
add: (a: Int, b: Int) -> Int = a + b

// Record type
Point: Type = {
    x: Float,
    y: Float,
    draw: (Surface) -> Void,
    serialize: () -> String
}

// Interface (essentially a record type whose fields are all functions)
Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

// Method definition (using Type.method syntax)
Point.draw: (self: Point, surface: Surface) -> Void = {
    surface.plot(self.x, self.y)
}

Point.serialize: (self: Point) -> String = {
    "Point(${self.x}, ${self.y})"
}

// Generic type ((T: Type) -> Type = a generic type that accepts a type parameter)
List: (T: Type) -> Type = {
    data: Array(T),
    length: Int
}

Map: (K: Type, V: Type) -> Type = {
    keys: Array(K),
    values: Array(V)
}

// Usage
p: Point = Point(1.0, 2.0)
p.draw(screen)           // Syntax sugar → Point.draw(p, screen)
s: Drawable = p           // Structural subtype: Point implements Drawable
drawables: List(Drawable) = [p, r]
process_all(drawables)
```

## Motivation

### Why is this feature needed?

The current type system has several separate concepts:

- Variable declaration syntax
- Function definition syntax
- Type definition syntax (different syntaxes)
- Interface definition syntax
- Method binding syntax

These concepts lack unification, resulting in fragmented syntax and a high learning cost.

### Design Goals

1. **Ultimate unification**: A single syntax rule covers every case
2. **Concise elegance**: The symmetric aesthetics of `name: type = value`
3. **No new keywords**: Reuse existing syntactic elements
4. **Theoretical elegance**: Types themselves are values of type Type
5. **Generics-friendly**: Seamless integration with the generics system (RFC-011)

### Integration with the Generics System

RFC-010's unified syntax model naturally fits RFC-011's generics system design. Generic parameters
can be incorporated seamlessly into the unified model:

```yaoxiang
// Basic generics (RFC-011 Phase 1)
List: (T: Type) -> Type = { data: Array(T), length: Int }

// Generic function (RFC-023 syntax: Type positions in the signature may be omitted and are inferred automatically at call sites)
map: (: Type, R: Type) -> (( list: List(T), f: (T) -> R) -> List(R)) = ...

// Type constraint (RFC-011 Phase 2)
clone: (value: T) -> T = value.clone()  // The T: Clone constraint is carried by the parameter type

// Const generics (RFC-011 Phase 4)
Array: (T: Type, N: Int) -> Type = { data: Array(T, N), length: N }
```

**Dependencies**:

- RFC-011 Phase 1 (basic generics) is a **hard dependency** of RFC-010
- Without basic generics, RFC-010's generics examples cannot compile
- Recommendation: Implement RFC-011 Phase 1 and RFC-010 together

## Proposal

### Core Principle: Type Constructors vs. Functions/Variables

**This is a critical design choice that determines the syntax's ambiguity-resolution rules:**

| Syntax              | Meaning              | Rule                                                 |
| ------------------- | -------------------- | ---------------------------------------------------- |
| **`x: Type = ...`** | Type constructor     | `: Type` is explicit → it is forced to be a type     |
| **`f = ...`**       | Function or variable | No `: Type` → HM actively infers a function/variable |

**Why is it designed this way?**

The `{ ... }` syntax is inherently ambiguous:

- `{ x: Float, y: Float }` may be a **type literal** (a record type)
- `{ a = 1 + 1 }` may be a **code block** (executing statements and returning Void)

**Rules for resolving the ambiguity**:

- **With** `: Type` → it is forcibly parsed as a type constructor, and `{ ... }` is a type literal
- **Without** `: Type` → HM actively parses `{ ... }` as a code block and infers a function type

```yaoxiang
# ✅ Type constructor: has : Type
Point: Type = { x: Float, y: Float }

# ✅ Function: no : Type; HM infers () -> Void
main: () -> Void = { println("Hello") }

# ❌ Error: without : Type, the compiler cannot parse { ... } as a type
Point = { x: Float, y: Float }  // HM infers a function, not a type!
```

---

**Unified model: identifier : type = expression**

```
├── 变量
│   └── x: Int = 42
│
├── 函数
│   └── add: (a: Int, b: Int) -> Int = a + b  # No : Type; HM infers a function
│
├── 记录类型
│   └── Point: Type = { x: Float, y: Float }  # Must return: Type
│
├── 接口
│   └── Drawable: Type = { draw: (Surface) -> Void }  # Must return: Type
│
├── 泛型类型
│   └── List: (T: Type) -> Type = { data: Array(T), length: Int }  # Must return: Type
│
├── 泛型类型（多参数）
│   └── Map: (K: Type, V: Type) -> Type = { keys: Array(K), values: Array(V) }  # Must return: Type
│
├── 命名空间函数
│   └── draw: (p: Point, surface: Surface) -> Void = ...
│       Point.draw = draw[0]  # Dot-call syntax is available only after explicit binding
│
└── 泛型函数
    └── map: (T: Type, R: Type) -> ((list: List(T), f: (x: T) -> R) -> List(R))  # Does not return Type; HM infers a function
```

### Metatype Hierarchy (Compiler Internals)

**Internally**, the compiler maintains a universe hierarchy `level: selfpointnum` (stored as a
string and theoretically infinitely extendable).

| Level    | Description                              |
| -------- | ---------------------------------------- |
| `Type0`  | Everyday types (`Int`, `Float`, `Point`) |
| `Type1`  | Type constructors (`List`, `Maybe`)      |
| `Type2+` | Higher-order constructors                |

**Users never see these numbers**; they see only `: Type`.

### Curry-Howard Correspondence: Types Are Propositions, Programs Are Proofs

YaoXiang's unified syntax `name: type = value` was not chosen arbitrarily—it is a direct mapping of
the Curry-Howard correspondence. This correspondence reveals a profound fact: **the type system and
the logical system are two sides of the same thing**.

| Logic (proposition)                | Type system (YaoXiang)              | Example                              |
| ---------------------------------- | ----------------------------------- | ------------------------------------ |
| Proposition P                      | Type T                              | `Int`, `Bool`                        |
| A proof that P is true             | A value of type T                   | `42: Int`, `true: Bool`              |
| P → Q (implication)                | Function type `(P) -> Q`            | `(x: Int) -> Bool`                   |
| P ∧ Q (conjunction)                | Record type `{ p: P, q: Q }`        | `{ x: Int, y: Bool }`                |
| ∀x.P(x) (universal quantification) | Generic function `(T: Type) -> ...` | `map: (T: Type, R: Type) -> ...`     |
| P ⊕ Q (disjunction)                | Enum / tagged union                 | `Maybe: (T: Type) -> Type = { ... }` |

**The meaning of `name: type = value` under Curry-Howard**:

```yaoxiang
// "x: Int = 42" reads as: "There exists a proof of type Int named x whose value is 42"
x: Int = 42

// "add: (a: Int, b: Int) -> Int = a + b" reads as:
// "There exists an implication proof: given proofs a and b of Int, one can construct a proof of Int"
add: (a: Int, b: Int) -> Int = a + b

// "Point: Type = { x: Float, y: Float }" reads as:
// "Point is a proposition whose proof requires simultaneously providing Float proofs x and y"
Point: Type = { x: Float, y: Float }
```

**Why is this important?**

1. **Logical consistency = type safety**: If the type system permits constructing a value of type
   `T` without any valid runtime representation, that is like allowing a proof of a false
   proposition in logic—the system collapses. Curry-Howard tells us that **a type-safe language is
   naturally a logically consistent system**.

2. **A universe hierarchy is a necessary condition**: As detailed below, allowing `Type: Type` (that
   is, "the type of types is itself a type") leads to Russell's paradox (expressed as Girard's
   paradox in type theory). YaoXiang's `Type₀ : Type₁ : Type₂ : ...` hierarchy ensures that every
   type belongs to exactly one level, forming an ascending chain that never closes and thereby
   fundamentally avoiding paradox. This means that YaoXiang's type system is **logically
   consistent** in the Curry-Howard sense.

3. **The theoretical foundation of unified syntax**: `name: type = value` can cover variables,
   functions, types, interfaces, and generics with a single syntax precisely because, under
   Curry-Howard, they are all the same thing—**providing proofs for propositions**. Variables are
   evidence for propositions, functions are evidence for implications, records are evidence for
   conjunctions, and generics are evidence for universal quantification. Unified syntax is not an
   artificial coincidence, but a natural consequence of the Curry-Howard correspondence.

> **Further reading**: Wadler, P. (2015). _"Propositions as Types."_ Communications of the ACM,
> 58(12), 75–84. This article explains the history and significance of the Curry-Howard
> correspondence in accessible terms.

### Syntax Definition

#### 1. Variable Declaration

```yaoxiang
// Basic syntax
x: Int = 42
name: String = "Alice"
flag: Bool = true

// Type inference (may be omitted)
y = 100  // Inferred as Int
```

#### 2. Function Definition

**The value of a block is its tail expression; `return` exits the function (type `Never`)**—see
[RFC-010a](010a-tail-expression-and-return.md).

```yaoxiang
// Single-expression form
add: (a: Int, b: Int) -> Int = a + b
greet: (name: String) -> String = "Hello, ${name}!"

// Code block form: the value is the tail expression
process: (x: Int) -> Int = {
    a = x * 2
    b = a + 1
    b                    // Tail expression → value of the block
}

// Multi-line code block
calc: (x: Float, y: Float, op: String) -> Float = {
    match op {
        "+" -> x + y,
        "-" -> x - y,
        _ -> 0.0
    }                    // match is the tail expression
}

// Void function: the tail expression is of type Void
print: (msg: String) -> Void = {
    console.write(msg)   // console.write : Void
}
```

#### Return Rules

**The value of a block is its tail expression (the sole exit point)**:

| Syntax                                            | Value                                       |
| ------------------------------------------------- | ------------------------------------------- |
| `= expr` (without braces)                         | `expr`                                      |
| `= { ...; e }` (with braces)                      | Tail expression `e`                         |
| `= { ...; s }` (ending in a statement/assignment) | `Void` (an assignment has the value `Void`) |
| `= {}` (empty block)                              | `Void`                                      |

**Semantics of `return`**: A non-local exit that **exits the nearest function boundary** (rather
than "returning to the block"), with type `Never`. `Never <: T` holds for every type (the principle
of explosion), so `return` may appear wherever a return type is expected.

```yaoxiang
# Single expression: directly return the value
add: (a: Int, b: Int) -> Int = a + b

# Code block: the value is the tail expression
process: (x: Int) -> Int = {
    a = x * 2
    b = a + 1
    b
}

# Early return: return pierces the block and exits the function (type Never)
factorial: (n: Int) -> Int = {
    if n <= 1 { return 1 }
    n * factorial(n - 1)     # Tail expression
}
```

**Design rationale**: `{ ... }` is a dependency-driven computation unit (see below), and its
evaluation semantics differ from those of a single expression—braces introduce a multi-statement
context, and **its value is given by the tail expression**, eliminating any ambiguity over whether
the last expression is the return value.

#### `{}` Semantics: Dependency-Driven Computation Unit

In YaoXiang, `{ ... }` is not merely a code block—it is a **dependency-driven computation unit**.
This semantics remains consistent across function bodies, variable initialization, and `spawn`:

**Core rules**:

- Assignments inside `{}` are automatically ordered by dependency rather than written order
- A task executes immediately when its dependencies are available; otherwise, it blocks and waits
- **The value of a block is its tail expression** (see the return rules); `return` is a non-local
  exit of type `Never` that exits the function

```yaoxiang
# Dependency-driven: b depends on a, so the compiler orders them automatically
result: Int = {
    b = a + 1      # Depends on a → automatically placed after a
    a = 10         # No dependency → may execute first
    b              # Tail expression → value of the block is 11
}
```

> **Difference from a single expression**: `= expr` (without braces) is a simple binding that
> directly returns a value; `= { ... }` (with braces) introduces a dependency-driven computation
> context, permits multiple statements, and derives its value from the tail expression.

#### `spawn` Blocks

`spawn { ... }` is YaoXiang's only parallel primitive. It uses the dependency-driven semantics of
`{}` to implement automatic parallelization:

- Direct child assignments inside `spawn { ... }` automatically create parallel tasks
- Tasks execute concurrently as soon as their dependencies are available
- The caller blocks until all child tasks have completed

```yaoxiang
result = spawn {
    a = fetch_data("url1")    # Task 1
    b = fetch_data("url2")    # Task 2 (no dependency on a; executes in parallel)
    c = process(a, b)         # Depends on a, b → executes after both complete
    c                         # Tail expression → value of spawn
}
// The caller blocks here until all tasks in the spawn block have completed
```

> **Detailed definition**: The complete semantics of `spawn`, task-creation rules, and blocking
> model are described in `008-runtime-concurrency-model.md`.

#### `unsafe` Blocks

`unsafe { ... }` is used to define opaque types and manipulate raw pointers. It uses the evaluation
semantics of `{}` to delegate the type definition to the enclosing scope (the value exits through
the tail expression):

**Core rules**:

- Types may be defined and raw pointers manipulated inside `unsafe {}`
- The **tail expression** gives the value of `unsafe {}` (the type definition is delegated to the
  enclosing scope)
- The returned type is available outside `unsafe {}`
- Accessing the type's fields requires unsafe permission

```yaoxiang
# Define an opaque type inside an unsafe block
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void  # Raw pointer
    }
    SqliteDb           # Tail expression → value of the unsafe block
}

# SqliteDb is available outside the unsafe block
db = sqlite3_open("test.db")

# ❌ Compilation error: access to the handle field requires unsafe permission
handle = db.handle

# ✅ Through a method call
db.close()
```

> **Detailed definition**: The complete semantics of `unsafe`, FFI type definitions, and method
> binding are described in `ffi.md`.

#### 3. Type Definition

Type definitions are central to YaoXiang's unified syntax and include fields, default values, bound
methods, and interface implementations:

##### Basic Types

**Record type**: A list of fields, whose field types may be arbitrary type expressions.

```yaoxiang
Point: Type = {
    x: Float,
    y: Float
}
```

**Fields with default values**: A field may have a default value and become optional during
construction.

```yaoxiang
Point: Type = {
    x: Float = 0,
    y: Float = 0
}
```

Usage:

```yaoxiang
Point() → Point(x=0, y=0)
Point(x=1) → Point(x=1, y=0)
Point(x=1, y=2) → Point(x=1, y=2)
```

**Fields without default values**: They must be supplied during construction.

```yaoxiang
Point2: Type = {
    x: Float,
    y: Float
}
```

Usage:

```yaoxiang
Point2(x=1, y=2) //✓
Point2() //✗
Point2(x=1) //✗
```

##### Built-in Types

YaoXiang's identifier system has three layers, recognized by different compiler stages in order:

1. **Keywords** (standalone parser tokens)—control-flow structures and declaration keywords, such as
   `if`, `match`, `pub`, and `return`
2. **Literal reserved words** (standalone parser tokens)—`true`, `false`, `void`, and `Type`; these
   cannot be used as ordinary identifiers
3. **Built-in type names** (pre-registered by the type checker)—the parser treats them as ordinary
   identifiers, while the type checker resolves them. **They are not reserved words and may be
   shadowed (not recommended)**

The difference between `void` (lowercase, a literal reserved word) and `Void` (uppercase, a built-in
type name): `void` is a value literal (equal to Unit's sole value), whereas `Void` is a type name
(equal to the Unit type, logical ⊤). `let x: Void = void` is valid.

Predefined built-in type names:

| Type     | Logical correspondence | Description                                                                                                                                                                                                                                                                              |
| -------- | ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Never`  | ⊥ (false/empty type)   | Zero constructors; no value can inhabit this type. It represents "impossible"—divergence, panic, and dead code. `Never <: T` holds for every `T` (the principle of explosion). A function returning `Never` never returns normally. **It is not a keyword; it is a built-in type name.** |
| `Void`   | ⊤ (true/Unit)          | Exactly one inhabitant (the default void value). `x: Void = <default>` is valid. It corresponds to the identity of product types and the identity of sum types—`Void` is the zero-field product type (Unit), while `Never` is the zero-variant sum type.                                 |
| `Int`    | —                      | Signed integer                                                                                                                                                                                                                                                                           |
| `Float`  | —                      | Floating-point number                                                                                                                                                                                                                                                                    |
| `Bool`   | —                      | Boolean value: `true` / `false`                                                                                                                                                                                                                                                          |
| `Char`   | —                      | Unicode character                                                                                                                                                                                                                                                                        |
| `String` | —                      | String                                                                                                                                                                                                                                                                                   |

##### Binding Methods

**Method 1: Directly bind an external function inside the type definition**

```yaoxiang
distance: (a: Point, b: Point) -> Float = { ... }
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance = distance[0]           // Bound to position 0; after currying, method: (b: Point) -> Float
}
// Invocation: p1.distance(p2) → distance(p1, p2)
```

**Method 2: Anonymous function + positional binding**

```yaoxiang
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance: ((a: Point, b: Point) -> Float)[0] = ((a, b) => {
        dx = a.x - b.x
        dy = a.y - b.y
        (dx * dx + dy * dy).sqrt()      # Tail expression
    })
}
// Syntax: ((params) => body)[position]
// Invocation: p1.distance(p2) → distance(p1, p2)
```

##### Interface Implementation

**Write the interface name inside the type body; the compiler automatically checks its
implementation**

```yaoxiang
Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

Point: Type = {
    x: Float,
    y: Float,
    Drawable,          // Implements the Drawable interface
    Serializable      // Implements the Serializable interface
}
```

##### Interface Definition

**An interface is a record type whose fields are all functions**

```yaoxiang
Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

// Empty type/empty interface
EmptyType: Type = {}
Empty: Type = {}
```

##### Namespace Function Definition

**The `Type.name` prefix indicates namespace membership**, and nothing more. It does not trigger any
implicit binding.

```yaoxiang
// Namespace function: an ordinary function in the Point namespace
Point.draw: (p: &Point, surface: Surface) -> Void = {
    surface.plot(p.x, p.y)
}

Point.serialize: (p: &Point) -> String = {
    "Point(${p.x}, ${p.y})"
}

// Invocation: this is an ordinary function call
Point.draw(p, screen)
Point.serialize(p)
```

> **Note**: `self` is not a keyword; it is merely a conventional parameter name. Writing `p`,
> `this`, or `x` has exactly the same effect. The compiler does not inspect parameter names; it
> inspects types.

##### Method Binding (The Only Method)

For `.` method-call syntax such as `p.draw(screen)` to work, **an explicit binding is mandatory**.
The `[position]` syntax is the only mechanism for binding a function as a "method" (see RFC-004 for
detailed syntax).

```yaoxiang
// Define the function
draw: (p: &Point, surface: Surface) -> Void = {
    surface.plot(p.x, p.y)
}

// Explicit binding—only after this is p.draw(screen) syntax available
Point.draw = draw[0]   // The argument at position 0 (&Point) is supplied by the caller

// Usage
p.draw(screen)          // Syntax sugar → draw(&p, screen)
Point.draw(p, screen)   // Both invocation forms are equivalent

// Without [0] = no binding. Point.draw is merely an alias for an ordinary function, with no . syntax
Point.draw = draw       // No binding: only Point.draw(p, screen) can be used
```

**Default behavior**: Omitting `[n]` means that no argument is bound. The user must explicitly
decide which arguments are supplied by the caller.

**Multi-positional binding**:

```yaoxiang
// Bind multiple positions (automatic currying)
Point.transform = transform_points[0, 1]
// Invocation: p1.transform(p2)(2.0) → transform_points(p1, p2, 2.0)
```

**Reverse operation** (turning a method into an ordinary function):

```yaoxiang
// Extract the function from a binding
draw_point: (p: &Point, surface: Surface) -> Void = Point.draw
```

#### 4. Interface Composition

```yaoxiang
// Interface composition = type intersection
DrawableSerializable: Type = Drawable & Serializable

// Use an intersection type
process: (T: Drawable & Serializable) -> ((item: T, screen: Surface) -> String) = {
    item.draw(screen)
    item.serialize()
}
```

#### 5. Generic Types

```yaoxiang
// Basic generics (RFC-011 Phase 1)
List: (T: Type) -> Type = {
    data: Array(T),
    length: Int,
    push: (T:Type)-((self: List(T), item: T) -> Void),
    get: (T:Type)->((self: List(T), index: Int) -> Maybe(T))
}

// Concrete instantiation (RFC-023 syntax)
IntList: Type = List(Int)

IntList.push = {
    self.data.append(item)
    self.length = self.length + 1
}

List.push = (type: Type) -> {
    (self: List(type), item: type) -> {
        self.data.append(item)
        self.length = self.length + 1
    }
}

IntList.push(Int)(self, item)  // Example invocation

// Generic method (RFC-023 syntax: type parameters are inferred automatically at the call site)
List.push: (self: List(T), item: T) -> Void = {
    self.data.append(item)
    self.length = self.length + 1
}

List.get: (self: List(T), index: Int) -> Maybe(T) = {
    if index >= 0 and index < self.length {
        Maybe.Just(self.data[index])
    } else {
        Maybe.Nothing
    }
}
```

#### 6. Generic Call Syntax

Generic types and generic functions uniformly use `()` syntax. `[]` is not used in any generic
context.

**Core rules**:

1. **`()` does everything**: Type application, function calls, and value construction all use `()`

```yaoxiang
# Type annotation
numbers: List(Int) = List(1, 2, 3)

# Empty container: T comes from the left
empty: List(Int) = List()

# Generic function call—types flow automatically from the arguments
strings = map(numbers, f)
// T=Int comes from numbers: List(Int)
// R=String comes from f: (Int) -> String
```

2. **Type on the left, value on the right**: `name: type = value`—Type parameters are declared on
   the left, while the right side always contains a concrete value. The `T` of an empty container
   `List()` must be obtained from the type annotation on the left.

3. **Type information need only be written once**—the compiler carries it through when parameters
   are declared:

```yaoxiang
numbers: List(Int) = List(1, 2, 3)  // Int is written once on the left
f: (Int) -> String = (x) => x.to_string()
strings = map(numbers, f)   // T=Int and R=String are obtained automatically from numbers and f
```

4. **Value construction infers the type from the elements**:

```yaoxiang
x = List(1, 2, 3)       // Inferred as List(Int)
y = List("a", "b")      // Inferred as List(String)
z = List()              // ❌ Compilation error: cannot infer T
z: List(Int) = List()   // ✅ T=Int comes from the annotation on the left
```

5. **Type aliases**:

```yaoxiang
IntList: Type = List(Int)
StringToInt: Type = (String) -> Int
Matrix3x3: Type = Matrix(Float, 3, 3)
```

> **Comparison with the old syntax**: `List[Int]` → `List(Int)`, `List[Int]()` → `List()`,
> `List[Int](1,2,3)` → `List(1,2,3)`. The old `[]` generics syntax has been completely removed. `[]`
> is now used only for array/list literals and index access.

### Examples

#### Complete Example

```yaoxiang
// ======== 1. Interface definitions ========
// An interface = a record type whose fields are all function types
// Interfaces do not need a self parameter—the interface only defines the function signature after removing the caller's position

Drawable: Type = {
    draw: (surface: Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

Transformable: Type = {
    translate: (dx: Float, dy: Float) -> Transformable,  // Returns the interface type; concrete implementations return their own type
    scale: (factor: Float) -> Transformable
}

// ======== 2. Type definitions ========

Point: Type = {
    x: Float,
    y: Float,
    Drawable,
    Serializable,
    Transformable
}

Rect: Type = {
    x: Float,
    y: Float,
    width: Float,
    height: Float,
    Drawable,
    Serializable,
    Transformable
}

// ======== 3. Method implementations (ordinary functions + explicit bindings)========

// Define a function (self is merely a conventional name, not a keyword)
draw: (p: &Point, surface: Surface) -> Void = {
    surface.plot(p.x, p.y)
}

bounding_box: (p: &Point) -> Rect = {
    Rect(p.x - 1, p.y - 1, 2, 2)
}

serialize: (p: &Point) -> String = {
    "Point(${p.x}, ${p.y})"
}

translate: (p: &Point, dx: Float, dy: Float) -> Point = {
    Point(p.x + dx, p.y + dy)
}

scale: (p: &Point, factor: Float) -> Point = {
    Point(p.x * factor, p.y * factor)
}

distance: (p1: &Point, p2: &Point) -> Float = {
    dx = p1.x - p2.x
    dy = p1.y - p2.y
    (dx * dx + dy * dy).sqrt()
}

// Explicit bindings—dot-call syntax is available only after binding
Point.draw = draw[0]
Point.bounding_box = bounding_box[0]
Point.serialize = serialize[0]
Point.translate = translate[0]
Point.scale = scale[0]
Point.distance = distance[0]

// Rect's methods are similar
draw: (r: &Rect, surface: Surface) -> Void = {
    surface.draw_rect(r.x, r.y, r.width, r.height)
}
Rect.draw = draw[0]

bounding_box: (r: &Rect) -> Rect = r
Rect.bounding_box = bounding_box[0]

serialize: (r: &Rect) -> String = {
    "Rect(${r.x}, ${r.y}, ${r.width}, ${r.height})"
}
Rect.serialize = serialize[0]

translate: (r: &Rect, dx: Float, dy: Float) -> Rect = {
    Rect(r.x + dx, r.y + dy, r.width, r.height)
}
Rect.translate = translate[0]

scale: (r: &Rect, factor: Float) -> Rect = {
    Rect(r.x * factor, r.y * factor, r.width * factor, r.height * factor)
}
Rect.scale = scale[0]

// ======== 4. Usage ========

// Create instances
p: Point = Point(1.0, 2.0)
r: Rect = Rect(0.0, 0.0, 10.0, 20.0)

// Method calls (syntax sugar)
p.draw(screen)
r.draw(screen)

// Ordinary method calls (direct calls)
d: Float = distance(p, Point(0.0, 0.0))

// Chained calls
p2: Point = p.translate(1.0, 1.0).scale(2.0)

// Interface assignment
drawables: List(Drawable) = [p, r]
for d in drawables {
    d.draw(screen)
}

// Generic function (RFC-023 syntax: type parameters are omitted at call sites and inferred automatically)
process_all: (items: List(T)) -> Void = {
    for item in items {
        print(item.serialize())
    }
}

process_all([p, r])
```

## Detailed Design

### Interface Checking Algorithm

```rust
fn check_type_implements_interface(
    typ: &Type,
    iface: &Type
) -> Result<(), TypeError> {
    // For each field of the interface (function field)
    for (field_name, iface_field) in &iface.fields {
        // Check whether the type has a method with the same name
        if let Some(method) = typ.methods.get(field_name) {
            // Check whether the method signatures are compatible
            // Interface field: (Surface) -> Void
            // Method signature: (Point, Surface) -> Void
            // Comparison: they should match after removing the self parameter
            if !method_signature_matches(method, iface_field.type_) {
                return Err(TypeError::MethodSignatureMismatch {
                    type_name: typ.name,
                    interface_name: iface.name,
                    method_name: field_name,
                });
            }
        } else {
            return Err(TypeError::MissingMethod {
                type_name: typ.name,
                interface_name: iface.name,
                method_name: field_name,
            });
        }
    }
    Ok(())
}
```

### Direct Interface Assignment and Compile-Time Optimization

Interface types support direct assignment. The compiler automatically selects the optimal call
strategy based on the type of the assignment's right-hand side:

```yaoxiang
// Direct assignment of a concrete type → the concrete type can be determined at compile time; zero-overhead calls
d: Drawable = Circle(1)
d.draw(screen)  // After compilation: direct call to circle_draw(screen), with no vtable

// Function return value → the concrete type cannot be determined at compile time; use a vtable
d: Drawable = get_shape()
d.draw(screen)  // Look up the method through the vtable

// Heterogeneous collection → use a vtable
shapes: List(Drawable) = [Circle(1), Rect(2, 3)]
for s in shapes {
    s.draw(screen)  // Look up the method through the vtable
}
```

**Compile-time optimization strategy**:

| Scenario                         | Inference result     | Invocation method           |
| -------------------------------- | -------------------- | --------------------------- |
| `d: Drawable = Circle(1)`        | Concrete type Circle | Direct call (zero overhead) |
| `d: Drawable = get_shape()`      | Unknown              | vtable                      |
| `shapes: List(Drawable) = [...]` | Heterogeneous        | vtable                      |

**Rules**:

1. When the right-hand side is a concrete type constructor that can be determined at compile time,
   generate direct-call IR
2. When the right-hand side's type cannot be determined at compile time, fall back to the vtable
   mechanism
3. The vtable fallback guarantees correct runtime polymorphism

### Duck Typing Support

```yaoxiang
// Any value with the same methods can be assigned to an interface type
CustomPoint: Type = {
    draw: (self: CustomPoint, surface: Surface) -> Void,
    x: Float,
    y: Float
}

custom: CustomPoint = CustomPoint(
    (self: CustomPoint, surface: Surface) => surface.plot(self.x, self.y),
    1.0,
    2.0
)
```

### Sum Types

Use record types to express sum types. When every field of a record type is a function type and
every field returns that record type itself, the record is a sum type:

```yaoxiang
Color: Type = {
    red: () -> Color,
    green: () -> Color,
    blue: () -> Color
}

Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Result(T, E),
    err: (E) -> Result(T, E)
}

Option: (T: Type) -> Type = {
    some: (T) -> Option(T),
    none: () -> Option(T)
}
```

Under the Curry-Howard correspondence, the disjunction P ⊕ Q corresponds to a sum type equivalent to
a record type whose fields are all functions returning the type itself. The semantic properties of
sum types (variant construction, `match` exhaustiveness checking, and tagged union memory layout)
are inferred by the typecheck layer from the `Type::Struct` structure. The complete semantics of
variant construction is described in the following section, [Record-Style Sum Type Variant
Construction (Authoritative Definition)].

### Record-Style Sum Type Variant Construction (Authoritative Definition)

This section establishes four decisions: type-qualified calls, zero-payload variants are functions

> Call form, self-contained type inference, and all-or-nothing promotion of variant names.

#### Decision Rule: All or Nothing

A record type is classified as a **sum type** when it satisfies both of the following conditions:

1. All field types in the type body are function types;
2. The return type of every field, after type-parameter substitution (`Self`/generic arguments), is
   that record type itself.

The classification is **all or nothing**: when it succeeds, all function fields are promoted to
variant constructors simultaneously; otherwise, the entire type is an ordinary record (whose
function fields are data fields containing function values), and no hybrid form with "some variants
and some data" exists. When data and variant semantics must be carried simultaneously, model them as
two types—a data record and a sum type—rather than combining their declarations.

#### Call Form: Type-Qualified, No Bare Name

The **only** call form for a variant constructor is a type-qualified call: obtain the variant member
from the type value and invoke it:

```yaoxiang
r1 = Result(Int, String).ok(5)   // Result(Int, String), payload 5
c  = Color.red()                 // Zero-payload variant: a function call form matching the field signature
```

**No bare-name form is provided** (`ok(5)` is not a constructor call). The reason is that a bare
name depends on back-inference from the contextually expected type to determine its sum type and
type arguments, whereas types in this language must be explicitly writable and inference must flow
in one direction from the expected position (the same discipline as RFC-011a's "Self is an explicit
type parameter, with no magic"). Under the qualified-name form, the type is completely
self-contained and requires no context. In the future, if bare names are introduced, they may only
be expansion sugar for cases where the context uniquely determines the type; the qualified form in
this section remains the semantic baseline.

#### Inference: Self-Contained Types

Once the qualified name provides all type arguments, the variant constructor's signature is the
result of **substituting the type arguments into the field signature**:

```yaoxiang
Result(Int, String).ok   // : (Int) -> Result(Int, String)
```

Payload type checking is ordinary function-call argument checking (a mismatch reports E1002); there
are no new inference rules. Generics and type constructors naturally become monomorphic as type
instances, with no separate mechanism required.

#### Field Promotion: Variant Names Are Not Data Fields

Once a type is classified as a sum type, variant names are removed from the data-field
namespace—access to a variant-name field on a sum type **value** is rejected at compile time:

```yaoxiang
r1.ok    // Compilation error: ok is a variant constructor of Result, not a data field
```

The reason is that the runtime representation of a sum-type value is a tagged union (see below) and
does not carry a table of variant declarations; allowing field access would inevitably silently
misinterpret the value. This extends the same discipline as RFC-011a §1.2 (a unified field/method
namespace with conflicts reported as errors). Construction uses type qualification (`Result.ok`),
while extraction uses `match` destructuring (RFC-010b).

#### Runtime Representation and Equality

The runtime representation of a sum-type value is a tagged union:
`Enum { type identity, variant_id, payload }`.

- **Type identity** carries the concrete sum type (rather than a global placeholder)—values of
  different sum types are incomparable;
- **variant_id** is assigned according to the **declaration order** of the variants in the type
  body. This order also serves as the input to RFC-010b's exhaustiveness checking;
- **Equality** (`==`/`!=`): the type identities are equal, the variant_ids are equal, and the
  payloads are recursively equal.

#### std Migration

`std.result` defines `ok` / `err` using the mechanism in this section (the native `result_ok` /
`result_err` are retired), and std variant construction follows the same rules as user-defined sum
types, with no privileged channel. Parser special-casing of `Result` / `Option` at type positions
and removal of the `make_result` name-based special case are handled in phase 2 of
[RFC-011b](011b-operator-overloading.md). After the `?` operator is interfaced, `Result` becomes an
ordinary std sum type.

### Logical Operators: `and` / `or` / `!` (Authoritative Definition, Zig-Style)

> **Definition declaration (2026-08-03)**: The authoritative forms of the logical operators are the
> keywords `and` / `or` plus the symbolic unary operator `!` (consistent with the SPEC `syntax.md`
> §2.2 precedence table). This design aligns with Zig: **short-circuit control flow uses keywords,
> while pure unary operations use symbols**. The early C-like `&&` / `||` implementations and the
> intermediate `not` keyword have all been removed.

**Semantics**:

| Operator | Precedence (SPEC §2.2)            | Associativity | Semantics                                           |
| -------- | --------------------------------- | ------------- | --------------------------------------------------- |
| `!`      | 3 (unary prefix, tightly binding) | Right to left | Logical NOT (a pure function, with no control flow) |
| `and`    | 10                                | Left to right | Short-circuit logical AND                           |
| `or`     | 11                                | Left to right | Short-circuit logical OR                            |

```yaoxiang
# Short-circuit evaluation: when the left side of and is false / the left side of or is true, the right side is not evaluated
if x != 0 and y / x > 1 { ... }   # x == 0 will not cause division by zero

# Tight binding: !a == b ≡ (!a) == b (Zig-style; unlike Python's not a == b ≡ not (a == b))
!3 == 4          # false: (!3) == 4 → false
!(3 == 4)        # true
!x != 0          # ≡ (!x) != 0
!list.is_empty(xs)   # ≡ !(list.is_empty(xs)); negate after the call
```

## Syntax Design: Named Functions Are Syntax Sugar for Lambdas

### Core Understanding

**Named functions and Lambda expressions are the same thing!** The only difference is that a named
function gives a Lambda a name.

```yaoxiang
// These two are essentially identical
add: (a: Int, b: Int) -> Int = a + b           // Named function (recommended)
add: (a: Int, b: Int) -> Int = (a, b) => a + b        // Lambda form (completely equivalent)
```

### Syntax Sugar Model

```
// Named function = Lambda + name
name: (Params) -> ReturnType = body

// Essentially
name: (Params) -> ReturnType = (params) => body
```

**Key point**: When the signature completely declares the parameter types, the parameter names in
the Lambda header become redundant and may be omitted.

### Parameter Scope Rules

**Parameters shadow outer variables**: A parameter in the signature scopes over the function body
and takes precedence over inner scopes.

```yaoxiang
x = 10  // Outer variable

double: (x: Int) -> Int = x * 2  // ✅ The parameter x shadows the outer x; the result is 20
```

### Flexible Annotation Placement

Type annotations may appear in any of the following positions. **Annotating at least one place is
sufficient**:

| Annotation position | Form                                     | Description              |
| ------------------- | ---------------------------------------- | ------------------------ |
| Signature only      | `double: (x: Int) -> Int = x * 2`        | ✅ Recommended           |
| Lambda header only  | `double = (x: Int) => x * 2`             | ✅ Valid                 |
| Both                | `double: (x: Int) -> Int = (x) => x * 2` | ✅ Redundant but allowed |

### Complete Example

```yaoxiang
// ✅ Recommended: complete signature, with the Lambda header omitted
add: (a: Int, b: Int) -> Int = a + b
inc: (x: Int) -> Int = x + 1
main: () -> Void = { print("hi") }

// ✅ Valid: type annotation in the Lambda header
double = (x: Int) => x * 2

// ✅ Valid: annotations on both sides
double: (x: Int) -> Int = (x) => x * 2
```

### Design Advantages

| Feature        | Advantage                                                                                      |
| -------------- | ---------------------------------------------------------------------------------------------- |
| **Concise**    | Parameter names need not be repeated when the signature is complete                            |
| **Flexible**   | Retains the Lambda form; use whichever is preferred                                            |
| **Consistent** | Maintains the unified pattern of variable declaration `x: Int = 42`                            |
| **Intuitive**  | `name: Type = body` directly corresponds to "a name named name, of type Type, with value body" |

## Trade-offs

### Advantages

| Advantage            | Description                                                |
| -------------------- | ---------------------------------------------------------- |
| Ultimate unification | A single syntax rule covers every case                     |
| Theoretical elegance | Perfect symmetry of `name: type = value`                   |
| No new keywords      | Reuses existing syntactic elements                         |
| Easy to implement    | The compiler only needs to handle one declaration form     |
| Easy to learn        | Remembering one pattern is enough to write all code        |
| Easy to extend       | New features can be incorporated naturally into this model |

### Disadvantages

| Disadvantage       | Description                                                                   |
| ------------------ | ----------------------------------------------------------------------------- |
| Naming conventions | Methods must follow the `Type.method` naming convention                       |
| Verbosity          | The complete syntax is longer than the simplified syntax, but can be inferred |
| Learning curve     | Requires understanding the unified model                                      |

### Mitigations

```yaoxiang
// 1. Clear error messages
// Compilation error example:
// Error: Point does not implement Serializable
//   Required method 'serialize: (self: Point) -> String' not found
//   Note: Define Point.serialize to implement Serializable

// 2. Type inference
// The type may be omitted and inferred by the compiler
Point.draw = (self: Point, surface: Surface) => surface.plot(self.x, self.y)

// 3. IDE suggestions
// The IDE automatically suggests missing methods
```

### Risks

| Risk                 | Impact                                         | Mitigation                                 |
| -------------------- | ---------------------------------------------- | ------------------------------------------ |
| Parsing complexity   | Unified syntax may increase parsing complexity | Use a recursive-descent parser             |
| Performance overhead | vtable lookups may incur additional overhead   | Compile-time monomorphization optimization |

---

## Easter Egg 🎮: The Source of the Language

> ✨ **Type: Type = Type** ✨

```yaoxiang
// Try defining the type of types...
Type: Type = Type
```

**Warning**: This is an **unspeakable** thing!

```
╔══════════════════════════════════════════════════════════════╗
║                                                              ║
║   一生二，二生三，三生万物。                                   ║
║   易有太极，是生两仪。                                         ║
║                                                              ║
║   Type: Type = Type                                          ║
║   此乃爻象之源，语言之边界。                                   ║
║   编译器在此沉默，哲学在此驻足。                               ║
║                                                              ║
║   感谢你触达语言的哲学边界。                                   ║
║                                                              ║
╚══════════════════════════════════════════════════════════════╝
```

> **Note**: The compiler cannot correctly handle `Type: Type = Type` (it causes a Type0/Type1
> universe paradox), but we have deliberately preserved this "Easter Egg." When you try to compile
> it, you receive a Zen message from the language's creator. This is not merely a technical
> boundary, but also YaoXiang's tribute to the philosophy of types.

---

## Appendix

### Syntax BNF

```bnf
program ::= statement*

statement ::= declaration | expression

# Unified declaration: name: Type = expression
declaration ::= identifier ':' type_expr '=' expression

# Type expression
type_expr ::= identifier
       | identifier '(' type_expr (',' type_expr)* ')'      # Type application
       | '(' type_expr (',' type_expr)* ')' '->' type_expr       # Function type
       | '{' type_field* '}'                       # Record/interface type
       | 'Type'                                    # Metatype

type_field ::= identifier ':' type_expr
             | identifier                           # Interface constraint

# Generic parameters: part of a function type, e.g. (T: Type, R: Type) -> (...)
# No separate BNF rule is needed—the : Type parameter is an ordinary function parameter

# Expression
expression ::= literal
              | identifier
              | identifier '(' expression (',' expression)* ')'  # Function call / constructor call
              | '(' expression (',' expression)* ')'              # Tuple
              | expression '.' identifier '(' arguments? ')'    # Method call
              | lambda
              | '{' field ':' expression (',' field ':' expression)* '}'

arguments ::= expression (',' expression)*

lambda ::= '(' parameter_list? ')' '=>' block

block ::= expression | '{' expression* '}'
```

### Glossary

| Term               | Definition                                                                                            |
| ------------------ | ----------------------------------------------------------------------------------------------------- |
| Declaration        | An assignment statement of the form `name: type = value`                                              |
| Record type        | A `{ ... }` type containing named fields                                                              |
| Interface          | A record type whose fields are all function types                                                     |
| Generic type       | A type defined as `Name: (T: Type) -> Type = { ... }` that accepts type parameters                    |
| Namespace function | A function of the form `Type.name` that belongs to the Type namespace and implies no binding          |
| Method binding     | `Type.name = func[n]`, binding argument n of func to the caller and making `obj.name(args)` available |
| Generic function   | A function using `(T: Type)` syntax, with type parameters in the first parameter group                |
| Metatype           | `Type`, the only type-level marker in the language                                                    |

---

## Lifecycle and Fate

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

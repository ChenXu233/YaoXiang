# YaoXiang Design Manifesto

> **Version**: v2.0.0 **Status**: Official Release **Author**: Chenxu + YaoXiang Community **Date**:
> 2026-05-31

---

> “The Dao gives birth to One, One gives birth to Two, Two gives birth to Three, and Three gives
> birth to all things.” — _Tao Te Ching_
>
> Types are like the Dao; all things are born from them.

---

## 1. Why Was YaoXiang Created?

### 1.1 Filling a Gap in the Language Landscape

Throughout the long history of programming languages, we have witnessed the birth and evolution of
countless outstanding languages: C brought an efficiency revolution to systems programming, Python
created a programming experience accessible to everyone, Rust proved that memory safety and
performance can coexist, and TypeScript made large front-end projects maintainable. Yet when we
examine today’s language ecosystem, we still find a distinct gap: **no single language can
simultaneously satisfy the following three core requirements**:

| Requirement        | Problems with existing solutions                                                                                                                            |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Type safety**    | Rust is overly strict and has a steep learning curve; TypeScript has optional types and cannot provide compile-time guarantees                              |
| **Natural syntax** | Rust has complex, obscure syntax; Haskell has too high a barrier to functional programming; traditional static languages are verbose and cumbersome         |
| **AI-friendly**    | Existing languages often have ambiguous syntax, complex ASTs, and unpredictable hidden behavior, limiting the accuracy of AI-generated and AI-modified code |

YaoXiang was created precisely to fill this gap. We believe: **a programming language should be both
powerful and approachable, both safe and efficient, and both rigorous and elegant**.

### 1.2 Real-World Problems

**Problem One: Fragmentation of the Type System**

Today’s programming languages exhibit severe fragmentation in their type systems. Static languages
pursue absolute compile-time correctness, but often do so at the cost of development efficiency.
Dynamic languages provide flexibility, yet expose difficult-to-maintain flaws in large projects.
YaoXiang proposes the unified abstraction framework of “everything is a type,” making types the
throughline of language design rather than a patch added afterward.

**Problem Two: Choosing Between Memory Safety and Performance**

For a long time, developers have had to make difficult choices between memory safety and runtime
performance. Although GC (garbage collection) liberates developers, it brings latency fluctuations
and memory overhead; although manual memory management is efficient, it is as dangerous as walking a
tightrope. YaoXiang adopts a Rust-style ownership model that eliminates data races and memory leaks
at compile time while retaining zero-cost abstractions, delivering high performance without GC.

**Problem Three: The Cognitive Burden of Asynchronous Programming**

Modern applications cannot exist without networking and concurrency, yet asynchronous programming
has long been a programmer’s nightmare. Nested callbacks, chained Promise calls, and `async/await`
syntax each add complexity to the code. YaoXiang has redesigned the asynchronous model: use `spawn`
to explicitly mark parallelization points. The compiler constructs a dependency graph within that
expression and executes it in parallel, while the caller synchronously blocks while waiting for the
result (RFC-024). No callbacks, no `await`, and no function coloring.

**Problem Four: The Bottleneck of AI-Assisted Programming**

When AI begins assisting developers in writing code, language design choices become critical.
Ambiguous syntax rules, implicit type conversions, and complex syntactic sugar—features that human
programmers have long taken for granted—become obstacles to AI comprehension and generation. From
the very beginning of its design, YaoXiang made “AI-friendliness” a core objective: strict
indentation rules, explicit code block boundaries, and an unambiguous grammatical structure allow AI
to understand, generate, and modify code accurately.

### 1.3 Philosophical Foundations of the Language

The name YaoXiang comes from “yao” and “xiang” in the _Book of Changes_. “Yao” is the basic symbol
used to compose hexagrams, symbolizing the changes of yin and yang and the mutual generation of
movement and stillness. “Xiang” is the external manifestation of the essence of things, representing
all phenomena and encompassing everything.

This philosophy is reflected in every detail of the language’s design:

- **Unity**: Just as simple yao symbols compose complex hexagrams, YaoXiang uses a small number of
  core concepts—types, functions, and constructors—to build a complete programming model
- **Hierarchical structure**: Just as xiang has both pre-heaven and post-heaven forms, YaoXiang’s
  type system has a clear hierarchy, ranging from primitive types to generics and from values to
  meta types
- **Change**: Just as yin and yang flow and undergo endless transformations, YaoXiang supports
  dependent types, allowing types to evolve as values change
- **Recognizability**: Just as hexagrams can be interpreted and all things have their xiang,
  YaoXiang provides complete type reflection, with runtime type information fully available
- **Provability**: Just as hexagrams reveal the laws of things, YaoXiang’s type system follows the
  Curry-Howard isomorphism (types are propositions, programs are proofs), and type checking is the
  verification of a logical proof

---

## 2. Core Philosophy and Principles

The following design tenets are the cornerstones of YaoXiang and are **non-negotiable and
inviolable**. Every feature proposal must be tested against these principles.

### 2.1 Principle One: Everything Is a Type

In YaoXiang’s worldview, types are the highest-level units of abstraction and the core concept
running through the language.

**Concrete manifestations**:

- **Values are instances of types**: `42` is an instance of `Int`, and `"hello"` is an instance of
  `String`
- **Types are themselves types**: `Type` is the language’s only meta type keyword; the type of `Int`
  is `Type`
- **Functions are type mappings**: `add: (a: Int, b: Int) -> Int` describes a type mapping from
  `Int × Int` to `Int`
- **Modules are compositions of types**: a module is a namespace composition containing functions
  and types

**Why this is non-negotiable**: A unified type abstraction simplifies language semantics, eliminates
the binary opposition between values and types, and makes the type system a guardian of code
correctness rather than an obstacle.

### 2.2 Principle Two: Strict Structuring

YaoXiang’s syntax is designed to be “unambiguous, predictable, and easy to parse.”

**Concrete rules**:

- **Mandatory 4-space indentation**: Tab characters are prohibited, making code block boundaries
  immediately apparent
- **Parentheses cannot be omitted**: function parameters must be parenthesized, and list elements
  must be separated by commas
- **Code blocks must use braces**: control-flow constructs such as `if`, `while`, and `for` must be
  enclosed in `{ }`
- **A minimal number of keywords**: only 18 core keywords are retained, rejecting the proliferation
  of syntactic sugar

**Why this is non-negotiable**: Strict structuring delivers three key advantages: (1) more accurate
IDE syntax highlighting and code folding; (2) substantially higher accuracy in AI code generation
and modification; and (3) rapid comprehension of code structure for new learners.

### 2.3 Principle Three: Zero-Cost Abstractions

High-level abstractions should not introduce runtime performance overhead.

**Concrete guarantees**:

- **Monomorphization**: generic functions are expanded into concrete versions at compile time, with
  no virtual table lookup overhead
- **Inlining optimization**: simple functions are automatically inlined, eliminating function call
  overhead
- **Stack allocation first**: small objects are allocated on the stack by default, with heap
  allocation used only when necessary
- **No GC**: the ownership model guarantees memory safety without the runtime overhead of a garbage
  collector

**Why this is non-negotiable**: Performance is the survival baseline of a programming language. Any
design that trades performance for convenience betrays programmers.

### 2.4 Principle Four: Immutability by Default

Mutability and complexity are inseparable. YaoXiang chooses immutability by default, making code
easier to reason about and understand.

**Concrete rules**:

- Variables are immutable by default and cannot be modified after assignment
- Mutability must be explicitly declared with `mut`
- References are immutable by default; mutable references require a `mut` marker
- Transferring ownership invalidates the original binding

**Why this is non-negotiable**: Immutability is the foundation of concurrency safety, a safeguard of
code readability, and the culmination of the wisdom of functional programming.

### 2.5 Principle Five: Types Are Data

Type information should not exist only at compile time; it should be fully available at runtime.

**Concrete capabilities**:

- Runtime type queries: any value can retrieve its type information
- Type reflection: types themselves can be constructed and manipulated
- Pattern-matching destructuring: type constructors can be used directly in pattern matching
- Generic specialization: concrete types of generic parameters can be obtained at runtime

**Why this is non-negotiable**: Complete type reflection is the foundation of metaprogramming and a
cornerstone of high-performance frameworks and tools.

---

## 3. Key Innovations and Features

While absorbing the excellent features of existing languages, YaoXiang introduces the following
innovative designs.

### 3.1 Innovation One: Unified Type Syntax

**Type definitions in traditional languages** often require multiple keywords:

```rust
// Rust
struct Point { x: f64, y: f64 }
enum Result<T, E> { Ok(T), Err(E) }
enum Color { Red, Green, Blue }
trait Drawable { fn draw(&self, s: &Surface); }
```

**YaoXiang’s unified syntax**: everything is `name: type = value`, and `Type` is the only meta type
keyword.

```yaoxiang
# === Record type ===

Point: Type = {
    x: Float,
    y: Float,
}

# Fields with default values
Point3D: Type = {
    x: Float = 0,
    y: Float = 0,
    z: Float = 0,
}

# === Generic type ===

Option: (T: Type) -> Type = {
    some: (T) -> Self,
    none: () -> Self,
}

Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Self,
    err: (E) -> Self,
}

# === Interface (a record whose fields are all function types) ===

Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect,
}

Serializable: Type = {
    serialize: () -> String,
}

# === Interface implementation (interface names are written inside the type body) ===

Point: Type = {
    x: Float,
    y: Float,
    Drawable,
    Serializable,
}

# === Methods (Type.method syntax) ===

Point.draw: (self: &Point, surface: Surface) -> Void = {
    surface.plot(self.x, self.y)
}
```

**Innovation value**: no fragmentation into `fn`, `struct`, `enum`, `trait`, and `impl` keywords—a
single unified syntax covers every kind of declaration.

### 3.2 Innovation Two: Constructors Are Types

**Value construction is exactly the same as a function call**:

```yaoxiang
# Type definition
Point: Type = { x: Float, y: Float }
Option: (T: Type) -> Type = {
    some: (T) -> Self,
    none: () -> Self,
}

# Value construction: same as a function call
p: Point = Point(3.0, 4.0)
opt: Option(Int) = Option.some(42)
none: Option(Int) = Option.none()

# Pattern matching: direct destructuring
match opt {
    Option.some(value) -> print(value)
    Option.none -> print("nothing")
}
```

### 3.3 Innovation Three: Curried Method Binding

YaoXiang adopts a purely functional design, using currying to provide object-style method-call
syntactic sugar without introducing `class` and `method` keywords.

```yaoxiang
# === Type definition ===

Point: Type = {
    x: Float,
    y: Float,
}

# Core function: Euclidean distance
distance: (a: Point, b: Point) -> Float = {
    dx = a.x - b.x
    dy = a.y - b.y
    return (dx * dx + dy * dy).sqrt()
}

# Method-sugar binding ([0] means binding to parameter position 0)
Point.distance = distance[0]

# === Usage ===

p1 = Point(3.0, 4.0)
p2 = Point(1.0, 2.0)

# The two calling forms are exactly equivalent
d1 = distance(p1, p2)     # Direct call to the core function
d2 = p1.distance(p2)      # Method syntactic sugar

# Curried usage
dist_from_p1 = p1.distance  # Partial application, awaiting the second argument
d3 = dist_from_p1(p2)       # 2.828
```

**Innovation value**: a purely functional design with no hidden `self` parameter; functions are
values that can be freely passed around and composed.

### 3.4 Innovation Four: The Spawn Model

> “All things move together, and I observe their return.” — _Book of Changes · Fu Hexagram_
>
> The spawn model draws inspiration from this and describes a programming paradigm in which
> developers describe logic synchronously and sequentially, while the language’s runtime
> automatically and efficiently executes the computational units within it in parallel, as if all
> things were moving together, before converging and collaborating at the end.

**Three core principles**:

| Principle                 | Description                                                              |
| ------------------------- | ------------------------------------------------------------------------ |
| **Synchronous syntax**    | Sequential code that works exactly as written                            |
| **Concurrent nature**     | Parallelism is extracted automatically by the runtime                    |
| **Unified collaboration** | Results converge automatically when needed, ensuring logical correctness |

**Terminology**:

| Official term       | Corresponding syntax            | Explanation                                                                                                                     |
| ------------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| **Spawn function**  | `spawn (params) => body`        | Defines a computational unit that can participate in spawn execution                                                            |
| **Spawn block**     | `spawn { a(), b() }`            | An explicitly declared concurrency domain; tasks within the block execute in parallel                                           |
| **Spawn loop**      | `spawn for x in xs { ... }`     | Data parallelism; the loop body executes in parallel across all elements                                                        |
| **Spawn value**     | No independent handle (RFC-024) | No `Async(T)`/future handle; the caller synchronously blocks while waiting for the result                                       |
| **Spawn graph**     | Expression-local DAG (RFC-024)  | The stage where spawning occurs; a dependency graph is built **only within a spawn expression**, with no whole-program analysis |
| **Spawn scheduler** | Runtime task scheduler          | The intelligent hub that coordinates all things so they can proceed in parallel at the right time                               |

> **See also**:
> [RFC-024 Concurrency Runtime Semantics Based on spawn](../rfc/accepted/024-concurrency-model.md)
> (for the orthogonal syntax, see [RFC-032](../rfc/review/032-spawn-unified-expression.md))

```yaoxiang
# === Spawn function ===
# Function marked with spawn
fetch_data: (url: String) -> JSON spawn = {
    return HTTP.get(url).json()
}

# === Spawn block ===
# Expressions inside spawn { } are forced to execute in parallel
compute_all: () -> (Int, Int, Int) spawn = {
    (a, b, c) = spawn {
        heavy_calc(1),    # Task 1
        heavy_calc(2),    # Task 2
        another_calc(3)   # Task 3
    }
    return (a, b, c)
}

# === Explicit spawn + synchronous wait ===
main: () -> Void = {
    # Parallelization points must be explicitly marked: RFC-024 does not perform whole-program automatic parallelism
    (users, posts) = spawn {
        fetch_data("https://api.example.com/users"),
        fetch_data("https://api.example.com/posts")
    }

    # Evaluating a spawn expression blocks synchronously and yields the result directly (no future handle)
    print(users.length + posts.length)
}
```

**Thread safety**:

```yaoxiang
# The ref keyword handles thread safety automatically (the compiler automatically selects Rc/Arc)
main: () -> Void = {
    counter = ref SafeCounter(0)

    # Shared across tasks: the compiler automatically selects Arc
    spawn {
        counter.increment()
    }
    spawn {
        counter.increment()
    }
}
```

**Technical documentation**:

- See
  [RFC-024 Concurrency Runtime Semantics Based on spawn](../rfc/accepted/024-concurrency-model.md)

**Innovation value**: the cognitive burden of asynchronous programming is reduced to zero, code
readability is exactly the same as synchronous code, and high-performance parallel execution
efficiency is gained at the same time.

### 3.5 Innovation Five: Value-Dependent Types (RFC-011)

> **Status**: Under design, partially implemented

Types can depend on values, enabling truly type-driven development.

```yaoxiang
# Matrix type: dimensions are determined at compile time
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows),
}

# Compile-time computation: factorial(3) = 6
arr: Array(Int, factorial(3)) = Array(Int, 6)()

# Compile-time dimension validation
identity_3x3: Matrix(Float, 3, 3) = identity(Float, 3)(3)
# multiply(matrix_2x3, matrix_4x2)  # Compile error: dimension mismatch
```

**Innovation value**: more errors are caught at compile time, enabling more precise type guarantees.

### 3.6 Innovation Six: Minimal Keyword Design

YaoXiang defines only 17 core keywords, far fewer than mainstream languages:

```
use    spawn  ref
mut    if     else   match
while  for    return break
continue as    in    unsafe
and    or
```

| Language   | Number of keywords |
| ---------- | ------------------ |
| YaoXiang   | **17**             |
| Rust       | 51+                |
| Python     | 35                 |
| TypeScript | 64+                |
| Go         | 25                 |

> **About `pub`**: Under [RFC-029 Module Semantics](../rfc/accepted/029-module-semantics.md), the
> language **does not introduce any visibility mechanism**—there is no `pub`, no `private`, and no
> `export`. RFC-029g removed this keyword entirely: `pub` is now an ordinary identifier (the old
> form `pub x = 1` reports E1001), and the keyword list went from 18 to 17.

**Innovation value**: a lower memory burden, a more consistent syntactic style, and a grammatical
structure that is easier to parse.

---

## 4. Preliminary Syntax Preview

The following code examples showcase the character of the YaoXiang language and help you quickly
experience its design aesthetic.

### 4.1 Hello World

```yaoxiang
# hello.yx

main: () -> Void = {
    print("Hello, YaoXiang!")
}
```

### 4.2 Type Definitions and Functions

```yaoxiang
# Unified type syntax: name: type = value

# Record type
Point: Type = { x: Float, y: Float }

# Generic type
Option: (T: Type) -> Type = {
    some: (T) -> Self,
    none: () -> Self,
}

# Interface type (a record whose fields are all functions)
Serializable: Type = {
    serialize: () -> String,
}

# Function definition
add: (a: Int, b: Int) -> Int = a + b

# Generic function
identity: (T: Type) -> ((x: T) -> T) = x

# Multiline function
fact: (n: Int) -> Int = {
    if n == 0 { return 1 }
    return n * fact(n - 1)
}
```

### 4.3 Pattern Matching

```yaoxiang
# Pattern matching
classify: (n: Int) -> String = {
    return match n {
        0 -> "zero",
        1 -> "one",
        _ if n < 0 -> "negative",
        _ -> "positive",
    }
}

# Destructuring pattern
Point: Type = { x: Float, y: Float }
match point {
    Point(0.0, 0.0) -> "origin",
    Point(x, y) -> "point at (${x}, ${y})",
}
```

### 4.4 Ownership Model (RFC-009 v9)

```yaoxiang
Point: Type = { x: Float, y: Float }

# Move by default (zero-copy)
p1 = Point(1.0, 2.0)
p2 = p1              # Move; p1 can no longer be read

# &T / &mut T tokens (zero overhead at compile time)
p2.print()           # The compiler automatically creates an &Point token
p2.shift(1.0, 1.0)  # The compiler automatically creates an &mut Point token

# ref: shared ownership (the compiler automatically selects Rc/Arc)
shared = ref p2      # Shared across scopes

# clone(): explicit deep copy
backup = p2.clone()

# unsafe + raw pointers: system-level
unsafe {
    ptr: *Point = &p2
    (*ptr).x = 0.0
}
```

**Ownership gradient**:

```
&T / &mut T    Move       ref        clone()    unsafe
    |             |          |           |          |
借用令牌默认共享持有深拷贝裸指针
零成本零拷贝自动Rc/Arc   显式系统级
```

### 4.5 Error Handling

```yaoxiang
# Result type
Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Self,
    err: (E) -> Self,
}

divide: (a: Float, b: Float) -> Result(Float, String) = {
    if b == 0.0 {
        return Result.err("Division by zero")
    }
    return Result.ok(a / b)
}

# Handling with match
result = divide(10.0, 2.0)
match result {
    Result.ok(value) -> print(value),
    Result.err(msg) -> print("Error: ${msg}"),
}
```

### 4.6 Concurrent Programming (Spawn Model)

```yaoxiang
# Function marked with spawn
fetch_api: (url: String) -> JSON spawn = {
    response = HTTP.get(url)
    return JSON.parse(response.body)
}

# Concurrent construction block: explicit parallelism
process_all: () -> (JSON, JSON, JSON) spawn = {
    (a, b, c) = spawn {
        fetch_api("https://api1.com/data"),
        fetch_api("https://api2.com/data"),
        fetch_api("https://api3.com/data")
    }
    return (a, b, c)
}
```

---

## 5. Roadmap and Open Items

### 5.1 Decided Design Decisions

The following decisions have been fully discussed and reviewed and are **no longer open to
changes**:

| Module                | Decision                         | Description                                                                                                                                       |
| --------------------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Type system**       | Everything is a type             | Values, functions, modules, and generics are all types                                                                                            |
| **Type syntax**       | Unified `name: type = value`     | A single declaration form covers every case, and `Type` is the only meta type keyword                                                             |
| **Keywords**          | 18 core keywords                 | Excludes `type`/`fn`/`struct`/`enum`/`trait`/`impl`                                                                                               |
| **Function syntax**   | Signature + expression           | `name: (params) -> ReturnType = body`                                                                                                             |
| **Method binding**    | RFC-004 curried binding          | `Type.method = function[position]`                                                                                                                |
| **Async model**       | Spawn model                      | `spawn` explicitly marks parallelization points; ordinary code executes sequentially, and DAG analysis is confined to spawn expressions (RFC-024) |
| **Memory management** | Ownership model (RFC-009 v9)     | Move + &T/&mut T tokens + ref + clone + unsafe, with no GC                                                                                        |
| **File as module**    | Module system                    | Every `.yx` file is a module                                                                                                                      |
| **Main function**     | `main: () -> Void`               | Program entry point                                                                                                                               |
| **Thread safety**     | ref automatically selects Rc/Arc | Compiler escape analysis, transparent to users                                                                                                    |

### 5.3 Implementation Roadmap

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              YaoXiang 实现路线图（示例）                             │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  v0.1: Rust 解释器 ────────→ v0.5: Rust 编译器 ────────→ v1.0: Rust AOT    │
│        ✅ 已完成                    │ (当前阶段)               编译器          │
│                                      │                                      │
│                                      ▼                                      │
│  v0.6: YaoXiang 解释器 ←─────── v1.0: YaoXiang JIT 编译器 ←──── v2.0:      │
│        （自举）                     （自举）                      YaoXiang AOT │
│                                                                              │
└─────────────────────────────────────────────────────────────────────────────┘
```

## 6. How to Contribute

YaoXiang is a language born in the community, grown by the community, and dedicated to serving the
community. We sincerely invite every developer who loves programming language design to join this
journey of exploration.

### 6.1 Design Discussions

**Who should participate**: programming language theory researchers, type system enthusiasts, and
language design enthusiasts

**How to participate**:

- **GitHub Discussions**: participate in discussions in the “Language Design” category
- **Design proposals (RFCs)**: submit design documents for new features, following the templates
  under the `rfcs/` directory
- **Syntax reviews**: propose improvements to existing syntax designs or identify potential problems

| **Current hot topics**: | | | | - Macro system design and implementation | | - Interface type
mechanism | | - Error-handling syntax optimization | | - Standard library API design |

**Submit a design proposal**:

1. Create a new file in the `rfcs/` directory
2. Complete the RFC template (motivation, detailed design, pros and cons analysis, alternatives)
3. Open a Pull Request for community review
4. Merge or reject the proposal after review by the core team

### 6.2 Compiler Implementation

**Who should participate**: compiler developers, systems programmers, and performance optimization
experts

**Current implementation priorities** (in priority order):

| Priority | Module                | Description                                      | Difficulty     |
| -------- | --------------------- | ------------------------------------------------ | -------------- |
| P0       | **Bytecode VM**       | Improve VM instructions and optimize performance | Medium         |
| P0       | **Runtime memory**    | GC implementation and memory allocator           | High           |
| P0       | **Async runtime**     | Full implementation of the spawn model           | High           |
| P1       | Standard library      | IO, String, List, Concurrent                     | Medium         |
| P1       | JIT compiler          | Cranelift integration                            | High           |
| P2       | AOT compiler          | LLVM/ Cranelift backend                          | High           |
| P3       | Self-hosting compiler | Rewrite in YaoXiang                              | Extremely high |

**Technology stack**:

- **Implementation language**: Rust (current phase)
- **Code generation**: Cranelift or LLVM
- **Build tool**: Cargo
- **Test framework**: Rust `#[test]` + `cargo nextest`

**How to begin contributing**:

1. Read `docs/YaoXiang-implementation-plan.md` to understand the architecture
2. Choose a module of interest under the `src/` directory
3. Read the test requirements under `tests/unit/`
4. Before submitting code, ensure that `cargo fmt` and `cargo clippy` pass

### 6.3 Toolchain Development

**Who should participate**: IDE plugin developers, toolchain enthusiasts, and productivity-tool
enthusiasts

**Tools that need to be developed**:

| Tool                     | Status         | Description                                  |
| ------------------------ | -------------- | -------------------------------------------- |
| **LSP server**           | ⏳ Not started | Language Server Protocol support             |
| **Debugger integration** | ⏳ Not started | GDB/LLDB integration                         |
| **Formatter**            | ⏳ Not started | `yx format`                                  |
| **Package manager**      | ⏳ Not started | Dependency management and version resolution |
| **Package registry**     | ⏳ Not started | Central or decentralized repository          |
| **REPL**                 | ⏳ Not started | Interactive interpreter                      |
| **Benchmarking tools**   | ⏳ Not started | Performance analysis                         |
| **VS Code extension**    | ⏳ Not started | Syntax highlighting, completion, debugging   |
| **Vim/Neovim extension** | ⏳ Not started | Syntax highlighting and LSP client           |

**Project structure reference**:

```
yaoxiang/
├── src/
│   ├── tools/                    # Toolchain
│   │   ├── lsp/                  # LSP server
│   │   ├── fmt/                  # Formatter
│   │   ├── repl/                 # REPL
│   │   └── benchmark/            # Benchmarks
│   └── ...
├── extensions/                   # Editor extensions
│   ├── vscode/                   # VS Code
│   └── vim/                      # Vim/Neovim
```

### 6.4 Standard Library Development

**Who should participate**: library developers, API designers, and domain experts

**Planned standard library modules**:

| Module           | Priority | Description                          |
| ---------------- | -------- | ------------------------------------ |
| `std.io`         | P0       | File I/O and console input/output    |
| `std.string`     | P0       | String operations and formatting     |
| `std.list`       | P0       | List/array operations                |
| `std.dict`       | P0       | Dictionaries/hash tables             |
| `std.math`       | P0       | Mathematical functions and constants |
| `std.time`       | P1       | Date and time operations             |
| `std.net`        | P1       | Network programming and HTTP         |
| `std.concurrent` | P1       | Concurrency primitives and channels  |
| `std.crypto`     | P2       | Cryptographic hashing and signatures |
| `std.json`       | P1       | JSON parsing/generation              |
| `std.regex`      | P2       | Regular expressions                  |
| `std.database`   | P3       | Database connections                 |
| `std.gui`        | P3       | Graphical user interface (long-term) |

**Design principles**:

- Consistency: functions with the same purpose should have consistent names and behavior
- Simplicity: APIs should be intuitive and easy to use, avoiding overengineering
- Performance: standard library functions should be efficient, avoiding unnecessary copies
- Testability: every function should have corresponding unit tests

### 6.5 Documentation and Tutorials

**Who should participate**: technical writers, educators, and community managers

**Documentation that needs contributions**:

| Document               | Status         | Description                              |
| ---------------------- | -------------- | ---------------------------------------- |
| Quick Start            | ✅ Complete    | 5-minute getting started guide           |
| Language Guide         | ✅ Complete    | Systematic introduction to core concepts |
| Language Specification | ✅ Complete    | Complete syntax and semantic definitions |
| Implementation Plan    | ✅ Complete    | Compiler implementation details          |
| API Documentation      | ⏳ Not started | Standard library API reference           |
| Tutorials              | ⏳ Not started | Advanced tutorials and best practices    |
| Blog                   | ⏳ Not started | Technical articles and design stories    |
| Translations           | ⏳ Not started | Multilingual support                     |

### 6.6 Community Development

**Who should participate**: community managers, event organizers, and evangelists

**Community activities**:

- Regular online Meetup (once a month)
- Design and implementation discussion (once a week)
- Code contribution Sprint (once a quarter)
- In-person meetups and conference talks

**Communication channels**:

- GitHub Discussions: technical discussions
- GitHub Issues: issue reports and feature requests
- Discord/Slack: real-time communication
- Twitter/X: project updates
- Blog: in-depth articles

### 6.7 Contribution Guide

**How to begin contributing**:

1. **Understand the project**: read the README and design documentation
2. **Choose a direction**: select a contribution area based on your interests
3. **Set up your environment**: Rust 1.75+, cargo, git
4. **Find a task**: look for issues with the `good first issue` label on GitHub Issues
5. **Submit a PR**: follow the contribution guidelines and write tests
6. **Participate in reviews**: review other people’s code and join discussions

**Contribution guidelines**:

```bash
# Commit message format
<type>(<scope>): <subject>

# Types
feat: 新功能
fix: Bug 修复
docs: 文档更新
style: 代码格式（不影响功能）
refactor: 重构
perf: 性能优化
test: 测试
chore: 构建工具或辅助工具

# Example
feat(typecheck): add generic type inference
fix(parser): fix infinite loop on invalid input
docs(readme): update installation instructions
```

**Code style**:

- Follow the `rustfmt.toml` conventions
- Ensure `cargo clippy` produces no warnings
- Write the necessary unit tests
- Update the relevant documentation

---

## Appendix A: Language Quick Reference

### A.1 Keywords

| Keyword                 | Purpose                                                                    |
| ----------------------- | -------------------------------------------------------------------------- |
| ~~`pub`~~               | Removed (RFC-029g)—no longer a keyword; reverted to an ordinary identifier |
| `use`                   | Import modules                                                             |
| `spawn`                 | Spawn marker                                                               |
| `ref`                   | Shared ownership (the compiler automatically selects Rc/Arc)               |
| `mut`                   | Mutable variable                                                           |
| `if/else if/else`       | Conditional branching                                                      |
| `match`                 | Pattern matching                                                           |
| `while/for`             | Loops                                                                      |
| `return/break/continue` | Control flow                                                               |
| `as`                    | Type conversion                                                            |
| `in`                    | Membership testing/list comprehension                                      |
| `unsafe`                | unsafe code block (raw pointers)                                           |
| `and`                   | Logical AND                                                                |
| `or`                    | Logical OR                                                                 |

> **Note**: `Type`, `true`, `false`, `void`, and similar terms are reserved words, not keywords. The
> `type` keyword was removed in RFC-010, and the unified `name: Type = value` syntax is used
> instead.

### A.3 Primitive Types

| Type     | Description           | Default size |
| -------- | --------------------- | ------------ |
| `Void`   | Null value            | 0 bytes      |
| `Bool`   | Boolean value         | 1 byte       |
| `Int`    | Signed integer        | 8 bytes      |
| `Uint`   | Unsigned integer      | 8 bytes      |
| `Float`  | Floating-point number | 8 bytes      |
| `String` | UTF-8 string          | Variable     |
| `Char`   | Unicode character     | 4 bytes      |
| `Bytes`  | Raw bytes             | Variable     |

### A.4 Operator Precedence

| Precedence | Operator                    | Associativity |
| ---------- | --------------------------- | ------------- |
| 1          | `()` `[]` `.` `?`           | Left to right |
| 2          | `as`                        | Left to right |
| 3          | Unary prefix `!` `-` `+`    | Right to left |
| 4          | `*` `/` `%`                 | Left to right |
| 5          | `+` `-`                     | Left to right |
| 6          | `..`                        | Left to right |
| 7          | `<<` `>>`                   | Left to right |
| 8          | `&` `\|` `^`                | Left to right |
| 9          | `==` `!=` `<` `>` `<=` `>=` | Left to right |
| 10         | `and` `or`                  | Left to right |
| 11         | `if...else`                 | Right to left |
| 12         | `=` `+=` `-=` `*=` `/=`     | Right to left |

> Unary prefix operators (`!` `-` `+`) bind tightly and have higher precedence than all binary
> operators (Zig-style; see SPEC §2.2).

---

## Appendix B: Design Inspiration

YaoXiang’s design draws on the excellent ideas of the following languages and projects:

| Source                       | Inspiration                                                                             |
| ---------------------------- | --------------------------------------------------------------------------------------- |
| **Rust**                     | Ownership model, zero-cost abstractions, type system                                    |
| **Python**                   | Syntactic style, readability, list comprehensions                                       |
| **Idris/Agda**               | Dependent types, type-driven development                                                |
| **Curry-Howard isomorphism** | Types are propositions, programs are proofs, a unified theory of type systems and logic |
| **TypeScript**               | Type annotations, runtime types                                                         |
| **MoonBit**                  | AI-friendly design, concise syntax                                                      |
| **Haskell**                  | Purely functional programming, pattern matching                                         |
| **OCaml**                    | Type inference, variant types                                                           |

---

## Appendix C: Frequently Asked Questions

**Q: What advantages does YaoXiang have over Rust?**

A: YaoXiang retains Rust’s memory safety and zero-cost abstractions while adopting simpler syntax
and a lower cognitive burden. **The spawn model** is simpler than Rust’s `async/await`—only a single
`spawn` marker is required, with no need to manually manage Future and Pin. “All things move
together, and I observe their return” makes concurrent programming as intuitive as describing the
laws of nature. **The ownership model** (RFC-009 v9) replaces lifetime annotations with Move +
&T/&mut T tokens and replaces the borrow checker with type attributes (Dup/Linear). Unified type
syntax eliminates the conceptual fragmentation of `enum`/`struct`/`trait`/`impl`.

**Q: What kinds of development is YaoXiang suitable for?**

A: Systems programming, application development, web services, scripting tools, and AI-assisted
programming. The goal is to become a general-purpose programming language.

**Q: Why choose 4-space indentation?**

A: Four spaces provide clear visual separation between code blocks and reduce the confusion caused
by nesting depth. This is a carefully considered “AI-friendly” design decision.

**Q: When will version 1.0 be released?**

A: The v1.0 goal is production readiness. The release date depends on implementation progress; the
current version number is determined by the `Cargo.toml` file in the repository root.

**Q: How can I contact the core team?**

A: Through GitHub Discussions or the Discord community channel. Core team members respond regularly.

---

> **Last updated**: 2026-10-02
>
> **Document version**: v2.0.0
>
> **License**: MIT

---

> “As yao and xiang change, all things come into being. As types evolve, programs take form.”
>
> May you join us on YaoXiang’s design journey.

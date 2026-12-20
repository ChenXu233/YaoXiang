# Concurrency Model Specification

> **Status**: Formal specification. Based on RFC-024 (Concurrency Model), RFC-009 (Ownership Model),
> and RFC-008 (Runtime Architecture).

This document defines the concurrency model specification for the YaoXiang programming language,
including `{}` block semantics, the `spawn` concurrency primitive, ownership interactions, error
handling, and resource types.

**Core design—one primitive, one rule**:

```
spawn { ... }        ← 唯一并行原语
直接子赋值创建任务    ← 唯一规则
同步阻塞等待结果      ← 唯一行为
```

---

## Chapter 1: Overview

### 1.1 Nature of `{}` Blocks

In YaoXiang, `{}` is a **dependency-driven unit of computation**.

| Attribute         | Description                                                                                                                                    |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Dependency-driven | When the block executes, it checks whether all its internal variables are ready; if so, it executes immediately, otherwise it blocks and waits |
| Execution timing  | Determined by dependencies, independently of whether execution is “immediate” or “delayed”                                                     |
| Return value      | The value of the block is provided by its trailing expression; `return` is used to exit a function early                                       |
| Unified syntax    | The semantics are identical whether the block appears in a function body, a variable initializer, or after `spawn`                             |
| Scope isolation   | Variables are strictly confined to the inside of `{}` and do not leak into the outer scope                                                     |

```yaoxiang
// Dependency-driven example
x = compute_x()        // x is ready
y = compute_y()        // y is ready
result = {
    // Depends on x and y; executes immediately once both are ready
    x + y
}
```

### 1.2 Return Rules

| Form                      | Return value                                                  | Description                 |
| ------------------------- | ------------------------------------------------------------- | --------------------------- |
| `= expr` (without braces) | Directly provides the value of `expr`                         | The expression is the value |
| `= { ... }` (with braces) | The trailing expression's value; an empty block yields `Void` | `return` exits early        |

```yaoxiang
// Expression form
add: (a: Int, b: Int) -> Int = a + b

// Block form: the trailing expression provides the result; return exits early
process: (data: Data) -> Result(Data, Error) = {
    validated = validate(data)?
    Result(Data, Error).ok(transform(validated))
}

// Block that returns Void
log: (message: String) -> Void = {
    print(message)
}
```

### 1.3 spawn Block Semantics

`spawn { ... }` is the **only parallel primitive** in YaoXiang.

**Core rules**:

- Direct child assignments of a spawn block create parallel tasks
- Assignments inside nested `{}` blocks do not count as independent tasks
- The entire spawn block blocks synchronously, waiting for all tasks to complete before returning a
  result
- There are no callbacks, `await`, or annotations

```yaoxiang
// Two tasks execute in parallel
(a, b) = spawn {
    fetch("url1"),      // Task 1
    fetch("url2")       // Task 2
}
// Continue after both have completed
```

### 1.4 User Mental Model

> The ordinary code you write executes sequentially. When you want several things to happen
> together, put them in a `spawn { ... }` block. Every direct assignment in the block starts
> immediately (in parallel), and the results you need are waited for automatically. The entire block
> waits for everything to finish, then gives you the final result. No callbacks, no `await`, no
> strange annotations.

---

## Chapter 2: Syntax and Semantics

### 2.1 Ordinary Code

Ordinary code outside a spawn block executes **sequentially**.

```yaoxiang
a = compute_a()     // Executes first
b = compute_b(a)    // Depends on a; executes after a completes
c = compute_c(b)    // Depends on b; executes after b completes
```

### 2.2 spawn Blocks

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' SpawnBody '}'
SpawnBody   ::= Assignment (',' Assignment)*
```

**Semantics**:

1. Direct child assignments within a spawn block execute in parallel as independent tasks
2. Each task's result is bound to the corresponding pattern variable
3. The entire block blocks until all tasks have completed
4. A tuple containing all results is returned

```yaoxiang
// Single task
result = spawn {
    fetch("url")
}

// Multiple tasks
(a, b, c) = spawn {
    fetch("url1"),
    fetch("url2"),
    fetch("url3")
}
```

### 2.3 spawn in Function Bodies

A function body is itself a `{}` block, so `spawn` can be used within it.

```yaoxiang
fetch_and_parse: (urls: List(String)) -> List(Data) = {
    results = spawn for url in urls {
        parsed = parse(fetch(url))
    }
    return results
}
```

### 2.4 spawn in Loops

```
SpawnFor    ::= Identifier '=' 'spawn' 'for' Identifier 'in' Expr '{' Assignment '}'
```

**Semantics**: A data-parallel loop, with each iteration running as an independent task.

```yaoxiang
// Process each element in the list in parallel
results = spawn for item in items {
    result = process(item)
}
```

> **Note**: The loop body of `spawn for` is an independent task and does not support mutable state
> shared across iterations. To aggregate results, use `spawn for` to collect the results and then
> process them externally.

```yaoxiang
// Correct: aggregate externally after parallel processing
transformed = spawn for item in items {
    result = transform(item)
}
total = sum(transformed)   // Sequential aggregation
```

### 2.5 Nested spawn

Spawn blocks can be nested, and an inner spawn creates a new concurrency domain.

```yaoxiang
(a, b) = spawn {
    x = spawn {
        fetch("url1"),
        fetch("url2")
    },
    y = compute(x)
}
```

Only the direct child assignments of the inner spawn are tasks; the outer spawn does not penetrate
into the inner block.

---

## Chapter 3: Interaction with the Ownership Model

### 3.1 Move Semantics

Move is YaoXiang's default semantics (zero-copy). Once a variable enters a spawn block, it cannot be
used outside.

```yaoxiang
data = load_data()
result = spawn {
    process(data)   // Ownership of data is moved into the spawn block
}
// data is unavailable here (the move has occurred)
```

### 3.2 Borrowing Tokens

`&T` and `&mut T` are zero-sized compile-time permission proofs and **cannot cross task
boundaries**. This is not a special rule—the token is a compile-time permission proof; use `ref` for
cross-task sharing.

```yaoxiang
data = load_data()

// Compilation error: borrowing tokens cannot cross task boundaries
result = spawn {
    process(&data)   // Error! &T cannot be passed across task boundaries
}
```

**Token type properties**:

| Token    | Primary semantics                                                                                       | Secondary properties                                                                                   |
| -------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `&T`     | **Freeze the source data**—while a ReadToken is alive, no WriteToken(T) can be obtained                 | Zero-sized and copyable (Dup)—multiple read-only copies are inherently safe under the freeze guarantee |
| `&mut T` | **Exclusive read/write access**—while a WriteToken is alive, no other token (read or write) can coexist | Zero-sized and linear (non-Dup)—copying is meaningless under exclusive access                          |

> **Causal order**: Dup for a ReadToken is a consequence of the freeze guarantee, not the other way
> around. Data is frozen (mutation is impossible) → multiple read-only views are safe → Dup can be
> implemented. Treating Dup as the definition and conflict checking as a patch reverses the
> causality.

### 3.3 ref Sharing

`ref` is the only way to share across scopes. The compiler automatically selects `Rc` (single-task)
or `Arc` (cross-task).

```yaoxiang
data = load_data()
shared = ref data       // The compiler automatically selects Rc or Arc

result = spawn {
    process_a(shared),  // Shared reference
    process_b(shared)   // Shared reference
}
```

**Compiler selection strategy**:

| Condition                                                          | Selection | Reason                          |
| ------------------------------------------------------------------ | --------- | ------------------------------- |
| Default (when safety cannot be proven)                             | `Arc`     | Safety first; avoids data races |
| The compiler can prove that data is used only within a single task | `Rc`      | No atomic-operation overhead    |

**`ref` vs. borrowing tokens**:

|              | `&T` / `&mut T`                 | `ref`                                             |
| ------------ | ------------------------------- | ------------------------------------------------- |
| What it does | Look at or modify in place      | Shared ownership                                  |
| Cost         | Zero overhead (zero-sized type) | Rc or Arc (compiler-selected)                     |
| Across tasks | Not possible                    | Possible (the compiler automatically selects Arc) |

### 3.4 Closures and Captures

**Closures do not implicitly capture variables from the enclosing scope** (RFC-009 2026-06-16
decision, SPEC §12.3). A lambda uses only explicit parameters and its own local variables. When it
needs data from the enclosing scope, pass that data in explicitly or capture it at the creation
point through currying. The compilation error code for implicit capture is E1001.

> Why this is prohibited: the enclosing scope at a closure's definition site may no longer be alive
> after the closure escapes, and an implicitly captured reference cannot be guaranteed to remain
> alive. A value captured through currying is evaluated at the creation point (where the call-site
> scope is alive), making it safe with no hidden overhead.

```yaoxiang
data = load_data()
fn = (x: Int) -> Int = data.value + x   // ❌ Compilation error E1001: implicit capture of data
```

```yaoxiang
// ✅ Correct approach 1: pass the value as an explicit argument
add: (data: Data, x: Int) -> Int = data.value + x

// ✅ Correct approach 2: capture through currying (the context is fixed at the creation point; the closure only consumes parameters)
mk: (data: Data) -> (x: Int) -> Int = (data) => (x) => data.value + x
```

**Sharing within `spawn`**: To share across tasks, explicitly share ownership using `ref` (RFC-024):

```yaoxiang
data = load_data()
shared = ref data

result = spawn {
    ((x: Int) -> Int = shared.value + x)(1),
    ((x: Int) -> Int = shared.value + x)(2)
}
```

**There is no `spawn while` construct**: after `spawn`, only `for` or `{` may follow (the
`parse_spawn` function in `src/frontend/core/parser/pratt/nud.rs:117-136` dispatches only `KwFor` →
`parse_spawn_for` and `LBrace` → `parse_spawn_block`), and the AST contains only two variants:
`Expr::Spawn` (block) and `Expr::SpawnFor` (data-parallel loop,
`src/frontend/core/parser/ast.rs:68-72`). To repeat conditionally in a concurrent context, write an
ordinary `while` loop.

The iteration variable of `spawn for` is mutable by default; the binding may be reassigned within
the loop body only when written as `spawn for mut x in items` (the `var_mut` field in
`src/frontend/core/parser/ast.rs:71`; `src/frontend/core/typecheck/layers/ownership.rs:1660-1671`
registers mutability accordingly).

---

## Chapter 4: Error Handling

### 4.1 The `?` Operator

The `?` operator is used for explicit error propagation and has the same semantics as Rust.

```yaoxiang
read_file: (path: FilePath) -> Result(String, IoError) = {
    content = open(path)?      // If an error occurs, propagate it immediately
    return content.read_all()
}
```

### 4.2 Error Propagation Within spawn Blocks

**Rules**:

1. Wait for all tasks to complete, even if some tasks have already failed
2. Propagate the first error encountered
3. Use `?` to explicitly mark error-propagation points

```yaoxiang
(a, b) = spawn {
    fetch("url1")?,     // May fail
    fetch("url2")?      // May fail
}
// If any task fails, the entire spawn block propagates the first error
```

### 4.3 Error Types

**Automatically generated**: The compiler automatically generates a union error type.

```yaoxiang
// The compiler infers the error type as HttpError | IoError
(a, b) = spawn {
    fetch("url"),           // May raise HttpError
    read_file("data.txt")  // May raise IoError
}
```

**Manual override**: Users may manually define a unified error type. Note that `Result` **does not
have `map_err`** (`map_err` is absent from the 8 exports in `src/std/result.rs:71-126`, and
`result.map_err(...)` reports `E1042`), so before using `?`, you must manually move the upstream
error into an `AppError` variant:

```
AppError: Type = {
    Http: (http_error: HttpError) -> AppError,
    Io: (io_error: IoError) -> AppError,
    Parse: (parse_error: ParseError) -> AppError
}

// Conceptual form (map_err is unavailable; use match to transfer the value explicitly)
process: (url: String, path: FilePath) -> Result(Data, AppError) = {
    fetched = match fetch(url) {
        ok(v) -> v
        err(e) -> return AppError.Http(e)
    }
    content = match read_file(path) {
        ok(v) -> v
        err(e) -> return AppError.Io(e)
    }
    return parse(fetched + content)
}
```

---

## Chapter 5: Resource Types and Side Effects

### 5.1 Built-in Resource Types

| Resource type | Description         | Compiler behavior                                              |
| ------------- | ------------------- | -------------------------------------------------------------- |
| `FilePath`    | Filesystem path     | Operations on the same path are automatically serialized       |
| `HttpUrl`     | HTTP endpoint       | Operations on the same URL are automatically serialized        |
| `DBUrl`       | Database connection | Operations on the same connection are automatically serialized |
| `Console`     | Standard output     | All Console operations are automatically serialized            |

```yaoxiang
// Operations on the same file are automatically serialized
(a, b) = spawn {
    read_file("data.txt"),      // Executes first
    write_file("data.txt", x)   // Waits for the read to complete
}
```

### 5.2 User-Defined Resource Types

User-defined resource types must be explicitly marked.

```yaoxiang
Database: Type = {
    connection_string: String,
    query: (db: Database, sql: String) -> Result(Rows, DbError)
}
```

### 5.3 Side-Effect Tracking

The compiler tracks the use of resource types to ensure concurrency safety.

```yaoxiang
// Compiler warning: Console operations may interleave
spawn {
    print("Hello"),     // May interleave with the next line
    print("World")
}

// Correct: explicitly serial
spawn {
    print("Hello\nWorld")
}
```

---

## Chapter 6: Compiler Behavior

### 6.1 DAG Analysis

At compile time, the compiler analyzes the dependencies within a spawn block (the DAG) to determine:

1. Which expressions can execute in parallel
2. Which expressions must execute serially
3. How to allocate tasks

```yaoxiang
(a, b, c) = spawn {
    x = fetch("url1"),      // Task 1
    y = fetch("url2"),      // Task 2 (parallel to Task 1)
    z = process(x, y)       // Task 3 (depends on x and y; must wait)
}
```

### 6.2 Rc/Arc Selection (Conservative Strategy)

The compiler adopts a **conservative strategy**, using `Arc` by default to ensure thread safety:

- **Default to `Arc`**: When the compiler cannot determine whether `ref` is used only within a
  single task, it conservatively selects `Arc`
- **Downgrade to `Rc`**: The compiler downgrades to `Rc` only when DAG analysis can **prove** that
  the data will definitely not be shared across tasks
- **Rather be slow than wrong**: The additional overhead of `Arc` is far smaller than the risk of a
  data race

### 6.3 No-Parallelism Warning

If the tasks within a spawn block have no actual opportunity for parallelism, the compiler emits a
warning.

```yaoxiang
// Compiler warning: no opportunity for parallelism
result = spawn {
    a = fetch("url")    // Only task
}
// Recommendation: use ordinary code directly
result = fetch("url")
```

### 6.4 Resource Conflict Detection

The compiler detects potential conflicts between resource types.

```yaoxiang
// Compilation error: concurrent writes to the same file
spawn {
    write_file("data.txt", "a"),
    write_file("data.txt", "b")  // Error!
}
```

---

## Chapter 7: Runtime Layering

The compilation stages are exactly the same; the only difference is the runtime execution method
(RFC-008).

| Layer            | spawn support | DAG analysis                        | Use cases                                     |
| ---------------- | ------------- | ----------------------------------- | --------------------------------------------- |
| Embedded Runtime | ❌            | None                                | WASM, game scripts, rule engines              |
| Standard Runtime | ✅            | Within spawn blocks                 | Web services, data pipelines                  |
| Full Runtime     | ✅            | Within spawn blocks + work stealing | Scientific computing, large-scale parallelism |

**Embedded Runtime**: An immediate executor with no spawn support, offering high performance with
low overhead.

**Standard Runtime**: Supports `spawn {}` blocks and performs DAG analysis and automatic concurrency
within spawn blocks. `num_workers=1` means single-threaded mode.

**Full Runtime**: Standard + WorkStealer load balancing.

---

## Appendix: Grammar Quick Reference

### A.1 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' SpawnBody '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' Identifier 'in' Expr '{' Assignment '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
SpawnBody   ::= Assignment (',' Assignment)*
```

### A.2 Error Handling

```
Expr '?'              // Error propagation (Result type)
```

### A.3 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

### A.4 Resource Type Markers

```
ResourceDecl ::= Identifier ':' 'Type' '=' RecordType
```

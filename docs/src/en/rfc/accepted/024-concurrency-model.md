---
title: 'RFC-024: spawn-Based Concurrent Runtime Semantics'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-05'
updated:
  '2026-07-05 (RFC sync check: implementation progress ~85%, core runtime and frontend analysis
  complete)'

issue: '#89'
---

# RFC-024: spawn-Based Concurrent Runtime Semantics

> **This document defines the runtime behavioral semantics of `spawn`.** Syntactic orthogonality,
> AST/IR refactoring, and type system extensions are covered in
> [RFC-032](../review/032-spawn-unified-expression.md).
>
> The two RFCs jointly define `spawn`: 024 answers "what to do," while 032 answers "how to represent
> it."

> **References**:
>
> - [Concurrency Model Specification](../../reference/language-spec/concurrency.md)
> - [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](008-runtime-concurrency-model.md)
> - [RFC-009: Ownership Model Design](009-ownership-model.md)
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
> - [RFC-032: Unified spawn Expression Modifier — AST/IR Refactoring](../review/032-spawn-unified-expression.md)

## Abstract

This document defines the **runtime behavioral semantics** of `spawn` in the YaoXiang programming
language: `spawn <expr>` is the only parallelism primitive, can modify any expression, and causes
the caller to block synchronously. The shape of the expression determines task decomposition
granularity, and the runtime schedules tasks according to the GMP model—independent tasks are placed
on a work queue, where workers contend to execute them.

**Core design—one primitive, one set of rules**:

```
spawn <expr>               ← 唯一并行原语
任务拆解由表达式形状决定    ← 唯一规则
同步阻塞等待结果            ← 唯一行为
```

**Eliminated complexity**:

- ❌ No `@block`/`@eager`/`@auto` annotations
- ❌ No `Send`/`Sync` trait
- ❌ No `Mutex`/`RwLock`/`Atomic`
- ❌ No `future`/non-blocking handle
- ❌ No whole-program DAG analysis
- ❌ No function coloring (async/await)

> **User mental model**: The ordinary code you write executes sequentially. When you want several
> things to happen at once, put them inside `spawn <expr>`. There are no callbacks, no `await`, and
> no strange annotations.
>
> **Evolution boundary (explicit structured concurrency convergence)**: Parallelism occurs only at
> explicit concurrency primitives and does not implicitly expand into a whole-program or
> cross-statement DAG. The existing fine-grained decomposition capability based on expression
> dependency graphs within `spawn` blocks enters maintenance freeze, and no new implicit parallelism
> heuristics will be added. Future native backends (LLVM AOT) and standard-library evolution will
> focus primarily on explicit structured concurrency (scoped task groups, explicit parallel
> iterators/channels).

## Design Origins

| Document                                                        | Relationship                                                 |
| --------------------------------------------------------------- | ------------------------------------------------------------ |
| [RFC-001](../deprecated/001-concurrent-model-error-handling.md) | Superseded by this document                                  |
| [RFC-008](008-runtime-concurrency-model.md)                     | Runtime architecture, orthogonal to this document            |
| [RFC-009](009-ownership-model.md)                               | Ownership model, unchanged                                   |
| [RFC-010](010-unified-type-syntax.md)                           | Unified type syntax                                          |
| [RFC-032](../review/032-spawn-unified-expression.md)            | AST/IR refactoring, jointly defines spawn with this document |

## Motivation

### Why Is This Design Needed?

The concurrency models of mainstream languages currently have obvious flaws:

| Language   | Concurrency Model   | Problem                                                  |
| ---------- | ------------------- | -------------------------------------------------------- |
| Rust       | async/await + tokio | Async contagion, function coloring, steep learning curve |
| Go         | goroutine           | No type safety, data races are difficult to detect       |
| Python     | asyncio             | GIL limitations, function coloring                       |
| JavaScript | Promise/async       | Callback hell, function coloring                         |

### Problems with the Old Design (RFC-001)

The three-tier concurrency architecture (L1/L2/L3) proposed by RFC-001 has the following problems:

| Problem                  | Description                                                             |
| ------------------------ | ----------------------------------------------------------------------- |
| Complex mental model     | The three levels of abstraction, L1/L2/L3, increase the learning burden |
| Redundant annotations    | `@block`/`@eager`/`@auto` annotations make code noisy                   |
| High analysis complexity | The compile-time overhead of whole-program DAG analysis is substantial  |
| Complex type constraints | The `Send`/`Sync` trait increases cognitive load                        |
| Uncontrollable           | Automatic concurrency behavior is difficult to predict and debug        |

### Design Goals

1. **Simple**: There is only one parallelism primitive (`spawn`), which can modify any expression
2. **Explicit**: Users know exactly where parallelism occurs and where execution remains sequential
3. **Safe**: Ownership rules extend naturally, with no additional type constraints
4. **Controllable**: There is no implicit concurrency or unexpected parallel behavior
5. **Synchronous**: The caller blocks synchronously, with no callbacks or `await`

---

## Proposal

### 1. Essence of `{}` Blocks: Dependency-Driven Computation Units

In YaoXiang, `{}` is a **dependency-driven computation unit**.

| Attribute             | Description                                                                                                                                     |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Dependency-driven     | When executed, the block checks whether all internal variables are ready. If they are, it executes immediately; otherwise, it blocks and waits. |
| Execution timing      | Determined by dependencies, independently of whether execution is "immediate" or "deferred"                                                     |
| Return value          | Uses `return` to return a value explicitly; without `return`, `Void` is returned by default                                                     |
| Syntactic consistency | The semantics are identical in a function body, a variable initializer, or after `spawn`                                                        |
| Scope isolation       | Variables are strictly confined to `{}` and do not leak into the outer scope                                                                    |

```yaoxiang
// Dependency-driven example
x = compute_x()        // x is ready
y = compute_y()        // y is ready
result = {
    // Depends on x and y; executes immediately once both are ready
    return x + y
}
```

### 2. spawn Expression Semantics

`spawn <expr>` is the **only parallelism primitive** in YaoXiang. It can modify any expression, and
the shape of the expression determines task decomposition granularity.

#### 2.1 Task Creation Rules

| Expression Shape                | Task Decomposition                                               | Synchronous Semantics                    |
| ------------------------------- | ---------------------------------------------------------------- | ---------------------------------------- |
| `spawn { a, b, c }`             | Direct child expressions → N independent tasks                   | Wait for all tasks to complete           |
| `spawn for x in items { body }` | Each iteration → 1 task                                          | Wait for all iterations to complete      |
| `spawn while cond { body }`     | Each iteration → 1 task (condition-driven between iterations)    | Wait until the condition is false        |
| `spawn if c { a } else { b }`   | Evaluate c sequentially; the selected branch as a whole → 1 task | Wait for the selected branch to complete |
| `spawn call(x)`                 | The call itself → 1 task                                         | Wait for the call to complete            |
| `spawn expr` (any expression)   | The expression itself → 1 task                                   | Wait for the expression to complete      |

> **Design rationale**: Why can spawn modify any expression? See
> [RFC-032 §Core Design](../review/032-spawn-unified-expression.md).
>
> **Control-flow orthogonality**: The semantic difference between `spawn <expr>` (spawn first) and
> `<expr> spawn { body }` (spawn last) is detailed in
> [RFC-032 §Control-Flow Orthogonality](../review/032-spawn-unified-expression.md) (core
> definition). The runtime behavior of all reverse-order combinations (`for ... spawn { }` /
> `while ... spawn { }` / `if ... spawn { }`)—error propagation, resource types, and nesting
> rules—inherits the rules in §2.4 / §2.5 / §2.6 of this document.

```yaoxiang
// spawn block: direct child expressions run in parallel
(a, b) = spawn {
    t1 = fetch("url1")   // Direct child expression → parallel task 1
    t2 = fetch("url2")   // Direct child expression → parallel task 2
    return (t1, t2)      // Explicitly return a tuple
}

// spawn for: each iteration runs in parallel
results = spawn for item in items {
    process(item)        // Each iteration → independent task
}

// spawn while: each round runs in parallel
spawn while has_next() {
    step()               // Each iteration → independent task
}

// spawn if: the selected branch as a whole is one task
result = spawn if cond {
    branch_a()
} else {
    branch_b()
}
```

#### 2.2 Scope Isolation

A spawn expression creates an independent scope, and its internal variables do not affect the outer
scope:

```yaoxiang
x = 10
result = spawn {
    x = 20              // This is the local x inside the spawn expression
    compute(x)
}
// x is still 10

result = spawn for item in items {
    item = item + 1     // Iteration-local item; each iteration has an independent copy
    process(item)
}
// The outer item is unaffected
```

The **iteration variable** (the `x` of a `for`) has an independent copy for each iteration and is
automatically destroyed when the iteration ends.

#### 2.3 Ownership Rules

After a variable enters a spawn expression, it cannot be used outside (Move semantics):

```yaoxiang
data = load_data()
result = spawn {
    process(data)       // Ownership of data is moved into the spawn expression
}
// data is unavailable here (move has occurred)
```

If sharing is required across multiple tasks, use `ref`:

```yaoxiang
data = load_data()
shared = ref data       // The compiler automatically chooses Rc or Arc

result = spawn {
    process_a(shared),  // Shared reference
    process_b(shared)   // Shared reference
}
```

**Cross-iteration sharing**: Capture a `ref` in the outer scope to share the same reference across
iterations.

#### 2.4 Error Propagation Rules

##### `spawn { a, b, c }` (Block)

1. Wait for all tasks to complete, even if some tasks have already failed
2. Propagate the first error encountered
3. Use `?` to explicitly identify error propagation points

```yaoxiang
(a, b) = spawn {
    fetch("url1")?,     // May fail
    fetch("url2")?      // May fail
}
// If any task fails, the entire spawn expression propagates the first error
```

##### `spawn for x in items { body? }`

- Return the first error only after all iterations have completed
- Remaining iterations **continue executing** after a failed iteration (they are not canceled)
- Use `?` to explicitly identify error propagation points

```yaoxiang
results = spawn for item in items {
    process(item)?      // If any iteration fails → wait for all to complete → propagate the first error
}
```

##### `spawn while cond { body? }`

Inherit the error semantics of `while` itself:

- If the step propagates an error with `?`, the entire spawn while fails and does not enter the next
  iteration
- If the step does not propagate the error (the error is swallowed), the next iteration begins

```yaoxiang
spawn while has_next() {
    item = next()       // When the error is not propagated, a failure still advances to the next iteration
    process(item)
}
```

##### `spawn if c { a } else { b }`

- Condition c is **evaluated sequentially**
- Error while evaluating c → overall error
- Error inside the selected branch → overall error

```yaoxiang
result = spawn if cond()? {  // cond is evaluated sequentially; failure → overall error
    fetch_a()?
} else {
    fetch_b()?
}
```

#### 2.5 Resource Type Rules

The compiler tracks resource-type usage to ensure concurrency safety:

| Resource Type | Description         | Compiler Behavior                                              |
| ------------- | ------------------- | -------------------------------------------------------------- |
| `FilePath`    | Filesystem path     | Operations on the same path are automatically serialized       |
| `HttpUrl`     | HTTP endpoint       | Operations on the same URL are automatically serialized        |
| `DBUrl`       | Database connection | Operations on the same connection are automatically serialized |
| `Console`     | Standard output     | All Console operations are automatically serialized            |

##### Inside `spawn { ... }` Blocks

```yaoxiang
// Operations on the same file are automatically serialized
(a, b) = spawn {
    read_file("data.txt"),      // Executes first
    write_file("data.txt", x)   // Waits for the read to complete
}
```

##### `spawn for ... { ... }` with the Same Resource Across Iterations

When all iterations operate on the same resource type, the compiler **automatically degrades to
serial execution** (spawn degrades to a sequential `for`, without reporting an error):

```yaoxiang
// All iterations write to the same file path → automatically degrade to serial execution
results = spawn for item in items {
    write_file("data.txt", item)
}
// The compiler automatically serializes all iterations
```

> **Design rationale**: The spawn keyword still expresses parallel intent. When resources conflict,
> automatic compiler degradation is more consistent with the principle of least surprise than
> outright rejection.

##### `spawn while ... { ... }` Capturing `&mut`

**Compile-time error**: `spawn while` does not allow capturing external variables of type `&mut`:

```yaoxiang
iter = make_iter()
spawn while iter.has_next() {       // Compile-time error
    item = iter.next()              // iter is &mut; sharing mutable state across iterations = data race
}
```

> **Do not reintroduce the `Sync` trait**: This is consistent with RFC-024's "No Send/Sync"
> commitment. Users must switch to `ref` or a non-spawn form.

##### `spawn if c { ... } else { ... }` with the Same Resource in Both Branches

**Legal with no warning**: The `if` conditions are mutually exclusive, so at most one branch
executes and there is no concurrency conflict:

```yaoxiang
result = spawn if use_cache {
    load_from_cache(key)            // Branch 1: read from cache
} else {
    fetch(key)                      // Branch 2: read from URL
}
```

#### 2.6 Nested spawn

Spawn expressions can be nested, and inner expressions create **independent concurrency domains**:

```yaoxiang
(a, b) = spawn {
    x = spawn {
        fetch("url1"),
        fetch("url2")
    },
    y = compute(x)
}
```

**Nesting semantics**:

- The inner spawn is an independent concurrency domain (independent task queues, independent error
  propagation)
- Inner errors propagate independently to the outer level (the outer task receives the error while
  waiting for the inner one to complete)
- Inner resource-type rules are tracked independently (they are not checked jointly with the outer
  rules)

```yaoxiang
// spawn for nested inside spawn while
results = spawn for x in items {
    inner = spawn while has_more(x) {
        step(x)
    }
    process(inner)
}
```

### 3. Breaking with the Old Design

| Old Design (RFC-001)                  | New Design (RFC-024 + RFC-032)                              |
| ------------------------------------- | ----------------------------------------------------------- |
| Whole-program automatic DAG analysis  | Analysis only within spawn expressions                      |
| `@block`/`@eager`/`@auto` annotations | No annotations; dependency-driven                           |
| `Send`/`Sync` trait                   | Not needed; ownership + ref handled automatically           |
| `future`/non-blocking handle          | Synchronous blocking, no callbacks                          |
| `Mutex`/`RwLock`/`Atomic`             | `ref` automatically chooses Rc/Arc                          |
| L1/L2/L3 three-tier mental model      | Ordinary code is sequential; spawn expressions are parallel |
| Function coloring (async/await)       | No function coloring                                        |
| `spawn` modifies only `{}` blocks     | `spawn` modifies any expression (see RFC-032)               |

### 4. Return Rules

YaoXiang's return rules are unified and explicit:

| Form                      | Return Value                                | Description                           |
| ------------------------- | ------------------------------------------- | ------------------------------------- |
| `= expr` (without braces) | Returns `expr` directly                     | The expression is the value           |
| `= { ... }` (with braces) | Must use `return`; otherwise returns `Void` | The block requires an explicit return |

```yaoxiang
// Without braces: return directly
add: (a: Int, b: Int) -> Int = a + b

// With braces: return is required
process: (data: Data) -> Result = {
    validated = validate(data)?
    return ok(transform(validated))
}

// With braces but no return: return Void
log: (message: String) -> Void = {
    print(message)  // No return; returns Void
}
```

### 5. User Mental Model

> **The ordinary code you write executes sequentially.**
>
> **When you want several things to happen at once, put them inside `spawn <expr>`.**
>
> The shape of the expression determines how tasks are decomposed: each direct child expression in a
> block runs in parallel; each iteration of a `for` runs in parallel; the selected branch of an `if`
> is one task.
>
> **The entire spawn expression blocks synchronously, waiting for all tasks to complete.**
>
> **There are no callbacks, no `await`, and no strange annotations.**

```yaoxiang
// Ordinary code: sequential execution
a = compute_a()         // Executes first
b = compute_b(a)        // Depends on a; executes after a completes
c = compute_c(b)        // Depends on b; executes after b completes

// When parallelism is needed: use spawn
(x, y, z) = spawn {
    fetch("url1"),      // Parallel
    fetch("url2"),      // Parallel
    fetch("url3")       // Parallel
}
// Continue after all tasks complete
process(x, y, z)

// Data parallelism: spawn for
results = spawn for item in items {
    process(item)
}
```

---

## Trade-offs

### Advantages

1. **Simple**: There is only one parallelism primitive (`spawn`), and it can modify any expression
2. **Explicit**: Users know exactly where parallelism occurs and where execution remains sequential,
   with no implicit concurrency
3. **Safe**: Ownership rules extend naturally, with no additional type constraints such as
   `Send`/`Sync`
4. **Controllable**: There is no automatic concurrency behavior, avoiding unexpected concurrency
   problems
5. **Synchronous**: The caller blocks synchronously, making the code easy to understand and debug
6. **No function coloring**: There is no async/await function-coloring problem
7. **Efficient compilation**: DAG analysis is limited to spawn expressions, keeping compile time
   under control
8. **Orthogonality**: spawn combines naturally with arbitrary control-flow structures (see RFC-032)

### Disadvantages

1. **Explicit spawn required**: Parallelism cannot be automatic, so users must manually mark
   parallel points
2. **DAG analysis within spawn expressions**: The compiler must perform dependency analysis within
   each spawn expression
3. **Incompatible with existing code**: Code using the old RFC-001 pattern must be migrated

---

## Alternatives

| Alternative                           | Why It Was Not Selected                                                 |
| ------------------------------------- | ----------------------------------------------------------------------- |
| Whole-program automatic DAG (RFC-001) | High complexity, long compile times, and uncontrollable behavior        |
| async/await                           | Function coloring, steep learning curve, and poor code readability      |
| goroutine                             | No type safety, data races are difficult to detect                      |
| Actor model                           | Complex message passing and difficult debugging                         |
| CSP (Go channel)                      | No type safety, deadlocks are difficult to detect                       |
| `spawn` modifies only `{}` blocks     | Breaks orthogonality and makes `spawn for` a special case (see RFC-032) |

---

## Implementation Strategy

### Compile-Time Analysis

1. **Expression shape recognition**: Determine task decomposition from the shape of the expression
   after spawn (see RFC-032 §DAG Analysis)
2. **DAG construction**: Analyze dependency relationships within the spawn expression
3. **Topological sorting**: Determine execution order within the spawn expression
4. **Parallelism identification**: Identify dependency-free subtrees within the spawn expression
5. **Escape analysis**: `ref` → Rc or Arc
6. **Resource conflict detection**: Detect potential conflicts among resource types

### Module Organization

All spawn-related code is placed under `frontend/core/spawn/`:

```
frontend/core/spawn/
├── mod.rs           # spawn module entry point
├── placement.rs     # validity check for spawn occurrences
└── analysis.rs      # task identification, dependency analysis, resource conflict detection
```

> **Migration note** (2026-06-11): The existing `frontend/core/typecheck/passes/spawn_placement.rs`
> will be migrated to `frontend/core/spawn/placement.rs`. The `spawn_placement` module declaration
> under the `typecheck/passes/` directory must be removed at the same time.

### Runtime Execution

The Runtime architecture from [RFC-008](008-runtime-concurrency-model.md) is referenced:

- **Embedded Runtime**: No spawn support; executes immediately
- **Standard Runtime**: Supports spawn expressions
- **Full Runtime**: Standard + WorkStealer load balancing

### Dependencies

- RFC-008 (Runtime architecture) → Completed
- RFC-009 (Ownership model) → Completed
- RFC-010 (Unified type syntax) → Completed
- RFC-011 (Generics system) → Completed
- RFC-032 (AST/IR refactoring) → Jointly defines spawn with this document

---

## Design Decision Log

| Decision                           | Resolution                                          | Rationale                                                      | Date       |
| ---------------------------------- | --------------------------------------------------- | -------------------------------------------------------------- | ---------- |
| Parallelism primitive              | `spawn <expr>`                                      | Simple, explicit, and controllable                             | 2026-06-05 |
| Scope of the spawn modifier        | Any expression                                      | Syntactic orthogonality; eliminates `spawn for` special-casing | 2026-07-04 |
| Task decomposition                 | Determined by expression shape                      | Expressive, unified rules                                      | 2026-07-04 |
| Execution model                    | Synchronous blocking                                | Easy to understand and debug                                   | 2026-06-05 |
| DAG analysis scope                 | Only within spawn expressions                       | Efficient compilation, controllable behavior                   | 2026-06-05 |
| Sharing mechanism                  | `ref` automatically chooses Rc/Arc                  | Simplifies user decisions                                      | 2026-06-05 |
| Annotations                        | None                                                | Reduces code noise                                             | 2026-06-05 |
| Send/Sync                          | Removed                                             | Ownership + ref are sufficient                                 | 2026-06-05 |
| Mutex/RwLock                       | Removed                                             | Handled automatically by ref                                   | 2026-06-05 |
| future/handle                      | Removed                                             | Synchronous blocking is simpler                                | 2026-06-05 |
| Function coloring                  | None                                                | Avoids async/await issues                                      | 2026-06-05 |
| Resource types                     | Built-in + user-defined                             | Automatic serialization                                        | 2026-06-05 |
| `spawn {}` errors                  | Wait for all to complete, propagate the first error | Deterministic behavior                                         | 2026-06-05 |
| `spawn for` errors                 | Wait for all to complete, propagate the first error | Consistent with `spawn {}`                                     | 2026-07-04 |
| `spawn while` errors               | Inherit while error semantics                       | Standard while behavior                                        | 2026-07-04 |
| `spawn if` condition error         | c evaluated sequentially; failure → overall error   | Intuitive                                                      | 2026-07-04 |
| `spawn for` with the same resource | Automatically degrade to serial                     | Safe degradation rather than blunt rejection                   | 2026-07-04 |
| `spawn while` captures `&mut`      | Compile-time error                                  | Avoids data races without introducing Sync                     | 2026-07-04 |
| `spawn if` with the same resource  | Legal with no warning                               | Mutually exclusive branches do not conflict                    | 2026-07-04 |
| Nested spawn                       | Independent inner concurrency domain                | Independent task queue, errors, and resources                  | 2026-07-04 |

---

## References

### Official YaoXiang Documentation

- [Concurrency Model Specification](../../reference/language-spec/concurrency.md)
- [RFC-001 spawn Model (Deprecated)](../deprecated/001-concurrent-model-error-handling.md)
- [RFC-008 Runtime Concurrency Model](008-runtime-concurrency-model.md)
- [RFC-009 Ownership Model](009-ownership-model.md)
- [RFC-010 Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011 Generics System](011-generic-type-system.md)
- [RFC-032 Unified spawn Expression Modifier — AST/IR Refactoring](../review/032-spawn-unified-expression.md)

### External References

- [Rust async book](https://rust-lang.github.io/async-book/)
- [Go concurrency patterns](https://go.dev/blog/pipelines)
- [Erlang concurrency](https://www.erlang.org/doc/getting_concurrency/getting_concurrency.html)
- [Structured concurrency](https://en.wikipedia.org/wiki/Structured_concurrency)

---

## Lifecycle and Disposition

| Status       | Location                    | Description                                                                   |
| ------------ | --------------------------- | ----------------------------------------------------------------------------- |
| **Accepted** | `docs/design/rfc/accepted/` | Supersedes RFC-001 and jointly defines spawn with RFC-032 (runtime semantics) |

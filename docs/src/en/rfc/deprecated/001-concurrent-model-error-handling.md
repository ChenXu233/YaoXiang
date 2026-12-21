---
title: 'RFC-001: Spawn Model and Error Handling System'
status: 'Deprecated'
author: 'Chen Xu'
created: '2025-01-05'
updated:
  '2026-05-11 (Trimmed: removed @auto and the L1 fallback heuristic; streamlined discussion records)'
---

> **⚠️ Deprecated (DEPRECATED)**
>
> This RFC has been superseded by
> **[RFC-024: New Concurrency Model](../accepted/024-concurrency-model.md)**.
>
> RFC-001's three-tier concurrency architecture (L1/L2/L3), @block/@eager annotations, automatic DAG
> analysis, and other designs have been removed. The new design uses `spawn {}` blocks as the only
> parallel primitive, with no annotations required.
>
> This document is retained for historical reference only.

---

# RFC-001: Spawn Model and Error Handling System

## Design Origins

| Document                                                | Relationship                          |
| ------------------------------------------------------- | ------------------------------------- |
| async-whitepaper                                        | Design origin, theoretical foundation |
| [language-spec](../../reference/language-spec/index.md) | Specification target                  |

## Summary

Proposes YaoXiang's spawn model: uses synchronous syntax to describe logic and automatically
executes it concurrently at runtime. Core mechanisms: three-tier concurrency architecture + DAG
dependency analysis + Result type system.

## Quick Selection

| Scenario              | Syntax                  | Explanation                        |
| --------------------- | ----------------------- | ---------------------------------- |
| Automatic parallelism | No annotation (default) | Maximize parallelism               |
| Synchronous waiting   | `@eager`                | Wait for dependencies to complete  |
| Fully sequential      | `@block`                | No concurrency; for debugging      |
| Partial concurrency   | `spawn`                 | Concurrency within an @block scope |

## Motivation

The concurrency models of mainstream languages currently have clear shortcomings:

| Language   | Concurrency Model   | Problem                                 |
| ---------- | ------------------- | --------------------------------------- |
| Rust       | async/await + tokio | Async propagation, steep learning curve |
| Go         | goroutine           | No type safety                          |
| Python     | asyncio             | GIL limitations                         |
| JavaScript | Promise/async       | Complex callback handling               |

### Core Contradiction

1. **Transparency vs. controllability**: Fully transparent but uncontrollable vs. fully controllable
   but opaque
2. **Concurrency vs. debuggability**: Concurrent programs are hard to debug vs. debuggable programs
   are hard to make concurrent

---

## Proposal

### 1. Spawn Model: Three-Tier Concurrency Architecture

> **Note**: L1/L2/L3 are a mental model that helps users understand different scenarios. The actual
> implementation has only one mechanism: automatic DAG analysis + annotation control.

| Tier   | Mental Model              | Syntax                  | Execution Method                       | Parallelism |
| ------ | ------------------------- | ----------------------- | -------------------------------------- | ----------- |
| **L1** | Concurrency prohibited    | `@block`                | Purely sequential execution            | ❌ None     |
| **L2** | Concurrency within @block | `spawn`                 | Controllable concurrency within @block | ⚠️ Partial  |
| **L3** | Full concurrency          | Default (no annotation) | Automatically analyzes the DAG         | ✅ Complete |

#### L1: @block Synchronous Mode

```yaoxiang
main: () -> Void @block = {
    data1 = fetch_sync("api1")
    data2 = fetch_sync("api2")
    process(data1, data2)    # Strictly sequential; no concurrency
}
```

#### L2: Controllable Concurrency within @block

```yaoxiang
# spawn can only be used inside an @block function
main: () -> Void @block = {
    spawn { data1 = fetch_data("api1") }
    spawn { data2 = fetch_data("api2") }
    # Wait for all spawn operations to complete (controlled by the standard library)
    process(data1, data2)
}
```

#### L3: Fully Transparent (Default)

```yaoxiang
# No annotations are needed; the compiler automatically analyzes the DAG
heavy_calc: (n: Int) -> Int = fibonacci(n)

auto_parallel: (n: Int) -> Int = {
    a = heavy_calc(1)    # Automatic parallelism
    b = heavy_calc(2)    # Automatic parallelism
    c = heavy_calc(3)    # Automatic parallelism
    a + b + c            # Waits for all results when the value is needed
}
```

### 2. Complete Annotation Comparison

| Dimension        | Default (No Annotation) | `@eager`                            | `@block`          | `spawn`                   |
| ---------------- | ----------------------- | ----------------------------------- | ----------------- | ------------------------- |
| **Execution**    | Automatic DAG analysis  | Synchronously wait for dependencies | Purely sequential | Concurrency within @block |
| **Parallelism**  | ✅ Complete             | ⚠️ In dependency order              | ❌ None           | ⚠️ Partial                |
| **DAG Building** | ✅                      | ✅                                  | ❌                | ✅                        |

**Selection Guide**:

- Maximum concurrency → no annotation (default)
- Ordered side effects required → `@eager`
- Debugging/beginners/critical code → `@block`
- Concurrency needed within an @block scope → `spawn`

```yaoxiang
# Default: maximize parallelism
calc_all: () -> Int = {
    a = heavy_calc(1)    # Automatic parallelism
    b = heavy_calc(2)    # Automatic parallelism
    a + b
}

# @eager: synchronous waiting
calc_seq: () -> Int @eager = {
    a = heavy_calc(1)    # Synchronous execution
    b = heavy_calc(2)    # Synchronous execution
    a + b
}

# @block: purely sequential
calc_simple: () -> Int @block = {
    a = heavy_calc(1)    # Force synchronous execution
    b = heavy_calc(2)    # Synchronous
    a + b
}

# spawn: concurrency within an @block scope
calc_mixed: () -> Int @block = {
    spawn { heavy_calc(1) }
    spawn { heavy_calc(2) }
    heavy_calc(3)        # Synchronous
}
```

### 3. DAG Dependency Analysis

#### 3.1 Core Principle: Bottom-Up Execution

```
用户代码（同步语法）：
    a = fetch(url0)
    b = fetch(url1)
    print(a)

编译时分析（自底向上）：
    print(a) 需要 a → 依赖 fetch(url0)
    fetch(url1) 没有人需要 → 孤岛 DAG

运行时调度（从叶子开始）：
    fetch(url0) → print(a)    ← 依赖链，按序
    fetch(url1)                ← 孤岛，独立并行
```

**Key insight**: It is not "top-down" generation of Futures, but "bottom-up" dependency analysis
working backward from the results.

#### 3.2 Orphan DAG: Independent Parallelism

```
主流程：fetch(url0) → process → print
孤岛：  fetch(url1)  ← 没人要结果，独立并行

调度器：主流程按依赖链执行，孤岛用另一核心并行
```

#### 3.3 Resource Types and Side Effects

**Core idea**: Resource operations are marked by type, and the DAG automatically constructs
dependencies. Operations on the same resource are automatically serialized, while operations on
different resources run in parallel.

**Resource type boundaries—explicitly defined**:

Resource types are compiler built-in tagged types. The compiler recognizes the following types as
resources:

| Resource Type | Description         | Compiler Behavior                                              |
| ------------- | ------------------- | -------------------------------------------------------------- |
| `FilePath`    | Filesystem path     | Operations on the same path are automatically serialized       |
| `HttpUrl`     | HTTP endpoint       | Operations on the same URL are automatically serialized        |
| `DBUrl`       | Database connection | Operations on the same connection are automatically serialized |
| `Console`     | Standard output     | All Console operations are automatically serialized            |

User-defined resource types must be explicitly tagged:

```yaoxiang
Database: Resource              # Explicitly tagged as a resource type
query: (Database, String) -> Result(Row, Error)
# The Database parameter is a Resource and is automatically recognized as a resource operation
```

Types not tagged as Resource are not tracked by the compiler for resource dependencies.

**Usage Rules**:

- Pass resource handles through variables; the DAG automatically manages ordering
- Directly using the same resource through a literal is a user design issue, not a language
  responsibility

```yaoxiang
# ✅ Correct: variable passing; the DAG serializes automatically
filename: String = "data.txt"
File.write(filename, x)
File.write(filename, y)    # DAG serialization

# ⚠️ User responsibility: literals
File.write("data.txt", x)
File.write("data.txt", y)  # May run in parallel; the user is responsible
```

#### 3.4 Infinite Loop Handling

```
1 个循环 → 直接同步执行，零调度开销
多个循环 → 调度器切片切换，真正并发
```

### 4. Result Type and Error Handling

```yaoxiang
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Self, err: (E) -> Self }

# The ? operator transparently propagates errors
process: () -> Result(Data, Error) = {
    data = fetch_data()?
    processed = transform(data)?
    save(processed)?
}
```

### 5. DAG Node Design

```rust
enum NodeKind {
    Task,      // Task node
    Value,     // Value node
    Control,   // Control-flow node
}

struct Node {
    id: NodeId,
    kind: NodeKind,
    inputs: Vec<ValueNodeId>,   // Input dependencies
    outputs: Vec<ValueNodeId>,  // Output values
    span: Span,                 // Source location
}
```

| Edge Type   | Symbol | Semantics                                               |
| ----------- | ------ | ------------------------------------------------------- |
| DataEdge    | →      | Data dependency (value flow)                            |
| ControlEdge | ●      | Control dependency (sequential execution)               |
| SpawnEdge   | ◎      | Concurrency entry point (parallelizable starting point) |

### 6. Type System

```
Send → 可安全跨线程传输
Sync → 可安全跨线程共享
Arc(T) 实现 Send + Sync（线程安全引用计数）
```

---

## Trade-offs

### Advantages

1. **Gradual adoption**: The three-tier model accommodates different skill levels
2. **Natural syntax**: Synchronous code achieves parallel performance
3. **Compile-time safety**: Send/Sync constraints eliminate data races
4. **Debuggability**: The error graph provides a clear view of error propagation

### Disadvantages

1. **Learning curve**: Requires understanding DAG dependency concepts
2. **Compile time**: Whole-program DAG analysis may be slow
3. **Toolchain complexity**: Requires entirely new debugging and visualization tools

## Alternatives

| Alternative                                   | Why It Was Not Chosen                             |
| --------------------------------------------- | ------------------------------------------------- |
| Supporting only explicit async/await          | Cannot achieve transparent concurrency            |
| Supporting only fully transparent concurrency | Users lose control                                |
| Go-style goroutines                           | No type safety; cannot be checked at compile time |
| L1-only mode                                  | Abandons the core value of the spawn model        |

## Implementation Strategy

### Phase Division

1. **Phase 1 (v0.1)**: @block synchronous mode, basic types
2. **Phase 2 (v0.2)**: FlowScheduler scheduler
3. **Phase 3 (v0.3)**: spawn blocks, explicit concurrency
4. **Phase 4 (v0.5)**: L3 full transparency, automatic DAG analysis
5. **Phase 5 (v0.6)**: Error graph, graph debugger
6. **Phase 6 (v1.0)**: Production-ready optimizations

### Dependencies

- RFC-001 has no external dependencies (core foundation)
- RFC-008 (Runtime Concurrency Model) → design complete
- RFC-011 (Generics System) → design complete

### Risks

1. **DAG analysis performance**: Whole-program analysis may be O(n²) and requires optimization
2. **Missing toolchain**: The debugger must be developed from scratch
3. **User acceptance**: Transparent concurrency requires good documentation

---

## Design Decision Log

| Decision Area                       | Decision                                                 | Date       |
| ----------------------------------- | -------------------------------------------------------- | ---------- |
| Three-tier concurrency architecture | Gradual L1/L2/L3                                         | 2025-01-05 |
| @block annotation placement         | After the return type                                    | 2025-01-05 |
| DAG error propagation               | Propagates upstream along dependency edges               | 2025-01-06 |
| DAG performance optimization        | Incremental construction + caching                       | 2025-01-06 |
| Runtime selection                   | Generics + compile-time injection                        | 2025-01-06 |
| Node interface                      | Generics + function injection (no trait)                 | 2025-01-06 |
| Error graph memory                  | DAG is constructed only within a single function         | 2025-01-06 |
| Resource conflict detection         | DAG data-flow dependencies, user variable passing        | 2025-01-06 |
| Resource type system                | Resource tag + automatic DAG dependencies                | 2026-01-06 |
| L1/L2/L3 mental model               | Three-layer abstraction, not an implementation mechanism | 2026-01-06 |
| @auto annotation                    | Removed; duplicates the default behavior                 | 2026-05-11 |
| L1 automatic fallback               | Removed; behavior is unpredictable                       | 2026-05-11 |

---

## Appendix: Glossary

| Term        | Definition                                                                |
| ----------- | ------------------------------------------------------------------------- |
| Spawn model | YaoXiang's concurrency paradigm: synchronous syntax, asynchronous nature  |
| DAG         | Directed acyclic graph describing computational dependencies              |
| spawn       | Controllable concurrency within an @block scope                           |
| @block      | Synchronous annotation that disables concurrency optimization             |
| @eager      | Eager evaluation; waits for dependencies to complete                      |
| Resource    | Resource type marker; operations automatically construct DAG dependencies |
| Error graph | Visualized error propagation paths                                        |

## References

- [Rust async book](https://rust-lang.github.io/async-book/)
- [Go Concurrency Patterns](https://golang.org/doc/effective_go#concurrency)
- [Work-Stealing Scheduling](https://en.wikipedia.org/wiki/Work_stealing)
- Spawn Model Whitepaper
- [YaoXiang Language Specification](../../reference/language-spec/index.md)

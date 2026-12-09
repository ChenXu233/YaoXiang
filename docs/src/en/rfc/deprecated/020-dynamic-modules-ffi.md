---
title: 'RFC-020: Dynamic Modules and FFI Integration'
status: 'Deprecated'
author: 'Chenxu'
created: '2026-03-14'
updated: '2026-06-05 (Deprecated)'
---

# RFC-020: Dynamic Modules and FFI Integration

> **⚠️ Deprecated**: This document has been deprecated, and its content has been merged into
> [RFC-026: FFI Core Mechanisms](../accepted/026-ffi-core-mechanism.md).

> **References**:
>
> - [RFC-001: Spawn Model and Error Handling System](001-concurrent-model-error-handling.md)
> - [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](../accepted/008-runtime-concurrency-model.md)
> - [RFC-018: LLVM AOT Compiler and L3 Transparent Concurrency Design](../accepted/018-llvm-aot-compiler.md)
> - [RFC-021: Library-Driven FFI Extensions and Cross-Language Invocation Support](021-library-driven-ffi-extension.md)

## Abstract

Building on RFC-001, 008, and 018, this document further refines and extends YaoXiang's concurrency
model to address practical scenarios involving **dynamic module loading**, the **Foreign Function
Interface (FFI)**, and **more fine-grained scheduling optimizations**. The core design includes:

1. **Dynamic Module Metadata Contract**: Provides compile-time dependency descriptions for dynamic
   libraries written in the same language, enabling the main program to build the DAG statically
   while retaining transparent concurrency.
2. **FFI Scheduling Semantics**: External functions default to `@block` nodes in the DAG and can be
   integrated into parallel scheduling through annotations (for the FFI toolchain, see
   [RFC-021](021-library-driven-ffi-extension.md)).
3. **Call-Context-Based Optimization**: Replaces static-threshold fallback with intelligent compiler
   decisions based on a function's actual role in the DAG, such as its number of consumers and side
   effects.
4. **Control Flow and DAG Integration Mechanism**: Uses Phi nodes and dynamic expansion to naturally
   incorporate dynamic structures such as `if` and `loop` into the dataflow graph.
5. **Runtime Scheduler Memory and Performance Optimizations**: Defines low-cost abstractions for
   node lifecycle management, arena allocation, lock-free queues, and other runtime facilities.

This document aims to refine the language specification and ensure that YaoXiang's concurrency model
can handle both static whole-program analysis and dynamic behavior and external interactions while
maintaining high performance and a good developer experience.

## Motivation

### Shortcomings of the Existing Design

RFC-001/008/018 established an elegant transparent concurrency model, but it still has blind spots
when faced with real-world requirements:

- **Dynamic modules**: When a program supports plugins or dynamically linked libraries, the main
  program cannot learn the module's internal call relationships and dependencies at compile time,
  causing global DAG construction to fail.
- **FFI calls**: External functions, such as those in C libraries, are entirely opaque. They may
  contain concurrency, blocking operations, or side effects, so treating them directly as ordinary
  nodes would compromise concurrency safety.
- **Scheduling overhead for small functions**: The "L1 automatic fallback" proposed in RFC-001 uses
  a static threshold (instruction count <50). This implicit rule makes behavior difficult for
  developers to predict and cannot adapt to complex call contexts.
- **Integration of control flow with the DAG**: The representation of dynamic structures such as
  `if` and `loop` in the DAG remains undefined and may affect the accuracy of dependency analysis.
- **Runtime overhead control**: As the number of DAG nodes increases, scheduler memory management
  and performance optimization require explicit designs to avoid becoming bottlenecks.

### Goals

- Preserve the core philosophy of transparent concurrency while providing clear, safe, and
  progressive support for dynamic modules and FFI.
- Shift scheduling optimization from an "implicit global rule" to "intelligent context-based
  decisions," improving predictability and performance.
- Improve the DAG's representation of dynamic control flow, ensuring that all program structures fit
  naturally into the dataflow model.
- Define scheduler memory-management and performance-optimization strategies that enable low-cost
  abstractions.

## Proposal

### 1. Dynamic Module Metadata Contract

#### 1.1 Contract Contents

Every dynamic library compiled with YaoXiang (`.yxo` / platform-specific dynamic library) must be
accompanied by a **metadata description file** (`.yxmeta`) containing:

- **Exported function list**: The complete type signature of each function, including parameters,
  return values, and resource markers.
- **Side-effect markers**: `@pure` / `@io`, automatically inferred by the compiler, with support for
  explicit developer overrides.
- **Resource dependencies**: Whether each parameter is a resource type, such as `File`, and whether
  the return value contains new resources.
- **Call graph summary** (optional): IDs of other exported functions that the function may call,
  used for detecting cross-module cyclic dependencies.
- **Ownership information**: Ownership semantics for parameters, such as borrow or move, and
  ownership of the return value.
- **Concurrency safety**: Automatically inferred results for satisfying `Send`/`Sync`.

The metadata format uses binary or structured text, such as MessagePack, to ensure parsing
efficiency.

#### 1.2 Compile-Time Processing

When the main program encounters a call to a dynamic-module function during compilation:

1. Read the corresponding module's `.yxmeta` file.
2. Create a **placeholder node** in the global DAG, recording input and output dependencies,
   side-effect markers, and other information obtained from the metadata.
3. Placeholder nodes participate in dependency analysis like ordinary nodes, allowing the scheduler
   to plan execution order in advance.

#### 1.3 Runtime Binding

When a dynamic module is loaded:

- The runtime verifies that the actual function signatures match the metadata, preventing version
  mismatches.
- Placeholder nodes are bound to the actual function pointers.

**Subgraph Scheduling Semantics**: If a dynamic module contains an independent sub-DAG, such as when
the module itself contains concurrent logic, that subgraph executes as an **independent scheduling
unit**. Its boundary is defined by the module's exported functions: when an exported function is
called, the subgraph begins execution as a whole and continues until the function returns. Node
scheduling within the subgraph is handled by the subgraph's own scheduler, and the module may
continue to use the standard scheduler internally. However, interaction between the subgraph and the
main DAG is limited to input and output data flows. The placeholder node in the main DAG is
concerned only with the start and end of the subgraph and does not participate in its internal
scheduling. This design preserves module encapsulation while keeping the main DAG statically
complete.

#### 1.4 Safety Guarantees

- If a dynamic module violates the contract, such as claiming to be `@pure` while modifying global
  state, the developer bears the consequences, similar to the unsafe boundary of FFI. Because the
  module uses the same language, safety could be enhanced through runtime checks, such as memory
  isolation, but this would add overhead.
- Cross-module cyclic dependencies: If module A calls B and B calls A, and the call relationship is
  declared in the metadata, the compiler can detect it and report an error. If it is not declared, a
  deadlock may occur at runtime, which the scheduler detects and panics on.

### 2. FFI Scheduling Semantics in the DAG

Complete FFI toolchain support, including dynamic library loading, binding generation, type
conversion, and memory ownership, is defined by [RFC-021](021-library-driven-ffi-extension.md). This
section describes only the behavior of FFI calls during DAG scheduling.

#### 2.1 Default Scheduling Behavior

External functions declared through `native(“symbol”)` default to **`@block`** nodes in the DAG:

- They do not participate in DAG parallel scheduling and execute synchronously on the current
  thread.
- The scheduler does not interfere with their internal concurrency while they execute.
- Their return values are available, but the calls themselves do not create dependency edges.

#### 2.2 Optional Concurrency Annotations

Developers can use annotations to integrate FFI calls into DAG scheduling. For details, see
[RFC-021 §2.2](021-library-driven-ffi-extension.md):

- `@pure`: Treated as an ordinary DAG node and may execute in parallel with other independent nodes.
- `@io`: Participates in resource dependency analysis; multiple calls to the same resource are
  automatically serialized.

#### 2.3 Impact on the Scheduler

FFI nodes use the same `TaskNode` structure as ordinary nodes in the scheduler. The only difference
is that their `effect` marker is `Block`. When the scheduler encounters a `Block` node, it skips
parallel scheduling and executes the node synchronously.

### 3. Call-Context-Based Optimization

RFC-001's "L1 automatic fallback" static threshold is replaced with **intelligent decisions by the
compiler based on the actual context of each call site in the DAG**.

#### 3.1 Basis for Optimization Decisions

The compiler analyzes each function call node:

- **Number of consumers**: The number of downstream nodes that use the node's result. If the number
  is 1, the node qualifies as an inline candidate. If it is greater than 1, the node must remain
  standalone so that its result can be shared.
- **Side effects**: If a node has `@io` side effects, it must remain standalone to preserve
  ordering.
- **Computation estimate**: Heuristics such as instruction count may still be referenced, but they
  are not hard thresholds and are used only to assess the benefit of inlining.
- **Resource dependencies**: If a node involves resource variables, such as `File`, and the resource
  variable is passed between upstream and downstream nodes, inlining may break the dependency chain
  and requires caution.

#### 3.2 Inlining Operation

If the decision is to inline:

- The node's computation logic is embedded directly into the code of its sole downstream node.
- The node is removed from the DAG, and its inputs directly become the downstream node's inputs.
- During final code generation, an inlined function does not produce an independent scheduling unit.

#### 3.3 Inlining Restrictions

- Recursive functions or calls within loop bodies are generally not inlined, preventing infinite
  expansion.
- Functions across module boundaries, including dynamic modules and FFI, are not inlined.
- Developers can prohibit inlining with the `@noinline` annotation or hint that the compiler should
  attempt to inline with `@forceinline`.

#### 3.4 Observability

The compiler should generate an optimization report, which can be enabled with
`--emit-optimization-report`, containing the following information:

- **Each inline site**: The name of the inlined function, the call site, and the reason for
  inlining, such as "sole consumer and pure function."
- **Reason for retaining an independent node**: For example, "multiple consumers," "contains side
  effects," or "cross-module call."
- **Decision statistics**: The total number of inlined functions and retained nodes, helping
  developers evaluate the optimization results.

The report may use a text or JSON output format to facilitate tool parsing.

### 4. Integration of Control Flow with the DAG

#### 4.1 Handling Conditional Branches (if)

Introduce **Phi nodes**, inspired by SSA form, to represent branch merge points:

- At compile time, construct the following for each `if` expression:
  - Two branch sub-DAGs, corresponding to `then` and `else`, respectively.
  - A Phi node whose inputs include the condition variable and the outputs of both branches.
- Phi node semantics: Once the condition variable is ready, the node selects the output of the
  corresponding branch according to the condition value as its own output.
- At runtime, the Phi node depends on the condition variable. Once the condition is ready, it
  dynamically adds itself to the downstream list of the selected branch and waits for that branch's
  result.

Example DAG:

```
        cond
       /    \
  then DAG  else DAG
       \    /
        Phi
         |
      后续节点
```

#### 4.2 Handling Loops (loop/while)

Loops are treated as sub-DAGs with feedback edges and are **expanded on demand at runtime**:

- At compile time, identify the loop body and construct a **loop template** containing:
  - A condition node.
  - A loop-body sub-DAG.
  - State variables passed between iterations.
- At runtime, when the loop result is needed, such as when an accumulated value is used after the
  loop, the scheduler begins dynamically expanding iterations:
  1. Schedule the condition node for the first time. If it is true, instantiate the sub-DAG for the
     first iteration, with inputs including the initial state and external variables.
  2. After the iteration completes and produces a new state, schedule the condition node again,
     depending on the new state, to determine whether to continue.
  3. Repeat until the condition is false. The output of the final iteration is the loop result.

**Complex example: the loop condition depends on an update inside the loop body**

```yaoxiang
let mut x = 0
while x < 10 {
    x = compute(x)  // x is updated inside the loop
}
```

In this pattern, the condition node `x < 10` depends on the updated `x` after each iteration. The
DAG is represented as follows:

- The loop template contains the state variable `x`, whose initial value is 0.
- For each iteration, execute the condition node first, depending on the current `x`. If it is true,
  execute `x = compute(x)` and produce a new `x`, then enter the condition node again.
- At runtime, dynamically expand according to the process above until the condition is false.

Dependencies between iterations naturally form a dataflow through state variables. Iterations with
dependencies are automatically serialized, while independent iterations may execute in parallel,
such as `map`.

#### 4.3 Special Handling of Infinite Loops

A single infinite loop executes synchronously and directly as the main DAG, with no scheduling
overhead. Multiple infinite loops run concurrently as background DAGs, using scheduler time slicing.

### 5. Runtime Scheduler Memory and Performance Optimizations

#### 5.1 Node Lifecycle Management

- Each node maintains a **reference count**, implemented as an atomic variable, representing the
  number of consumers that depend on its result.
- After a node finishes executing and passes its result to all downstream nodes, its reference count
  reaches zero and its memory can be released.
- Result values also use reference counting (`Arc<T>`), but this can be optimized: if the result is
  used by only one consumer, ownership can be moved directly to avoid counting overhead.

#### 5.2 Arena Memory Allocation

For large numbers of dynamically generated, short-lived nodes, such as loop iterations, use an
**arena allocator**:

- Allocate one memory arena for each loop expansion.
- Allocate nodes within the arena contiguously and release them as a unit, reducing fragmentation
  and deallocation overhead.
- When the arena ends, reclaim the memory of all its nodes at once.

#### 5.3 Lock-Free Data Structures

- Dependency counters: Use `AtomicUsize` and atomically decrement them through `fetch_sub`.
- Ready queues: Use Chase-Lev deques, with a local queue per thread and work stealing, to reduce
  lock contention.
- Downstream lists: Make them read-only after creation to avoid concurrent modification.

#### 5.4 Adaptive Scheduling

- If the system contains only one infinite loop, execute it synchronously and directly, with zero
  scheduling overhead.
- Dynamically adjust the degree of parallelism according to task granularity and system load, for
  example by adjusting the number of worker threads based on queue length.

#### 5.5 Low-Cost Abstraction Principle

All scheduling overhead should be proportional to the number of tasks, with each task's additional
overhead, including creation, enqueueing, and dependency processing, kept to tens of nanoseconds.
For extremely fine-grained tasks, inline optimization, as described in Section 3, avoids scheduling
overhead.

## Detailed Design

### 6.1 Dynamic Module Metadata Format (Draft)

```rust
// Metadata file structure (simplified)
struct Metadata {
    version: u32,
    functions: Vec<FuncMeta>,
}

struct FuncMeta {
    name: String,
    signature: TypeSignature,
    effects: EffectTag,      // Pure | IO | Block
    resource_params: Vec<usize>, // List of parameter indices indicating which parameters are resource types
    calls: Vec<String>,       // Names of other exported functions called (optional)
    ownership: OwnershipInfo,
    send_sync: SendSync,      // Whether Send/Sync requirements are satisfied
}
```

### 6.2 Core Scheduler Data Structures

```rust
struct TaskNode {
    id: TaskId,
    deps: Vec<TaskId>,                // Upstream dependencies
    remaining_deps: AtomicUsize,
    inputs: Vec<Option<Value>>,
    result: Option<Value>,
    func: Executable,
    downstream: Vec<TaskId>,           // Downstream nodes (read-only after creation)
    effect: EffectTag,
    arena_id: Option<ArenaId>,         // Owning arena (optional)
}

struct Scheduler {
    ready_queues: PerThreadQueue<TaskId>, // Per-thread local queue
    global_work_stealer: WorkStealer,
    arenas: ArenaAllocator,               // Arena allocator
}
```

### 6.3 Context-Based Optimization Analysis

The compiler performs the following steps at the MIR layer:

1. Construct the global call graph and data dependency graph.
2. Calculate the out-degree, or number of consumers, of each function call node.
3. If the out-degree is 1, the function has no side effects (`@pure`), and it is not recursive, mark
   it as an "inline candidate."
4. Combine heuristics, such as instruction count, to evaluate the benefit of inlining and determine
   whether to inline.
5. When inlining, embed the call node's code into its downstream node and update the dependency
   relationships.

### 6.4 Control Flow Node Representation

```rust
enum NodeKind {
    Normal(FuncId),
    Phi { cond: TaskId, then_branch: TaskId, else_branch: TaskId },
    LoopTemplate { cond: FuncId, body: FuncId, state_var: VarId },
    // ...
}
```

During runtime dynamic expansion, `LoopTemplate` generates a series of `Normal` node instances.

## Trade-offs

### Advantages

- **Safe Dynamic Module Integration**: The metadata contract enables dynamic libraries to seamlessly
  share the concurrency model with the main program while preserving the integrity of the static
  DAG.
- **Progressive FFI Integration**: Developers can progressively annotate external functions, moving
  from a safe fallback toward efficient concurrency.
- **Predictable Optimizations**: Context-based decisions replace implicit thresholds, making
  behavior transparent and allowing developers to understand the optimizations through tooling.
- **Natural Control Flow Integration**: Phi nodes and dynamic expansion allow the DAG to represent
  all program structures without special syntax.
- **Scalable Performance**: Arena allocation, lock-free queues, and related designs ensure that the
  scheduler can handle large-scale concurrency.

### Disadvantages

- **The Metadata Contract Increases Compilation Complexity**: Dynamic libraries require metadata
  generation and parsing, and the toolchain must support both.
- **FFI Annotations Depend on Developer Correctness**: Incorrect annotations may cause data races,
  so documentation and tooling are needed to reduce the risk.
- **Context Optimization Analysis Takes Time**: Global analysis may increase compilation time,
  although incremental compilation can mitigate this.
- **Dynamic Expansion Adds Runtime Overhead**: Loop expansion requires dynamic node creation,
  although arena allocation can mitigate the overhead.

## Implementation Strategy

### Stage Division (Including Priority Recommendations)

> **Implementation Priority Recommendations**: The initial implementation need not be perfect. A
> simple approach may first be adopted to get the system running, followed by incremental
> optimization. For example:
>
> - Reference counting can directly use Arc.
> - Lock-free queues can use a mature library, such as crossbeam's deque.
> - Arena allocation can initially use a simple bump allocator and be optimized later.

#### Stage 1: Basic Support (v0.7)

- [ ] Implement the default FFI fallback to `@block`.
- [ ] Add `@pure` and `@io` annotations for FFI.
- [ ] Implement resource wrapper types, such as `File`, and their basic methods.

#### Stage 2: Dynamic Module Metadata (v0.8)

- [ ] Design the metadata format and modify the compiler to generate `.yxmeta` for dynamic
      libraries.
- [ ] Implement compile-time metadata reading and placeholder node creation in the main program.
- [ ] Implement the runtime binding mechanism.

#### Stage 3: Context-Based Optimization (v0.9)

- [ ] Implement call graph analysis and calculate node out-degree.
- [ ] Add inline decision-making and code generation support.
- [ ] Implement optimization report output, including inline sites, reasons, and related
      information.

#### Stage 4: Control Flow DAG Integration (v0.10)

- [ ] Implement the compile-time representation of Phi nodes and conditional branches.
- [ ] Implement runtime loop templates and dynamic expansion.
- [ ] Complete background scheduling for infinite loops.

#### Stage 5: Performance Optimization (v1.0)

- [ ] Implement the arena allocator.
- [ ] Optimize lock-free queues and work stealing.
- [ ] Perform benchmarking and tuning.

## Relationship with Other RFCs

- **RFC-001**: Extends side-effect handling and concurrency levels, replacing automatic fallback
  with context-based optimization.
- **RFC-008**: Supplements runtime support for dynamic modules and FFI while preserving the
  decoupled scheduler design.
- **RFC-018**: Elaborates DAG construction and scheduler implementation, adding Phi nodes and
  dynamic expansion.

## Appendix: Design Decision Record

| Decision                                              | Resolution                                                                   | Date       | Author |
| ----------------------------------------------------- | ---------------------------------------------------------------------------- | ---------- | ------ |
| Dynamic modules provide a metadata contract           | Adopt metadata files and runtime binding                                     | 2026-03-14 | Chenxu |
| FFI defaults to the `@block` fallback                 | Yes; developers may annotate incrementally                                   | 2026-03-14 | Chenxu |
| Context-based optimization replaces static thresholds | Intelligent decisions based on out-degree, side effects, and related factors | 2026-03-14 | Chenxu |
| Introduce Phi nodes for conditional branches          | Inspired by SSA; dynamically select a branch                                 | 2026-03-14 | Chenxu |
| Dynamic loop expansion                                | Instantiate iterations on demand and support dependency serialization        | 2026-03-14 | Chenxu |
| Use arena allocation for short-lived nodes            | Improve memory efficiency and cache locality                                 | 2026-03-14 | Chenxu |

## References

- [RFC-001: Spawn Model and Error Handling System](001-concurrent-model-error-handling.md)
- [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](../accepted/008-runtime-concurrency-model.md)
- [RFC-018: LLVM AOT Compiler and L3 Transparent Concurrency Design](../accepted/018-llvm-aot-compiler.md)
- [RFC-021: Library-Driven FFI Extensions and Cross-Language Invocation Support](021-library-driven-ffi-extension.md)
- [SSA Form and Phi Function](https://en.wikipedia.org/wiki/Static_single_assignment_form)
- [Chase-Lev Deque](https://en.wikipedia.org/wiki/Double-ended_queue#Chase-Lev_deque)

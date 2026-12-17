---
title: 'RFC-024: spawn-Based Structured Parallelism Semantics'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-06-05'
updated: '2026-12-17 (Typed Capture, Task Scope, and Result Protocol)'
issue: '#89, #640'
impl_status: 'not-started'
---

# RFC-024: spawn-Based Structured Parallelism Semantics

> **Implementation Status**: The joint revision in #640 has been accepted, but the migration
> implementation has not yet started. RFC-032's unified expression lowering will be integrated with
> this migration into the TaskScope/Future protocol.

This RFC defines the task decomposition, capture, result, error, and scope semantics of `spawn`.
[RFC-032](../review/032-spawn-unified-expression.md) defines the unified expression syntax and AST
representation, while [RFC-008](008-runtime-concurrency-model.md) defines the scheduler and runtime
organization.

## Abstract

Ordinary code executes according to the language's evaluation order. `spawn <expr>` creates a
structured task scope. The shape of the expression determines the granularity of task decomposition.
When the scope closes, it waits for all child tasks and provides the results to the enclosing scope.

This RFC uses **TaskScope** to refer to the task-scope protocol and **Future** to refer to the
task-result protocol. Both are carried by standard-library types and a minimal runtime ABI. The
`spawn` sugar and the library task API share this protocol.

```text
spawn <expr>
  → 构造类型化捕获环境
  → 通过 TaskScope 提交任务
  → 生成 Future 与结果值
  → close（join 全部子任务）后向外传播结果
```

Task dependencies arise from ordinary expression evaluation, Future readiness and reads, scope
joins, and explicit synchronization. The scheduler schedules task execution based on these
dependencies.

## 1. spawn Expressions

### 1.1 Task Decomposition

| Expression Shape                | Task Submission                                                                                    | Result                                                |
| ------------------------------- | -------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `spawn { a, b, c }`             | Each direct subexpression is submitted as a task                                                   | Combines the subexpression results in source order    |
| `spawn for x in items { body }` | One task is submitted per iteration                                                                | Collects results in the order of the iteration inputs |
| `spawn while cond { body }`     | One task is submitted per iteration; the condition is evaluated in the parent scope in while order | Settles results in iteration order                    |
| `spawn if c { a } else { b }`   | The condition is evaluated in the parent scope, and the selected branch is submitted as a task     | Produces the result of the selected branch            |
| `spawn call(x)`                 | The call is submitted as a task                                                                    | Produces the call result                              |
| `spawn expr`                    | The expression is submitted as a task                                                              | Produces the expression result                        |

Each task retains ordinary expression evaluation order internally. Cross-task data readiness is
represented by Future, and the task scope provides unified result collection and join.

`spawn while` advances by "evaluating the condition and submitting the current iteration." When
evaluating the condition for iteration N+1, tasks from the first N iterations may still be running.
Programs that need to use a previous iteration's result to determine subsequent iterations retain
the corresponding Future through the library task API and read it explicitly in the condition.
Shared state between the condition and task body follows the same capture and access proof.
TaskScope submission operations can provide backpressure, and close waits for all submitted tasks.

```yaoxiang
(left, right) = spawn {
    fetch(left_url),
    fetch(right_url)
}

results = spawn for item in items {
    process(item)
}
```

The first example submits two fetch tasks and waits for both results. The second example submits a
processing task for each element, with the results ordered according to the iteration order of
`items`.

### 1.2 Scope and Local Bindings

A task body establishes a local lexical scope. New bindings within the task belong to that task, and
their Drop is performed when the task ends. Outer bindings enter the task through the capture
environment.

```yaoxiang
x = 10
result = spawn {
    x = 20
    compute(x)
}
print(x)
```

The `x` inside the task body is a local binding, and the outer `x` retains its original value. A
`for` iteration binding is created for each iteration and settled when that iteration's task ends.

### 1.3 TaskScope Protocol

TaskScope owns the tasks submitted during its lifetime and is responsible for the following:

1. Storing the capture environments and result slots required by the tasks;
2. Submitting tasks to the runtime and returning the corresponding Future;
3. Waiting for all tasks to complete when the scope closes;
4. Collecting values in public order or propagating errors;
5. Completing the Drop of task and scope resources on normal return, early return, and error paths.

The library task API directly expresses the same protocol. The `spawn` sugar generates the
environment, submission, result composition, and close call, while task semantics are determined by
the same type contract.

### 1.4 Future Protocol

A Future represents a task's readiness state, result read, and error result. Reading a Future
establishes a data dependency from the task completion point to the read point.

A Future's type contains the result type, error type, and cross-task capabilities. After the result
is read, Move, ValueCopy, or Dup is performed according to that type, and the task result slot is
then settled according to the protocol.

Joining or reading a single Future settles the corresponding task. TaskScope continues to manage the
remaining tasks and their borrow facts; the parent-path capabilities remain constrained by the
scope.

The `spawn` sugar can compose Future reads with scope close, eliminating repetitive boilerplate.
Library code can manipulate a Future directly to express pipelines, channels, and explicit readiness
dependencies.

## 2. Capture and Cross-Task Capabilities

### 2.1 Typed Capture Environment

The compiler constructs the capture environment based on the outer bindings used by the task body.
Environment fields record the access path, mode of use, origin, and task scope; the field types
determine the capture behavior.

| Capture Form          | Type and Proof Contract                                                                                        | Parent-Scope Behavior                             |
| --------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| ValueCopy             | Produces an independent copy of the value                                                                      | The source binding remains usable                 |
| Move value            | Ownership is moved into the environment                                                                        | The source binding becomes moved                  |
| Dup handle            | The type has Dup and the required cross-task capability                                                        | Each handle performs Drop separately              |
| `&T` scope borrow     | The owner spans the entire TaskScope, and the source remains read-only during the task                         | Full access is restored after close               |
| `&mut T` scope borrow | The access paths are mutually exclusive and provide exclusive access, and the owner spans the entire TaskScope | Parent-path capabilities are restored after close |
| Future                | The result and error types satisfy task-boundary constraints                                                   | The read point establishes a dynamic dependency   |
| Proof gap             | Reports an unresolved capture or access proposition                                                            | Provides the task and source locations            |

Cross-task capabilities are general type constraints. Aggregate types derive them recursively from
their fields, generic types express them as parameter constraints, and library types provide them
through public implementations.

Struct, List, and Dict enter the environment according to their own Move/Dup contracts. Shared
write-back is handled by library types with mutable-access and synchronization contracts.

### 2.2 Move and Dup

Move capture transfers ownership of the source value to the task. Any subsequent read of the source
path then produces an ownership diagnostic.

```yaoxiang
data = load_data()
result = spawn {
    process(data)
}
```

Dup capture generates a copy operation according to the handle type. To cross a task boundary, the
type must also provide the required cross-task capability. Atomic shared handles satisfy this
constraint through their own implementations.

When multiple tasks obtain the same shared handle, each task holds its own handle value. Each task
performs Drop when it ends, and the final strong holder destroys the payload according to the shared
type's contract.

### 2.3 Scope Borrows

When a read-only borrow enters a child task, the prover checks that the owner spans the entire
TaskScope and keeps the source frozen through close. The parent task regains write capability after
close.

When a mutable borrow enters a child task, the prover checks mutual exclusion of access paths across
tasks, as well as the parent's access constraints within the scope. Field-level path splitting
allows multiple tasks to process independent fields separately. close reclaims the child task tokens
and restores the parent-path capabilities.

Nested scopes use the same source, access path, and liveness facts. After the inner close completes,
its result participates in the outer evaluation, and the outer scope then proceeds with its own
close.

### 2.4 Cross-Module Task API

The exported signatures of the task API include the capture environment, result, error, access
capabilities, and cross-task constraints. Callers derive capture proofs from the signatures, and
library implementation bodies satisfy the same contract.

Generic task constraints share a representation with RFC-011's type-parameter and derivation rules.
Ownership and borrow facts follow RFC-009 and RFC-009a.

## 3. Resource Access and Explicit Coordination

### 3.1 Type Signatures Carry Access Capabilities

Resource types declare read, write, mutual-exclusion, synchronization, and release capabilities in
function and method signatures. The prover combines access paths, alias relationships, and task
scopes to validate concurrent operations.

Files, URLs, databases, and consoles are coordinated through the access contracts of their
respective library types. Path strings, URL text, and other resource keys participate in evaluation
as ordinary values, while the scheduler consumes task and result dependencies.

### 3.2 Conditions for Parallel Execution

A task may execute in parallel when any of the following conditions holds:

- The access paths do not overlap;
- All tasks hold only compatible read-only capabilities;
- The library type provides a synchronization contract that covers payload access;
- A Future, channel, or other explicit dependency establishes the required ordering.

When a write conflict or proof gap exists, the compiler reports the affected tasks, access paths,
and source locations. A program can instead use sequential evaluation, an explicit result
dependency, Mutex, Channel, or a shared type with synchronization semantics.

Atomic shared handles expose count atomicity and payload-access capability separately. Mutable
payload access is provided by the corresponding lock, channel, or interior-mutability contract.

### 3.3 Backend Consistency

The VM and AOT use the same capture environment, task result, access capabilities, and Drop
contract. Task creation, waiting, and result and error transfer are performed through a minimal
runtime ABI.

Calls involving shared handles and the task library use ordinary Call/CallDyn lowering. Backends
consume generic type facts and proof results, and emit positional build diagnostics for forms
outside the declared supported set.

## 4. Results, Errors, and close

### 4.1 Result Ordering

TaskScope organizes results in task-submission order. `spawn {}` uses the order of direct
subexpressions, `spawn for` and `spawn while` use iteration order, and `spawn if` produces the
result of the selected branch.

The number of workers and the task start and completion times affect execution scheduling, while
result composition and error selection retain the public ordering described above.

### 4.2 Error Propagation

The `?` in a task body ends the current task with an error result and writes the error to the
corresponding Future. When TaskScope closes, it performs the following steps:

1. Waiting for all submitted tasks to complete;
2. Reading results in task-submission order;
3. Propagating the first error encountered, or combining all successful values;
4. Settling the remaining results, Futures, capture environment, and scope resources according to
   their respective types.

When multiple tasks fail, the first error in submission order becomes the error of the `spawn`
expression. Error propagation occurs after all submitted tasks have completed.

Task errors in `spawn while` follow the same close rules. A program that needs a task error to
affect a subsequent condition reads the corresponding Future in the condition, bringing the wait and
error-propagation points into the source code.

When condition, iterator, or parent-scope evaluation produces an error, control flow enters
TaskScope close. close waits for submitted tasks and settles resources, then propagates the error to
the enclosing scope.

Explicit `return`, early error propagation, and nested-scope exit all follow the same close path.

### 4.3 close and Borrow Restoration

After TaskScope close has joined all child tasks, the compiler restores the capabilities in the
parent scope that were frozen or split by task borrows. Scope borrows are released as child tasks
end, while owning environment fields are dropped according to their types.

Before close, TaskScope manages task results that have not yet been read and child tasks that are
still executing. Task-result escape is expressed by Future and the result type; escaped values carry
their own ownership and cross-task contract.

## 5. Proofs and Code Generation

The compiler generates the following obligations at task boundaries:

- Captured values have the required Move, Dup, or ValueCopy capabilities;
- Captured types satisfy the cross-task constraints;
- Borrow owners span TaskScope;
- Mutable access paths are mutually exclusive;
- Future reads match the result types;
- Every exit path completes close, Release, and Drop.

Proof results follow RFC-027:

| Result      | Compiler Behavior                                               |
| ----------- | --------------------------------------------------------------- |
| `Proved`    | Generates task-submission and result-reading code               |
| `Disproved` | Reports the counterexample, conflicting tasks, and access paths |
| `Unproven`  | Reports the unresolved proposition, reason, and source location |

Proofs and certificates are erased before code generation. The solver and proof producers provide
candidate evidence, which the kernel verifies before yielding an allow conclusion.

`spawn` lowering generates an explicit environment, ordinary library calls, Future result
operations, and generic Dup/Drop. The runtime receives the task closure, result slots, and
dependencies; the scheduling policy remains an implementation detail of the runtime.

## 6. Runtime Semantics

The scheduler is responsible for worker management, the ready queue, work stealing, and thread
configuration. Single-worker and multi-worker configurations share task, result, error, and join
semantics.

The runtime provides primitives for task creation, waiting, result writing, and error passing. The
native scheduler and unsafe primitives are part of the trusted ABI, and library types build
structured interfaces on top of them.

Backend equivalence is defined by the observable behavior of the same program: result values, result
ordering, error selection, the number of resource releases, and access capabilities after
restoration to the parent scope remain consistent.

## 7. Comprehensive Example

```yaoxiang
process_all: (items: List(Item)) -> List(Result) = {
    results = spawn for item in items {
        transform(item)
    }
    return results
}

load_pair: (left_url: Url, right_url: Url) -> Pair = {
    pair = spawn {
        fetch(left_url)?,
        fetch(right_url)?
    }
    return pair
}
```

`process_all` creates a task for each element and returns the results in input order. `load_pair`
returns the combined value after both tasks finish or propagates the first error in submission
order. The return signatures of both functions carry ownership of the results, and callers receive
them under the ordinary Move/Dup rules.

## References

- [Issue #640: Joint Revision on Shared Ownership and Structured Parallelism](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](008-runtime-concurrency-model.md)
- [RFC-009: Ownership Model](009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic Type System](011-generic-type-system.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)
- [RFC-032: spawn Unified Expression Modifier](../review/032-spawn-unified-expression.md)

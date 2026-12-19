---
title: 'RFC-024: spawn-Based Structured Parallelism Semantics'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-06-05'
updated: '2026-12-17 (typed capture, task scopes, and result protocol)'
issue: '#89, #640'
impl_status: 'not-started'
---

# RFC-024: spawn-Based Structured Parallelism Semantics

> **Implementation status**: The joint revision #640 has been accepted, but implementation of the
> migration has not yet begun. RFC-032's unified expression lowering is integrated into the
> TaskScope/Future protocol as part of this migration.

This document defines the task decomposition, capture, result, error, and scope semantics of
`spawn`. [RFC-032](../review/032-spawn-unified-expression.md) defines the unified expression syntax
and AST representation, while [RFC-008](008-runtime-concurrency-model.md) defines scheduler and
runtime organization.

## Summary

Ordinary code executes according to the language's evaluation order. `spawn <expr>` creates a
structured task scope. The shape of the expression determines the granularity of task decomposition;
when the scope closes, it waits for all child tasks and provides the result outward.

This document uses **TaskScope** to refer to the task scope protocol and **Future** to refer to the
task result protocol. Both are backed by standard library types and a minimal runtime ABI; `spawn`
sugar and the library task API share this protocol.

```text
spawn <expr>
  → 构造类型化捕获环境
  → 通过 TaskScope 提交任务
  → 生成 Future 与结果值
  → close（join 全部子任务）后向外传播结果
```

Task dependencies arise from ordinary expression evaluation, Future readiness and reads, scope
joins, and explicit synchronization. The scheduler arranges task execution according to these
dependencies.

## 1. spawn Expressions

### 1.1 Task Decomposition

| Expression Shape                | Task Submission                                                                                         | Result                                         |
| ------------------------------- | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `spawn { a, b, c }`             | Each direct subexpression is submitted as a task                                                        | Combines subexpression results in source order |
| `spawn for x in items { body }` | One task is submitted for each iteration                                                                | Collects results in iteration input order      |
| `spawn while cond { body }`     | One task is submitted per iteration; the condition is evaluated in the parent scope in while-loop order | Settles results in iteration order             |
| `spawn if c { a } else { b }`   | The condition is evaluated in the parent scope, and the selected branch is submitted as one task        | Produces the selected branch's result          |
| `spawn call(x)`                 | The call is submitted as one task                                                                       | Produces the call result                       |
| `spawn expr`                    | The expression is submitted as one task                                                                 | Produces the expression result                 |

Each task retains the ordinary expression evaluation order internally. Cross-task data readiness is
represented by Future, and the task scope provides unified result collection and joining.

`spawn while` advances in the order "evaluate the condition, then submit the current iteration."
When the condition is evaluated for the N+1st time, tasks from the first N iterations may still be
running. A program that needs previous results to determine later iterations retains the
corresponding Futures through the library task API and reads them explicitly in the condition.
Shared state between the condition and the task body follows the same capture and access proof.
TaskScope submissions may provide backpressure, and close waits for all submitted tasks.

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
processing task for each element, and the result order corresponds to the iteration order of
`items`.

### 1.2 Scopes and Local Bindings

The task body establishes a local lexical scope. New bindings inside the task are owned by that task
and run Drop when the task ends. Outer bindings enter the task through the capture environment.

```yaoxiang
x = 10
result = spawn {
    x = 20
    compute(x)
}
print(x)
```

The `x` inside the task body is a local binding, and the outer `x` retains its original value. The
`for` iteration binding is created for each iteration and settled when that iteration's task ends.

### 1.3 TaskScope Protocol

TaskScope owns the tasks submitted during its lifetime and has the following responsibilities:

1. Store the capture environments and result slots required by the tasks;
2. Submit tasks to the runtime and return the corresponding Futures;
3. Wait for all tasks to complete when the scope closes;
4. Collect values or propagate errors in the public order;
5. Run Drop for tasks and scope resources on normal returns, early returns, and error paths.

The library task API directly expresses the same protocol. `spawn` sugar is responsible for
generating the environment, performing submissions, composing results, and invoking close; task
semantics are determined by the same type contract.

### 1.4 Future Protocol

A Future represents a task's readiness state, result reads, and error result. Reading a Future
establishes a data dependency from the task's completion point to the read site.

The type of a Future contains its result type, error type, and cross-task capabilities. After a
result is read, Move, ValueCopy, or Dup is performed according to that type, and the task's result
slot is then settled according to the protocol.

Joining or reading an individual Future settles the corresponding task. TaskScope continues to
manage the remaining tasks and their borrow facts, while parent-path capabilities remain constrained
by the scope.

`spawn` sugar can combine Future reads with scope closure, eliminating repetitive boilerplate.
Library code can manipulate Future directly to express pipelines, channels, and explicit readiness
dependencies.

## 2. Capture and Cross-Task Capabilities

### 2.1 Typed Capture Environment

The compiler constructs the capture environment according to the outer bindings used by the task
body. Environment fields record the access path, usage mode, source, and task scope, while field
types determine capture behavior.

| Capture Form          | Type and Proof Contract                                                                     | Parent Scope Behavior                             |
| --------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| ValueCopy             | Produces an independent copy of the value                                                   | The source binding remains usable                 |
| Move value            | Ownership is moved into the environment                                                     | The source binding becomes moved                  |
| Dup handle            | The type provides Dup and the required cross-task capability                                | Each handle is dropped separately                 |
| `&T` scope borrow     | The owner spans the entire TaskScope, and the source remains read-only during the tasks     | Full access is restored after close               |
| `&mut T` scope borrow | Access paths are mutually exclusive and exclusive, and the owner spans the entire TaskScope | Parent-path capabilities are restored after close |
| Future                | The result type and error type satisfy the task boundary constraints                        | The read site establishes a dynamic dependency    |
| Proof gap             | Reports an unresolved capture or access proposition                                         | Provides the task and source locations            |

The cross-task capability is named `TaskSafe`. Aggregate types derive it recursively, generic types
express it as a parameter constraint, and library types provide it through public implementations.

Struct, List, and Dict enter the environment according to their own Move/Dup contracts. Shared
write-back is provided by library types that have mutable-access and synchronization contracts.

### 2.2 Move and Dup

Move capture transfers ownership of the source value to the task. Any subsequent read of the source
path produces an ownership diagnostic.

```yaoxiang
data = load_data()
result = spawn {
    process(data)
}
```

Dup capture performs a copy step according to the handle type. When crossing a task boundary, the
type must also provide the required cross-task capability. Atomic shared handles satisfy this
constraint through their own implementations.

When multiple tasks receive the same shared handle, each task holds its own handle value. Each
handle is dropped when its task ends, and the final strong holder destroys the payload according to
the shared type's contract.

### 2.3 Scope Borrows

When a read-only borrow enters a child task, the prover checks that the owner spans the entire
TaskScope and freezes the source until close. The parent regains write capability after close.

When a mutable borrow enters a child task, the prover checks that access paths between tasks are
mutually exclusive and that the parent's access constraints hold within the scope. Field-level path
splitting allows multiple tasks to process independent fields separately. close reclaims child task
tokens and restores parent-path capabilities.

Nested scopes use the same source, access path, and liveness facts. After the inner close completes,
its result participates in outer evaluation, and the outer scope then continues with its own close.

### 2.4 Cross-Module Task API

The exported signatures of the task API include the capture environment, result, error, access
capabilities, and cross-task constraints. Callers generate capture proofs according to the
signatures, and library implementation bodies satisfy the same contract.

General task constraints share a representation with RFC-011's type parameters and derivation rules.
Ownership and borrow facts follow RFC-009 and RFC-009a.

## 3. Resource Access and Explicit Coordination

### 3.1 Access Capabilities in Type Signatures

Resource types declare read, write, mutual-exclusion, synchronization, and release capabilities in
function and method signatures. The prover checks parallel operations in conjunction with access
paths, alias relationships, and task scopes.

Files, URLs, databases, and consoles are coordinated through the access contracts of their
respective library types. Path strings, URL text, and other resource keys participate in evaluation
as ordinary values, and the scheduler consumes task and result dependencies.

### 3.2 Conditions for Parallel Execution

A task may execute in parallel when any of the following conditions is met:

- The access paths do not overlap;
- All tasks hold only compatible read-only capabilities;
- The library type provides a synchronization contract covering payload accesses;
- A Future, channel, or other explicit dependency has established the required ordering.

When a write conflict or proof gap exists, the compiler reports the relevant tasks, access paths,
and source locations. A program may use sequential evaluation, explicit result dependencies, Mutex,
Channel, or shared types with synchronization semantics.

Atomic shared handles expose count atomicity and payload access capabilities separately. Mutable
payload access is provided by the corresponding lock, channel, or internal-mutability contract.

### 3.3 Backend Consistency

The VM and AOT use the same capture environment, task results, access capabilities, and Drop
contract. Task creation, waiting, result passing, and error propagation are performed through a
minimal runtime ABI.

Shared handles and task library calls use ordinary Call/CallDyn lowering. Backends consume generic
type facts and proof results, and emit build diagnostics with locations for forms outside the
declared supported set.

## 4. Results, Errors, and close

### 4.1 Result Ordering

TaskScope organizes results in task submission order. `spawn {}` uses direct subexpression order,
`spawn for` and `spawn while` use iteration order, and `spawn if` produces the selected branch's
result.

The number of workers, task start times, and completion times affect execution scheduling, while
result composition and error selection preserve the public ordering described above.

### 4.2 Error Propagation

The `?` in a task body ends the current task with an error result and writes the error to the
corresponding Future. When TaskScope closes, it performs the following steps:

1. Wait for all submitted tasks to complete;
2. Read results in task submission order;
3. Propagate the first error encountered, or combine all successful values;
4. Settle the remaining results, Futures, capture environment, and scope resources according to
   their respective types.

When multiple tasks fail, the first error in submission order becomes the error of the `spawn`
expression. Error propagation occurs after all submitted tasks have completed.

Task errors from `spawn while` follow the same close rules. A program that needs a task error to
affect subsequent conditions reads the corresponding Future in the condition, making the wait and
error propagation points explicit in the source.

When the condition, iterator, or parent-scope evaluation produces an error, control flow enters
TaskScope close. close waits for the submitted tasks and settles the resources, then propagates the
error outward.

Explicit `return`, early error propagation, and nested scope exit all go through the same close
path.

### 4.3 close and Borrow Restoration

After TaskScope close completes the join of all child tasks, the compiler restores parent-scope
capabilities that were frozen or split by task borrows. Scope borrows are released as child tasks
end, and owning environment fields are dropped according to their types.

Before close, TaskScope manages task results that have not yet been read and child tasks that are
still running. Task result escape is expressed by Future and the result type; escaped values carry
their own ownership and cross-task contract.

## 5. Proofs and Code Generation

The compiler generates the following obligations at task boundaries:

- Captured values have the required Move, Dup, or ValueCopy capabilities;
- Captured types satisfy the cross-task constraints;
- Borrow owners span the entire TaskScope;
- Mutable access paths are mutually exclusive;
- Future reads match the result type;
- Every exit path completes close, Release, and Drop.

Proof results follow RFC-027:

| Result      | Compilation Behavior                                            |
| ----------- | --------------------------------------------------------------- |
| `Proved`    | Generates task submission and result-reading code               |
| `Disproved` | Reports the counterexample, conflicting tasks, and access paths |
| `Unproven`  | Reports the unresolved proposition, reason, and source location |

Proofs and certificates are erased before code generation. The solver and proof producers provide
candidate evidence, which the kernel verifies to form a conclusion that permits execution.

`spawn` lowering generates an explicit environment, ordinary library calls, Future result
operations, and generic Dup/Drop. The runtime receives task closures, result slots, and dependency
relationships, while scheduling policy remains a runtime implementation detail.

## 6. Runtime Semantics

The scheduler is responsible for worker management, ready queues, work stealing, and thread
configuration. Single-worker and multi-worker configurations share the same task, result, error, and
join semantics.

The runtime provides primitives for task creation, waiting, result writing, and error propagation.
The native scheduler and unsafe primitives constitute a trusted ABI, and library types build
structured interfaces on top of them.

Backend equivalence is defined by the observable behavior of the same program: result values, result
ordering, error selection, resource release counts, and access capabilities after parent-scope
restoration must remain identical.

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
order. Both functions' return signatures carry ownership of the results, and callers receive them
under the ordinary Move/Dup rules.

## References

- [Issue #640: Joint Revision of Shared Ownership and Structured Parallelism](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-008: Runtime Concurrency Model and Decoupled Scheduler Design](008-runtime-concurrency-model.md)
- [RFC-009: Ownership Model](009-ownership-model.md)
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic Type System](011-generic-type-system.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)
- [RFC-032: Unified spawn Expression Modifier](../review/032-spawn-unified-expression.md)

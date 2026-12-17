---
title: 'RFC-009: Ownership Model Design'
status: 'Accepted'
author: 'Chen Xu'
created: '2025-01-08'
updated: '2026-12-17 (Type-Driven Sharing and Standard Library Resource Policies)'
issue: '#126, #640'
impl_status: 'not-started'
---

# RFC-009: Ownership Model Design

> **Implementation status**: The joint revision for #640 has been accepted, but the migration
> implementation has not yet begun.

## Abstract

This RFC defines YaoXiang’s ownership, borrowing, copying, and resource-release semantics. The use
of a value is expressed by its type, and the compiler uses type contracts to carry out ownership
transfer, copying, borrow checking, and destruction.

| Mechanism       | Usage                                        | Semantics                                                                 |
| --------------- | -------------------------------------------- | ------------------------------------------------------------------------- |
| Move            | By default                                   | Transfers ownership of a value                                            |
| ValueCopy       | Automatically for primitive values           | Produces an independent copy of the value                                 |
| Dup             | Automatically according to the type contract | Duplicates a handle or token and settles the corresponding resource steps |
| Clone           | Explicit `clone()` call                      | Creates an independent deep copy                                          |
| `&T`            | Borrow                                       | Provides a copyable read-only access token                                |
| `&mut T`        | Borrow                                       | Provides a linear exclusive read/write token                              |
| `unsafe` + `*T` | Explicit systems programming                 | Provides raw-pointer operations whose safety is guaranteed by the caller  |

The sharing policy is determined at the type declaration or construction site. Subsequent
assignments, argument passing, returns, and aggregate derivation follow the Dup/Drop contract
exposed by that type. The standard library accordingly provides local sharing, atomic sharing, Weak,
regions, and other resource policies.

`Shared(T)` in this document is an example shared-handle name. The final module, type, and function
names are determined by the standard library API design.

## 1. Ownership and Use of Values

### 1.1 Move

Assignments, argument passing, and returns move ownership by default. The receiver assumes the
value’s representation and destruction responsibility, while the source binding enters a moved
state; reading the source binding again produces a compile-time diagnostic.

```yaoxiang
p = Point(1.0, 2.0)
q = p
use(q)
```

Variable rebinding establishes a new ownership lifetime. The new binding retains the type declared
for the variable, and the old value is settled according to its own Drop contract.

Function signatures directly express the flow of ownership:

```yaoxiang
process: (p: Point) -> Point = {
    p.transform()
    p
}
```

`process` consumes a `Point` and returns a `Point`. The caller assumes responsibility for the
returned value according to the signature.

### 1.2 ValueCopy, Dup, and Clone

The three copying semantics separately answer how value independence and resource sharing are
determined:

| Category  | Copy relationship                                                  | Invocation                                                | Typical types                       |
| --------- | ------------------------------------------------------------------ | --------------------------------------------------------- | ----------------------------------- |
| ValueCopy | Two values are fully independent                                   | Automatically on assignment, argument passing, and return | Int, Float, Bool, Char, Range       |
| Dup       | A handle or access source is shared according to the type contract | Automatically on assignment, argument passing, and return | `&T`, shared handles, String, Bytes |
| Clone     | Two values own independent data                                    | Explicit invocation                                       | Types that implement Clone          |

Dup and Drop are provided by type implementations. The compiler lowers assignments, argument
passing, returns, branch joins, and scope exits to generic Dup/Drop calls, and all library types
share the same fallback rules.

Each type’s Dup/Drop contract exposes the following information:

- The resource steps performed during copying and release;
- Time, allocation, and atomic-operation costs;
- Failure channels and termination constraints;
- Cross-task capabilities and payload access capabilities.

Implicit Dup performs the resource-management steps specified by the contract. Workload operations
are expressed through explicit methods, so ordinary copying retains predictable costs and behavior.

### 1.3 Aggregate Type Derivation

struct and tuple types recursively derive their usage semantics from their fields:

1. If every field is either ValueCopy or Dup, the aggregate type derives Dup.
2. If any field is Move or a linear type, the aggregate type uses Move.
3. Named field types participate in the decision after expansion; cyclic definitions are
   conservatively treated as Move.
4. Generic aggregates express field capabilities as constraints on type parameters.
5. Standard library containers specify their own copying and release semantics through exposed type
   contracts.

The derivation results become part of the type’s cross-module signature. Callers generate code
according to the signature, while derivations within implementation bodies are responsible for
optimizing layout and proving erasure.

### 1.4 Relationship to Binding Quantifiers

Move corresponds to linear use in the binding quantifier `q ∈ {0, 1, ω}`, whereas Dup and ValueCopy
can both correspond to unrestricted use. Dup duplicates a handle and performs the resource steps
defined by its type, while ValueCopy produces an independent copy of the value. `q = 0` indicates
that the binding participates only in compile-time computation and is erased at runtime.

Use and erasure analysis produce q facts, exported signatures carry q, and call sites and
implementation headers check them accordingly. The quantifier describes the number of times a
binding is used, whereas Dup/Drop describe runtime resource steps; both kinds of information are
retained separately during type checking and code generation.

## 2. Borrowing Tokens

### 2.1 Types and Permissions

`&T` and `&mut T` are compile-time access tokens. They record the data source and access
permissions, and are erased before code generation.

| Token    | Usage property | Access relationship while live                                         |
| -------- | -------------- | ---------------------------------------------------------------------- |
| `&T`     | Dup            | The source remains read-only, and multiple read-only views can coexist |
| `&mut T` | Linear         | The source is exclusively read and written through the token           |

A frozen source makes Dup valid for `&T`. Exclusive access keeps `&mut T` linear.

Function parameter declarations specify the required permissions, and the call site creates a borrow
according to the signature:

```yaoxiang
Point.print: (self: &Point) -> Void = {
    print(self.x)
    print(self.y)
}

Point.shift: (self: &mut Point, dx: Float, dy: Float) -> Void = {
    self.x = self.x + dx
    self.y = self.y + dy
}

p = Point(1.0, 2.0)
p.print()
p.shift(1.0, 1.0)
p.print()
```

The call site must satisfy the parameter type, source liveness, and access permissions
simultaneously. When multiple candidate signatures exist, the matching order is `&T`, `&mut T`, and
Move; subsequent use relationships participate in selecting a Move candidate.

### 2.2 Sources, Returns, and Storage

Borrowing tokens can serve as return values and struct fields. Type signatures record the source
parameters and access paths of returned or field tokens, and callers use these to validate owner
liveness.

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}
```

This signature indicates that both results are derived from `self`. A field token additionally
records its field path, such as `self.x`. Cross-module calls use exported source relationships, and
the type checker establishes call-site facts accordingly.

Borrowing types in source code retain the forms `&T` and `&mut T`. The compiler’s internal branding
records owners, derivation paths, and scope relationships, carrying lifetime information.

### 2.3 Liveness and Conflict Proofs

A token’s liveness extends from its creation point to its last use. Field derivation forms a
branding tree, and parent-child paths identify overlapping accesses.

The compiler generates the following ownership and borrowing propositions:

- Read after move;
- Access after release;
- Write through a read-only source;
- Conflict between a live read-only token and an exclusive token;
- Source liveness for a returned or stored token;
- Borrow persistence and path mutual exclusion within a task scope.

Branch joins retain the facts that hold across all paths. Loops establish back-edge facts through
fixed points and path conditions. Normal returns, early returns, and error propagation settle the
same liveness and Drop facts.

Proof results follow the three-valued contract in RFC-027:

| Result      | Compiler behavior                                                  |
| ----------- | ------------------------------------------------------------------ |
| `Proved`    | Accept the ownership or borrowing obligation                       |
| `Disproved` | Report the counterexample, conflicting access, and source location |
| `Unproven`  | Report the unresolved proposition, reason, and source location     |

See [RFC-009a](009a-borrow-proof-pipeline.md) for the detailed liveness algorithm, and
[RFC-027](027-compile-time-evaluation-types.md) for certificates and kernel rules.

### 2.4 Lambdas and Task Environments

A lambda’s outer data comes from explicit parameters or values fixed at the creation point. The type
carried by the function value includes its environment and resource contract.

The `spawn` sugar constructs an explicit environment for the task body. Move, Dup, and scoped
borrows can all enter a task; see [RFC-024](024-concurrency-model.md) for the specific capture
conditions and scope-closing rules.

## 3. Standard Library Sharing and Resource Policies

### 3.1 Policy Determined at Construction

A shared handle is an ordinary library type. The construction expression selects a policy, and the
handle type stores that selection:

```yaoxiang
p = Point(1.0, 2.0)
shared = Shared(p)

first = shared
second = shared
use(first)
use(second)
```

In this example, `Shared(p)` consumes `p` and returns a shared handle. The two assignments duplicate
the handle according to the Dup contract of that handle type, and the use sites retain the same
sharing policy.

The standard library can provide local shared handles and atomic shared handles separately. The type
signatures of both expose counting costs, cross-task capabilities, and payload access modes. Callers
obtain the corresponding behavior by selecting a type.

### 3.2 Drop and Release

Every resource-owning value performs exactly one Drop according to its own type, and the Drop of an
aggregate recursively settles each field. The compiler generates corresponding calls on the
following paths:

- Normal termination of a lexical scope;
- Explicit return and `?` error propagation;
- Branch, loop, and Phi joins;
- Destruction of aggregate fields and closure environments;
- Task completion and task scope closure.

The Drop of a shared handle performs one release, and the last strong holder performs one payload
destroy. The payload memory, control block, and death marker are each released according to their
type contracts. Releases of borrows, trivial Drops for ValueCopy, and resource releases for shared
handles all use the common destruction pipeline.

### 3.3 Weak

Weak is provided by the standard library. A weak handle expresses an observation relationship, while
a strong handle expresses a keep-alive relationship.

The upgrade operation returns an optional result:

- The `Some` branch provides a new strong handle and keeps the payload alive for that handle’s
  lifetime;
- The `None` branch indicates that the payload has already been released, and the program handles
  the missing result in that branch.

The construction, upgrade, copying, and release of Weak follow ordinary type signatures and reuse
the common Dup/Drop operations and branch proofs.

When the strong-holder count reaches zero, payload destruction is triggered. The control block or
death marker required to upgrade a Weak remains valid until the weak-holder count reaches zero; if a
region hosts this metadata, it is released uniformly when the region closes.

Atomic shared types place upgrade and the final strong release in the same atomic linearization
order. If upgrade obtains a strong hold first, the payload remains alive; if the strong hold reaches
zero first, the payload enters destruction, and a subsequent upgrade returns None. Concurrent
Dup/Drop for Weak reuses the same atomic counting and metadata protocol.

### 3.4 Strong Cycles and Regions

Strong reference cycles can use Weak, regions, or a dedicated cycle-reclamation strategy. The
selected strategy expresses ownership relationships through the type and construction API.

Region-based reclamation is based on three contracts:

1. The region owns the allocations that participate in reclamation;
2. The type system restricts the escape of region handles and borrows;
3. When the region closes, it completes task joins, settles handles, and performs centralized
   destruction.

The reclamation scope of a task scope is determined by the tasks and region resources it owns.
Shared handles that cross regions follow the lifecycle contracts of their respective types.

## 4. Cross-Module Contracts and Trusted ABI

Type signatures carry the following exposed facts:

- Move, ValueCopy, Dup, Clone, and Drop capabilities;
- Borrowing sources and access paths;
- Cross-task capabilities and task scope constraints;
- Resource reading, writing, synchronization, and release capabilities.

The compiler checks library implementations against their signatures and propagates type, path, and
control-flow facts at call sites. Proofs and certificates are erased before code generation.

Allocation, release, atomic operations, FFI, and task primitives constitute the trusted ABI. Native
implementations are validated through audits and testing, and caller-side proofs verify each
interface’s preconditions and result contracts.

The resource-safety channel uses `Proved` as its condition for allowing execution. Solvers and proof
producers provide candidate evidence, and the kernel verifies the evidence before forming a
conclusion. Proof gaps produce an `Unproven` diagnostic with a source location.

## 5. Raw Pointers and unsafe

Raw pointers are used for FFI, memory layout, and systems programming. Dereferencing and pointer
arithmetic reside in `unsafe` blocks, and the caller guarantees the pointer’s provenance, liveness,
aliasing, and address validity.

```yaoxiang
p = Point(1.0, 2.0)

unsafe {
    ptr: *Point = &p
    (*ptr).x = 0.0
}
```

Safe library interfaces encapsulate internal unsafe operations as public type contracts. Callers
rely on this contract and the results of trusted ABI audits.

## 6. Cost Model

The language core uses ownership and RAII, so execution paths have no global GC pauses. Standard
library resource policies expose their respective reclamation costs and latencies.

| Operation       | Cost source                                                             |
| --------------- | ----------------------------------------------------------------------- |
| Move            | Moves the value’s representation, avoiding a deep copy of the data      |
| ValueCopy       | Copies the value representation; the cost varies with the value’s width |
| `&T` / `&mut T` | Compile-time source and permission checks, erased at runtime            |
| Dup             | Handle and resource steps declared by the type contract                 |
| Drop            | Release steps declared by the type contract                             |
| Clone           | Data copying and allocation performed by the type implementation        |
| Atomic sharing  | Atomic counting and synchronization costs declared by the type contract |
| `unsafe` + `*T` | Address and memory operations on the target machine                     |

Type signatures make sharing and synchronization costs inspectable at API boundaries. The compiler
uses implementation-body information for inlining, layout optimization, and proof erasure.

## Design Decision Record

| Decision                        | Current provision                                                                                       |
| ------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Default ownership               | Assignments, argument passing, and returns use Move; ValueCopy and Dup are determined by the type       |
| Borrowing                       | `&T` provides a read-only Dup token, and `&mut T` provides a linear exclusive token                     |
| Sharing                         | Standard library types determine the policy at construction, and use sites follow the Dup/Drop contract |
| Cross-module resource semantics | Type signatures carry copying, release, access, and cross-task capabilities                             |
| Strong cycles                   | Weak, regions, or a dedicated cycle strategy provides a reclamation contract                            |
| In-task borrowing               | TaskScope provides a lifetime boundary, and close restores parent-path capabilities                     |

## References

- [Issue #640: Joint Revision of Shared Ownership and Structured Parallelism](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic Type System](011-generic-type-system.md)
- [RFC-024: Structured Parallelism Semantics](024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)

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

> **Implementation Status**: The joint revision for #640 has been accepted, but the migration
> implementation has not yet begun.

## Abstract

This RFC defines YaoXiang's ownership, borrowing, copying, and resource-release semantics. A value's
permitted uses are expressed by its type, and the compiler performs ownership transfer, copying,
borrow checking, and destruction according to type contracts.

| Mechanism       | Usage                                                  | Semantics                                                              |
| --------------- | ------------------------------------------------------ | ---------------------------------------------------------------------- |
| Move            | Default                                                | Transfers ownership of the value                                       |
| ValueCopy       | Automatically performed for primitive values           | Produces an independent value copy                                     |
| Dup             | Automatically performed according to the type contract | Copies a handle or token and executes the corresponding resource steps |
| Clone           | Explicitly invoke `clone()`                            | Creates an independent deep copy                                       |
| `&T`            | Borrow                                                 | Provides a copyable read-only access token                             |
| `&mut T`        | Borrow                                                 | Provides a linear exclusive read-write token                           |
| `unsafe` + `*T` | Explicit systems programming                           | Provides raw pointer operations whose safety the caller guarantees     |

The sharing policy is determined at the type declaration or construction site. Subsequent
assignments, argument passing, returns, and aggregate derivation follow the Dup/Drop contract
exposed by that type. Accordingly, the standard library provides local sharing, atomic sharing,
Weak, regions, and other resource policies.

`Shared(T)` in the examples is shorthand for the protocol. The public types are
`std.ownership.LocalShared(T)` and `std.ownership.AtomicShared(T)`, while Weak is
`std.ownership.Weak(S)`.

## 1. Ownership and Use of Values

### 1.1 Move

Assignment, argument passing, and returning move ownership of a value by default. The recipient
takes over the value's representation and destruction responsibility, and the source binding enters
the moved state; reading the source binding again produces a compiler diagnostic.

```yaoxiang
p = Point(1.0, 2.0)
q = p
use(q)
```

Rebinding a variable establishes a new ownership lifetime. The new binding retains the variable's
declared type, while the old value is finalized according to its own Drop contract.

Function signatures directly express the flow of ownership:

```yaoxiang
process: (p: Point) -> Point = {
    p.transform()
    p
}
```

`process` consumes a `Point` and returns a `Point`. The caller takes over the returned value
according to the signature.

### 1.2 ValueCopy, Dup, and Clone

The three copying semantics separately address value independence and resource sharing:

| Category  | Copy Relationship                                                  | Invocation                                                          | Typical Types                       |
| --------- | ------------------------------------------------------------------ | ------------------------------------------------------------------- | ----------------------------------- |
| ValueCopy | The two values are fully independent                               | Automatically performed on assignment, argument passing, and return | Int、Float、Bool、Char、Range       |
| Dup       | A handle or access source is shared according to the type contract | Automatically performed on assignment, argument passing, and return | `&T`、shared handles、String、Bytes |
| Clone     | The two values own independent data                                | Explicit invocation                                                 | Types implementing Clone            |

Dup and Drop are provided by type implementations. The compiler lowers assignments, argument
passing, returns, branch joins, and scope exits to common Dup/Drop calls, with all library types
using the same set of lowering rules.

Each type's Dup/Drop contract exposes the following information:

- The resource steps performed during copying and release;
- The costs of time, allocation, and atomic operations;
- Failure channels and termination constraints;
- Cross-task capabilities and payload access capabilities.

Implicit Dup performs the resource-management steps within the contract. Business operations are
expressed through explicit methods so that ordinary copying retains predictable costs and behavior.

### 1.3 Aggregate Type Derivation

structs and tuples recursively derive their usage mode from their fields:

1. When every field is ValueCopy or Dup, the aggregate type derives Dup;
2. When any field is Move or a linear type, the aggregate type uses Move;
3. Named field types are expanded before participating in the decision, and cyclic definitions
   conservatively use Move;
4. Generic aggregates express field capabilities as constraints on type parameters;
5. Standard library containers specify their own copying and release semantics through public type
   contracts.

The derivation result becomes part of the type's cross-module signature. Call sites generate code
according to the signature, while inference within implementation bodies is responsible for layout
optimization and proof erasure.

### 1.4 Relationship with Binding Quantifiers

Move corresponds to linear use in the binding quantifier `q ∈ {0, 1, ω}`, while both Dup and
ValueCopy can correspond to unrestricted use. Dup copies a handle and executes the resource steps
defined by the type, whereas ValueCopy produces an independent copy of the value. `q = 0` indicates
that the binding participates only in compile-time computation and is erased at runtime.

Use and erasure analyses produce q facts. Exported signatures carry q, and call sites and
implementation headers check them accordingly. A quantifier describes the number of times a binding
is used, while Dup/Drop describes runtime resource steps; both kinds of information are retained
independently during type checking and code generation.

## 2. Borrowing Tokens

### 2.1 Types and Permissions

`&T` and `&mut T` are compile-time access tokens. They record data provenance and access permissions
and are erased before code generation.

| Token    | Use Property | Access Relationship While Live                                         |
| -------- | ------------ | ---------------------------------------------------------------------- |
| `&T`     | Dup          | The source remains read-only, and multiple read-only views may coexist |
| `&mut T` | Linear       | The source is exclusively read and written through the token           |

Freezing the source makes Dup valid for `&T`. Exclusive access keeps `&mut T` linear.

Function parameters declare the required permissions, and the call site creates the borrow according
to the signature:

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

The call site must satisfy the parameter type, provenance liveness, and access permissions. When
multiple candidate signatures exist, the matching order is `&T`, `&mut T`, and Move; subsequent use
relationships participate in selecting Move candidates.

### 2.2 Provenance, Returns, and Storage

Borrowing tokens may be used as return values and struct fields. Type signatures record the source
parameter and access path of a returned or field token, and callers use them to verify owner
liveness.

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}
```

This signature indicates that both results are derived from `self`. A field token additionally
records its field path, such as `self.x`. Cross-module calls use exported provenance relationships,
and the type checker uses them to establish call-site facts.

Borrow types in source code retain the forms `&T` and `&mut T`. The compiler's internal brand
metadata records the owner, derivation path, and scope relationships, carrying lifetime information.

### 2.3 Liveness and Conflict Proofs

A token's liveness extends from its creation point to its last use. Field derivation forms a brand
tree, with parent-child paths used to identify overlapping accesses.

The compiler generates the following ownership and borrowing propositions:

- Reading after a move;
- Access after release;
- Writing through a read-only source;
- A live read-only token conflicting with an exclusive token;
- Liveness of the source of a returned or stored token;
- Borrow persistence and path exclusion within a task scope.

Branch joins retain the facts common to all paths. Loops establish back-edge facts through fixed
points and path conditions. Normal returns, early returns, and error propagation all produce the
same final liveness and Drop facts.

Proof results follow the three-valued contract of RFC-027:

| Result      | Compiler Behavior                                                  |
| ----------- | ------------------------------------------------------------------ |
| `Proved`    | Accept the ownership or borrowing obligation                       |
| `Disproved` | Report the counterexample, conflicting access, and source location |
| `Unproven`  | Report the unresolved proposition, reason, and source location     |

See [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md) for the detailed liveness
algorithm, and [RFC-027: Compile-Time Evaluation Types](027-compile-time-evaluation-types.md) for
certificates and kernel rules.

### 2.4 Lambdas and Task Environments

A lambda's outer data comes from explicit parameters or values fixed at its creation point. The type
carried by a function value includes its environment and resource contract.

The `spawn` sugar constructs an explicit environment for the task body. Move, Dup, and scoped
borrows can all be captured into a task. See
[RFC-024: Structured Parallelism Semantics](024-concurrency-model.md) for the specific capture
conditions and scope-closure rules.

## 3. Standard Library Sharing and Resource Policies

### 3.1 Policy Determined at the Construction Site

A shared handle is an ordinary library type. The construction expression selects the policy, and the
handle type stores that choice:

```yaoxiang
p = Point(1.0, 2.0)
shared = Shared(p)

first = shared
second = shared
use(first)
use(second)
```

In the example, `Shared(p)` consumes `p` and returns a shared handle. The two assignments copy it
according to the Dup contract of the handle type, and the use sites retain the same sharing policy.

The standard library can provide local shared handles and atomic shared handles separately. Their
type signatures expose counting costs, cross-task capabilities, and payload access methods. Callers
obtain the corresponding behavior by selecting a type.

### 3.2 Drop and Release

Every resource-owning value performs exactly one Drop according to its own type, while an aggregate
value's Drop recursively settles each field. The compiler generates the corresponding calls on the
following paths:

- Normal termination of a lexical scope;
- Explicit return and `?` error propagation;
- Branch, loop, and Phi joins;
- Destruction of aggregate fields and closure environments;
- Task completion and task-scope closure.

A shared handle's Drop performs one release, and the last strong holder performs one payload
destroy. Payload memory, control blocks, and death markers are released separately according to
their type contracts. The Release operation for borrows, the trivial Drop for ValueCopy, and
resource release for shared handles share a common destruction pipeline.

### 3.3 Weak

Weak is provided by the standard library. A weak handle expresses an observation relationship, while
a strong handle expresses a keep-alive relationship.

The upgrade operation returns an optional result:

- The `Some` branch provides a new strong handle and keeps the payload alive for that handle's
  lifetime;
- The `None` branch indicates that the payload has already been released, and the program handles
  the missing result in that branch.

Weak construction, upgrade, copying, and release follow ordinary type signatures and reuse the
common Dup/Drop operations and branch proofs.

When the number of strong holders reaches zero, payload destruction is triggered. The control block
or death marker required by an upgradeable Weak remains valid until the number of weak holders
reaches zero; when a region holds this metadata, closing the region releases it uniformly.

Atomic shared types place upgrade and the final strong release in the same atomic linearization
order. If upgrade acquires a strong holder first, the payload remains alive; if the strong holders
reach zero first, the payload enters destruction and subsequent upgrades return None. Concurrent
Dup/Drop operations for Weak reuse the same atomic counting and metadata protocol.

### 3.4 Strong Cycles and Regions

Strong reference cycles can use Weak, regions, or a dedicated cycle-reclamation strategy. The
selected strategy expresses ownership relationships through the type and construction API.

Region reclamation is based on three contracts:

1. A region owns the allocations included in reclamation;
2. The type system restricts the escape of region handles and borrows;
3. Closing a region completes task joins, settles handles, and performs centralized destruction.

The reclamation scope of a task scope is determined by the tasks and region resources it owns.
Shared handles crossing regions follow the lifetime contracts of their respective types.

## 4. Cross-Module Contracts and Trusted ABI

Type signatures carry the following public facts:

- Move, ValueCopy, Dup, Clone, and Drop capabilities;
- Borrow provenance and access paths;
- Cross-task capabilities and task-scope constraints;
- Resource read, write, synchronization, and release capabilities.

The compiler checks library implementations against their signatures and propagates type, path, and
control-flow facts at call sites. Proofs and certificates are erased before code generation.

Allocation, release, atomic operations, FFI, and task primitives constitute the trusted ABI. Native
implementations are verified through audits and testing, while caller proofs check the preconditions
and result contract of each interface.

The resource-safety channel uses `Proved` as its gating condition. Solvers and proof producers
provide candidate evidence, and the kernel verifies the evidence before reaching a conclusion. Proof
gaps produce located `Unproven` diagnostics.

## 5. Raw Pointers and unsafe

Raw pointers are used for FFI, memory layout, and systems programming. Dereferencing and pointer
arithmetic are located in `unsafe` blocks, where the caller guarantees pointer provenance, liveness,
aliasing, and address validity.

```yaoxiang
p = Point(1.0, 2.0)

unsafe {
    ptr: *Point = &p
    (*ptr).x = 0.0
}
```

Safe library interfaces encapsulate internal unsafe operations as public type contracts. Callers
rely on those contracts and the results of trusted ABI audits.

## 6. Cost Model

The core language uses ownership and RAII, with no global GC pauses on execution paths. Standard
library resource policies expose their respective reclamation costs and latencies.

| Operation       | Cost Source                                                                               |
| --------------- | ----------------------------------------------------------------------------------------- |
| Move            | Moves the value's representation, omitting a deep copy of the data                        |
| ValueCopy       | Copies the value's representation, with a cost that varies according to the value's width |
| `&T` / `&mut T` | Compile-time provenance and permission checks, erased at runtime                          |
| Dup             | Handles and resource steps declared by the type contract                                  |
| Drop            | Release steps declared by the type contract                                               |
| Clone           | Data copying and allocation performed by the type implementation                          |
| Atomic sharing  | Atomic counting and synchronization costs declared by the type contract                   |
| `unsafe` + `*T` | Address and memory operations on the target machine                                       |

Type signatures make sharing and synchronization costs visible at API boundaries. The compiler uses
implementation-body information for inlining, layout optimization, and proof erasure.

## Design Decision Record

| Decision                        | Current Provision                                                                                       |
| ------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Default ownership               | Assignments, argument passing, and returns use Move; ValueCopy and Dup are determined by the type       |
| Borrowing                       | `&T` provides a read-only Dup token, while `&mut T` provides a linear exclusive token                   |
| Sharing                         | Standard library types determine the policy at construction, and use sites follow the Dup/Drop contract |
| Cross-module resource semantics | Type signatures carry copying, release, access, and cross-task capabilities                             |
| Strong cycles                   | Weak, regions, or a dedicated cycle strategy provides the reclamation contract                          |
| Borrows within a task           | TaskScope provides a liveness boundary, and close restores the parent-path capability                   |

## References

- [Issue #640: Joint Revision of Shared Ownership and Structured Parallelism](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic System](011-generic-type-system.md)
- [RFC-024: Structured Parallelism Semantics](024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)

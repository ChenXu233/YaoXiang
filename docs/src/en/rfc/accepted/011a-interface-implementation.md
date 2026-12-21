---
title: 'RFC-011a: Interface Implementation and Dynamic Dispatch'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-14'
updated: '2026-12-20 (supplementary tracking field)'
group: 'rfc-011'
issue: '#96, #307'
---

# RFC-011a: Interface Implementation and Dynamic Dispatch

> **Parent RFC**: [RFC-011: Generic Type System Design](011-generic-type-system.md)
>
> **This RFC supplements and supersedes the interface constraint portion of RFC-011 §2.1-2.4.**

## Summary

RFC-011 defined generics but did not specify the interface implementation mechanism in detail. This
document adds the following:

1. **Interface declaration**: An interface is a parameterized type—`(Self: Type) -> Type`—with a
   concrete type supplied at implementation time
2. **Method implementation**: Both internal and external declarations are supported
3. **Overloading rules**: Overloading is allowed when signatures differ; identical signatures
   produce an error (overriding is prohibited)
4. **Default values**: Write `= value` directly after a field
5. **Dynamic dispatch**: Compile-time type collection + interface matching, with no vtable

**Core design**:

```yaoxiang
# Interface definition (parameterized type; Self is an explicit type parameter)
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definition (internal declaration)
Dog: Type = {
    x: Int = 10,
    Animal(Dog),  # Interface instantiation; Self ↦ Dog
    speak: (self: &Dog) -> String = "Woof",
}

# External declaration (overload)
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"

# Heterogeneous container (dynamic dispatch)
animals: List(Animal) = [Dog.new(), Cat.new()]
animals[0].speak()  # "Woof"
```

**Receiver spelling convention** (in conjunction with RFC-009 ownership semantics):

- A method receiver follows signature semantics: `&Self` = borrow (the interface's default
  convention—a method call does not consume the receiver), `&mut Self` = mutable borrow, and
  by-value `Self` = consume the receiver (Move, RFC-009).
- On the impl side, `Self` in a signature is an alias for the impl type: both the interface
  signature `speak: (self: &Self)` and the impl signatures `(self: &Dog)` / `(self: &Self)` match
  (after substituting `Self` with the impl type, they are identical; §3).
- The by-value receiver spelling in historical examples (`(self: Self)`) meant a borrow; this
  document has uniformly migrated it to explicit `&Self`. From now on, the by-value spelling retains
  "consume" semantics and is no longer conflated with borrowing.

**Eliminated complexity**:

- ❌ No `impl` keyword
- ❌ No `Self` magic keyword (`Self` is an explicit type parameter, no different from `T`)
- ❌ No `dyn Trait + 'a` annotations
- ❌ No vtable (compile-time type collection + enum wrapping)
- ❌ No overriding (unified overloading rules)

---

## Motivation

### Shortcomings of RFC-011

RFC-011 defined generics but did not specify the following in detail:

| Problem                        | Description                                         |
| ------------------------------ | --------------------------------------------------- |
| Interface declaration syntax   | How to declare that a type implements an interface? |
| Method implementation location | Internal declaration or external declaration?       |
| Overloading rules              | How should methods with the same name be handled?   |
| Default value syntax           | How should a field be assigned a default value?     |
| Dynamic dispatch               | How should heterogeneous containers be implemented? |

### Design Goals

1. **Concise**: No need for an `impl` keyword
2. **Flexible**: Method implementations may be internal or external
3. **Unified**: Consistent overloading rules
4. **Convenient**: Concise default-value syntax
5. **Zero overhead**: No vtable; compile-time type collection

### Comparison with Rust

| Feature                 | Rust                                 | YaoXiang                                         |
| ----------------------- | ------------------------------------ | ------------------------------------------------ |
| Interface declaration   | `impl Animal for Dog { ... }`        | `Dog: Type = { Animal(Dog), ... }`               |
| Method implementation   | In an `impl` block                   | Internal or external                             |
| Overloading             | Not supported                        | Supported (different signatures)                 |
| Default value           | Requires `#[default]`                | Write `= value` directly                         |
| Heterogeneous container | `Vec<Box<dyn Animal + 'a>>`          | `List(Animal)`                                   |
| Dynamic dispatch        | Vtable lookup                        | Compile-time type collection                     |
| Self keyword            | Magic keyword, implicitly quantified | Explicit type parameter, on equal footing with T |

---

## Proposal

### 1. Interface Declaration

**Core rule**: An interface is a parameterized type `(Self: Type) -> Type`. `Self` is an explicit
type parameter, not a magic keyword. When implementing the interface, call it with a concrete type.

```yaoxiang
# Interface definition (fully consistent with RFC-011 generics)
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type declaration implements the interface
Dog: Type = {
    x: Int,
    Animal(Dog),  # Instantiate the interface; Self ↦ Dog
}
```

**Compiler processing**:

1. Recognize `Animal(Dog)` as an instantiation of `(Self: Type) -> Type`
2. Perform the `Self ↦ Dog` substitution: expand `Animal(Dog)` → `{ speak: (self: &Dog) -> String }`
3. Check whether `Dog` provides all required methods (signature matching)
4. If it passes → generate an implementation proof
5. If it fails → compile error

**Expansion equivalence**:

```yaoxiang
Dog: Type = {
    x: Int,
    Animal(Dog),  # Expand to Animal's methods, retaining the source marker
}

# Equivalent to (retaining source information)
Dog: Type = {
    x: Int,
    speak: (self: &Dog) -> String,  # From Animal; Self has been replaced with Dog
}
```

**Why source markers are needed**:

- Direct expansion loses source information
- Source markers are used to generate implementation proofs
- At runtime, the proof is used to find the correct method

#### 1.1 The Self Type Parameter and Type-Checking Timing

`Self` is an explicit type parameter of the interface, not a magic keyword.
`Animal: (Self: Type) -> Type` and `List: (T: Type) -> Type` are the same kind of
thing—`(Type) -> Type` type constructors.

**Type-checking timing**:

- **At interface definition**: `Self` in `{ speak: (self: &Self) -> String }` is an abstract type
  parameter and receives only a syntax check.
- **At the instantiation point**: When `Animal(Dog)` is encountered, perform `Self ↦ Dog` and run a
  complete type check after expansion (signature matching and method existence).

This avoids the problem in RFC-011 where `Self` acts as an implicit magic keyword—`Self` does not
appear in concrete type definitions; it appears only once in the interface parameter list and is on
exactly the same footing as `T`.

#### 1.2 The Namespace for Field and Method Names

A type's field names and method names share the same namespace. After an interface is expanded, if
an interface method name conflicts with a type field name, a **compile error** is reported:

```yaoxiang
Drawable: (Self: Type) -> Type = {
    x: (self: &Self) -> Int,    // The method is named x
}

Point: Type = {
    x: Int,                     // The field is also named x
    Drawable(Point),            // ❌ Compile error: Drawable requires method x, which conflicts with field x
}
```

Field access `point.x` and method call `point.x()` cannot be distinguished syntactically. A unified
namespace avoids ambiguity.

### 2. Method Implementation

**Core rule**: Method implementations may use either internal or external declarations.

#### 2.1 Internal Declaration

```yaoxiang
Dog: Type = {
    x: Int = 10,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",  # Method implementation is internal
}
```

#### 2.2 External Declaration

```yaoxiang
Dog: Type = {
    x: Int,
    Animal(Dog),
}

# Method implementation is external
Dog.speak: (self: &Dog) -> String = "Woof"
```

#### 2.3 Mixed Declarations

```yaoxiang
Dog: Type = {
    x: Int = 10,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",  # Some methods are internal
}

# Some methods are external
Dog.play: (self: &Dog) -> Void = { ... }
```

**Compiler processing**:

1. Collect all definitions (internal and external)
2. Group them by signature (overloading)
3. Check for overriding (report an error)
4. Check interface completeness
5. Generate an implementation proof

### 3. Overloading and Overriding

**Core rules**:

- Different signatures → overloading → allowed
- Identical signatures → overriding → error

#### 3.1 Overloading (Allowed)

```yaoxiang
# Different parameter types; overloading is allowed
Dog.speak: (self: &Dog) -> String = "Woof"
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"
```

#### 3.2 Overriding (Prohibited)

```yaoxiang
# Exactly the same signature; overriding is prohibited
Dog.speak: (self: &Dog) -> String = "Woof"
Dog.speak: (self: &Dog) -> String = "Bark"  # ❌ Error: overriding is not allowed
```

**Error message**:

```
错误：Dog.speak(self: &Dog) -> String 重复定义
  --> 文件2:5:1
  |
5 | Dog.speak: (self: &Dog) -> String = "Bark"
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ 重复定义
  |
  --> 文件1:3:1
  |
3 | Dog.speak: (self: &Dog) -> String = "Woof"
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ 第一个定义
```

#### 3.3 Unified Rules

**Internal and external declarations follow the same overloading/overriding rules**:

```yaoxiang
# Internal declaration
Dog: Type = {
    x: Int,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",
}

# External declaration (overload; allowed)
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"

# External declaration (override; prohibited)
Dog.speak: (self: &Dog) -> String = "Bark"  # ❌ Error
```

### 4. Default Values

**Core rule**: Write `= value` directly after a field, eliminating the need for a separate
constructor.

```yaoxiang
Dog: Type = {
    x: Int = 10,  # Default value
    y: Int = 20,  # Default value
    Animal(Dog),
}
```

**Compiler-generated constructors**:

```yaoxiang
# All fields have default values → generate a no-argument constructor
Dog.new: () -> Dog = { x: 10, y: 20 }

# Some fields have default values → generate constructors with a subset of parameters
Dog.new: (x: Int) -> Dog = { x: x, y: 20 }
Dog.new: (y: Int) -> Dog = { x: 10, y: y }

# Constructor with all parameters
Dog.new: (x: Int, y: Int) -> Dog = { x: x, y: y }
```

**Default values in external declarations**:

```yaoxiang
Dog: Type = {
    x: Int,
    y: Int,
    Animal(Dog),
}

# Default values in external declarations
Dog.x: Int = 10
Dog.y: Int = 20
```

**Equivalent to internal declarations**.

### 5. Compiler Implementation

#### 5.1 Interface Descriptor

```rust
// Compiler internals: interface descriptor
struct InterfaceDescriptor {
    name: String,
    self_param: TypeParam,     // Self type parameter
    methods: Vec<MethodSignature>,
}
```

#### 5.2 Type Definition

```rust
// Compiler internals: type definition
struct TypeDefinition {
    name: String,
    fields: Vec<Field>,
    interface_instantiations: Vec<InterfaceInstantiation>,
}

// Interface instantiation (Self ↦ ConcreteType)
struct InterfaceInstantiation {
    interface: InterfaceId,
    self_type: TypeId,          // The concrete type substituted for Self
    methods: HashMap<MethodId, FunctionBody>,
}
```

#### 5.3 Implementation Proof

```rust
// Compiler internals: implementation proof
struct ImplementationProof {
    type_id: TypeId,
    interface_id: InterfaceId,
    methods: Vec<MethodPointer>,
}
```

#### 5.4 Compilation Pipeline

```
1. 解析类型定义，收集接口实例化声明（Animal(Dog)）
2. 对每个接口实例化执行 Self ↦ ConcreteType 替换
3. 展开接口方法签名，检查签名匹配
4. 收集所有方法定义（内部和外部）
5. 按签名分组（重载）
6. 检查覆盖（报错）
7. 检查接口完整性
8. 生成实现证明
```

### 6. Dynamic Dispatch

**Core design**: Compile-time type collection + interface matching, with no vtable.

#### 6.1 Heterogeneous Containers

`Animal` is `(Self: Type) -> Type`. `List(Animal)` uses an uninstantiated interface type constructor
as an **existential type**: `∃S. Animal(S)`—"there exists a type S such that S implements
Animal(S)".

```yaoxiang
# Interface definition
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definitions
Dog: Type = {
    x: Int,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",
}

Cat: Type = {
    y: Int,
    Animal(Cat),
    speak: (self: &Cat) -> String = "Meow",
}

# Heterogeneous container — Animal uninstantiated = existential type
animals: List(Animal) = [Dog.new(), Cat.new()]
animals[0].speak()  # "Woof"
animals[1].speak()  # "Meow"
```

**Ownership semantics**: Placing a value into a heterogeneous container uses Move semantics
(RFC-009). `Dog.new()` is moved into the `AnimalGroup::Dog` enum variant, and the original variable
can no longer be used.

```yaoxiang
dog = Dog.new()
animals: List(Animal) = [dog]
# dog.speak()  ← ❌ Compile error: dog has been moved
```

#### 6.2 Compile-Time Type Collection

**Core strategy: ownership tracking and incremental builds.** Rather than scanning all
interface-implementing types at compile time, types are collected incrementally at each **ownership
operation point** of every `List(Animal)`:

```yaoxiang
// Construction point
animals: List(Animal) = [Dog.new()]       // AnimalGroup = { Dog(Dog) }

// append point
animals.append(Cat.new())                  // The compiler sees Cat at the append point → expands it to { Dog, Cat }
animals.append(Bird.new())                 // Further expands it to { Dog, Cat, Bird }
```

**Compiler processing** (incremental):

1. When `List(Animal)` is first constructed → generate the initial enum (all construction types
   known within the current compilation unit)
2. For each `append` / `push` / index assignment → check whether the value's type is already present
   in the enum; if not, add an enum variant
3. Generate monomorphized `match` dispatch code for the final enum
4. Across compilation units: rely on LTO (link-time optimization) to merge enum variants. When
   `Animal` is passed as an existential type across compilation-unit boundaries, each unit generates
   partial enum variants, which are merged into a complete enum during the link stage.

**Automatically generated enum**:

```yaoxiang
# Automatically generated by the compiler (invisible to users)
AnimalGroup: Type = {
    Dog(Dog),
    Cat(Cat),
    Bird(Bird),    # ← append(Bird.new()) triggers incremental expansion
}

# List(Animal) is internally equivalent to List(AnimalGroup)
```

#### 6.3 Interface Matching Checks

**Key insight**: Interface matching is checked at compile time, even when the type comes from a
dynamically loaded plugin.

```yaoxiang
# Plugin system
plugin = load_plugin("bird.so")

# Compiler check: plugin.create_bird()'s return type must implement Animal
bird: Animal = plugin.create_bird()  # Compile-time check; existential type

# Placing into a heterogeneous container — the append point triggers enum expansion
animals: List(Animal) = [Dog.new(), Cat.new()]
animals.append(bird)                 # Compiler: (1) verifies that bird implements Animal (2) extends the enum
```

**Compiler processing**:

1. Check the type of the `append` argument
2. Verify that the type implements the target interface
3. If it passes → extend the enum and permit insertion
4. If it fails → compile error

#### 6.4 Runtime Dispatch

**Invocation flow (compile-time enum match; `ImplementationProof` has been erased):**

```
animals[0].speak()
  ↓
编译器生成的 match:
  match animals[0] {
    AnimalGroup.Dog(d) => d.speak(),
    AnimalGroup.Cat(c) => c.speak(),
    AnimalGroup.Bird(b) => b.speak(),
  }
```

**Brand projection** (interaction with RFC-009a): The match pattern binding `AnimalGroup.Dog(d)`
produces a `#animals[0].Dog` child brand in the brand tree, equivalent to field projection
(`#42.field_x`). The `ReadToken(d)` brand chain created by `d.speak()` is
`animals → animals[0] → d → ReadToken(d)`, and the borrow checker validates conflicts through prefix
matching in the brand tree.

**Type returned by index access**: `animals[0]` returns `&AnimalGroup` (the compiler-generated enum
type); users cannot directly obtain `&mut Animal`. Mutable access is implemented indirectly through
an interface method (e.g. `animals[0].mutate()` expands internally to
`AnimalGroup::Dog(d) => d.mutate()`).

**Comparison with vtables**:

|                         | Vtable (Rust)                   | Compile-time enum (YaoXiang)                      |
| ----------------------- | ------------------------------- | ------------------------------------------------- |
| Lookup method           | Vtable pointer → method pointer | Enum match → direct call                          |
| Runtime overhead        | One indirect lookup             | A branch (optimizable by CPU branch prediction)   |
| Compile-time generation | Vtable                          | Enum + match                                      |
| User annotation         | Requires `dyn Trait + 'a`       | Not required                                      |
| ImplementationProof     | Not applicable                  | Erased at compile time; does not exist at runtime |

**YaoXiang's advantages**:

- No brand annotations required
- Compile-time type safety
- Transparent to users (no need to write `dyn Animal`)
- `ImplementationProof` is a purely compile-time concept with zero runtime overhead

#### 6.5 Limitations and Scope

**Within the current phase (a single compilation unit):** Full support. Ownership tracking covers
all `append`/construction points, and enum building is incremental.

**Across compilation units:** Relies on LTO (link-time optimization) to merge enum variants.
`Animal` is passed as an existential type (`∃S. Animal(S)`) across compilation-unit boundaries. Each
unit generates partial enum variants, which are merged during the link stage.

**Not supported:** Runtime-dynamic types (full duck typing). The type set must be entirely known at
compile time.

#### 6.6 Implementation Shape

At the mechanism level, the implementation shape in §6 is concretized as follows:

- **Type collection**: Collect the set of implementing types for the entire compilation unit in one
  pass based on `ImplementationProof`, replacing the "incremental collection at each ownership
  operation point" described in §6.2. The two are semantically equivalent within a single
  compilation unit (the additional dead variants are harmless); the value of incremental collection
  lies in cross-unit scenarios and is deferred to v2 (see below).
- **Representation**: The compiler synthesizes an `Animal$Group` variant type, a pure
  IR/bytecode/runtime artifact (instructions `CreateVariant`/`VariantTag`/`VariantPayload`, runtime
  value `RuntimeValue::Enum`). MonoType is unaware of it—the user-visible type at the typecheck
  layer remains the interface name. Every concrete value entering an existential-type position is
  automatically wrapped as a variant value (uniform opaque representation, §6.4 semantics).
- **Wrapping points**: Typecheck performs directed traversal at positions where it decides between
  "concrete" and "existential" (annotated let/call argument/return/list literal element), producing
  a span-keyed required table; IR generation injects wrappers according to the span. Missed wrappers
  are loudly rejected by runtime guards (`VariantTag`/`VariantPayload` validate that the value must
  be a variant value belonging to the named group); in the worst case, an explicit runtime error is
  raised during testing—incorrect data is never silently produced.
- **Dispatch**: A chain of variant-number comparisons and jumps; each arm unpacks the payload and
  then makes a static call to the concrete method. The RFC-004 rebinding form
  (`Type.method = fn[n]`) is rearranged according to the binding site and likewise participates in
  dispatch.
- **Isolation**: Legacy trait constraints (such as `Drawable: Type = {..}`, without generic
  parameters) do not go through variant dispatch; their behavior remains unchanged.

**v1 boundary (later stages)**: Cross-unit LTO variant merging (§6.5); pattern matching on Group
values (dependent on IR support for match variant patterns); reflection interactions; Move semantics
when placing values into containers; `Any`/type-variable forwarding and inference-type lambda
boundaries (fallback = runtime guard).

---

## Use Case Analysis

### Basic Interface Implementation

```yaoxiang
# Interface definition
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definition
Dog: Type = {
    x: Int = 10,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",
}

# Usage
dog = Dog.new()
dog.speak()  # "Woof"
```

### Multiple Interface Implementations

```yaoxiang
# Multiple interfaces
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

Pet: (Self: Type) -> Type = {
    name: (self: &Self) -> String,
}

# Type implements multiple interfaces
Dog: Type = {
    x: Int = 10,
    Animal(Dog),
    Pet(Dog),
    speak: (self: &Dog) -> String = "Woof",
    name: (self: &Dog) -> String = "Buddy",
}

# Usage
dog = Dog.new()
dog.speak()  # "Woof"
dog.name()   # "Buddy"
```

### Generic Interface

```yaoxiang
# Generic interface
Container: (Self: Type, T: Type) -> Type = {
    add: (self: &mut Self, item: T) -> Void,
    get: (self: &Self, index: Int) -> T,
}

# Implement the generic interface
IntList: Type = {
    data: Array(Int),
    Container(IntList, Int),
    add: (self: &mut IntList, item: Int) -> Void = ...,
    get: (self: &IntList, index: Int) -> Int = ...,
}
```

### Heterogeneous Container

```yaoxiang
# Interface definition
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definitions
Dog: Type = {
    x: Int,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",
}

Cat: Type = {
    y: Int,
    Animal(Cat),
    speak: (self: &Cat) -> String = "Meow",
}

# Heterogeneous container
animals: List(Animal) = [Dog.new(), Cat.new()]

# Usage
for animal in animals {
    print(animal.speak())
}
# Output:
# Woof
# Meow
```

### Plugin System

```yaoxiang
# Interface definition
Plugin: (Self: Type) -> Type = {
    name: (self: &Self) -> String,
    execute: (self: &Self) -> Void,
}

# Main program
main: () -> Void = {
    # Load plugins
    plugin1 = load_plugin("plugin1.so")
    plugin2 = load_plugin("plugin2.so")

    # Compiler check: plugin1 and plugin2 must implement the Plugin interface
    plugins: List(Plugin) = [plugin1, plugin2]

    # Execute all plugins
    for plugin in plugins {
        print(plugin.name())
        plugin.execute()
    }
}
```

---

## Trade-offs

### Advantages

1. **Concise**: No need for an `impl` keyword
2. **Flexible**: Method implementations may be internal or external
3. **Unified**: Consistent overloading rules
4. **Convenient**: Concise default-value syntax
5. **Zero overhead**: No vtable; compile-time type collection
6. **Type safety**: Interface matching is checked at compile time
7. **Transparent to users**: No need to write `dyn Animal + 'a`

### Disadvantages

1. **Restriction**: Runtime-dynamic types (full duck typing) are not supported
2. **Compile-time overhead**: Enum variants and match dispatch code must be generated for every
   interface
3. **Type set**: The type set must be fully known at compile time (within a single compilation unit)

### Mitigations

1. **Plugin systems**: Supported through compile-time interface matching checks
2. **Type set**: Ownership tracking and incremental builds—collection occurs at every
   `append`/construction point rather than through a global scan
3. **Across compilation units**: Merge enum variant sets at link time, sharing the mechanism used
   for link-time monomorphization

---

## Alternatives

| Option               | Why it was not selected            |
| -------------------- | ---------------------------------- |
| `impl` keyword       | Increases syntactic complexity     |
| Vtable (`dyn Trait`) | Requires brand annotations (`'a`)  |
| Full duck typing     | Runtime overhead and type unsafety |
| Manual enum wrapping | Heavy burden on users              |

---

## Relationship with RFC-009

**Brands and interface implementation**:

- Interface implementations operate at the type layer and do not involve brands
- Brands operate at the borrow-proof layer (RFC-009a)
- The two are orthogonal and do not affect each other

**Dynamic dispatch and brands**:

- Dynamic dispatch uses implementation proofs and requires no brand annotations
- Implementation proofs are generated at compile time, with zero runtime lookups
- This avoids the complexity of `dyn Trait + 'a`

**Ownership of heterogeneous containers**:

- Placing a value into `List(Animal)` uses Move semantics (RFC-009), and the original variable
  cannot be accessed again
- Index access `animals[0]` returns `&AnimalGroup` (the compiler-generated enum), and the brand
  projection chain is `animals → animals[0] → enum_variant → field`
- Mutable access is implemented indirectly through an interface method and does not expose
  `&mut AnimalGroup` to users

## Interface Inheritance

An interface may contain another interface. **No new syntax is introduced**—it uses exactly the same
syntactic position as a type declaring an interface:

```yaoxiang
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

Pet: (Self: Type) -> Type = {
    Animal(Self),                       # Pet inherits Animal — no new keyword
    name: (self: &Self) -> String,
}

# Dog must satisfy all methods of both Animal and Pet when implementing Pet
Dog: Type = {
    x: Int,
    Pet(Dog),
    speak: (self: &Dog) -> String = "Woof",  # Inherited from Animal
    name: (self: &Dog) -> String = "Buddy",  # From Pet
}
```

**Design principles:** Inheritance exists, but its use should not be encouraged. The primary
composition mechanism is multiple interface instantiations
(`Dog: Type = { Animal(Dog), Pet(Dog), ... }`). A type may directly declare all interfaces it
satisfies without needing an inheritance tree. Interface inheritance should only be used when there
is a clear "is-a" hierarchy.

**Compiler processing:** Expand the inheritance chain. `Pet(Self)` expands to
`{ all methods of Animal(Self), name: ... }`. When `Dog` declares `Pet(Dog)`, `Self ↦ Dog`, and the
compiler verifies that `Dog` satisfies all methods of both `Animal(Dog)` and `Pet(Dog)`.

**Self substitution in interface inheritance**: In
`Pet: (Self: Type) -> Type = { Animal(Self), ... }`, the `Self` in `Animal(Self)` is `Pet`'s `Self`
parameter—it is substituted later. When `Dog` implements `Pet(Dog)`, `Self ↦ Dog`, and
`Animal(Self)` becomes `Animal(Dog)`. This is exactly consistent with the parameter-passing
semantics of generic functions.

## Default Method Implementations

An interface may provide default method implementations. An implementing type may override or
inherit the default implementation:

```yaoxiang
fmt: (Self: Type) -> Type = {
    display: (self: &Self) -> String,                      # Must be implemented
    debug: (self: &Self) -> String = self.display(),       # ✅ References a method in the same interface
    summary: (self: &Self) -> String = f"<{self.name}>",  # ❌ Compile error: self.name is not in fmt
}
```

**Core constraint: an interface cannot assume a superinterface implementation.** Default methods may
only reference methods already declared in the same interface. Fields of concrete types and methods
of other interfaces are invisible to default methods—the interface is a closed contract and cannot
reach into the implementor's pocket. Violating this constraint is reported as an error directly at
**interface definition time**.

**Inheritance may rely on superinterface implementations:** When interface `Pet(Self)` inherits
`Animal(Self)`, `Pet`'s default methods may use methods declared by `Animal`—because inheritance
guarantees that they are available.

```yaoxiang
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

Pet: (Self: Type) -> Type = {
    Animal(Self),                                              # Inheritance
    name: (self: &Self) -> String,
    introduce: (self: &Self) -> String = self.name() + " says " + self.speak(),  # ✅ speak comes from the inherited Animal
}
```

**Compile-time behavior:** When a type implements an interface, the following applies to each
method:

1. The type provides it → use the type's method
2. The type does not provide it, but the interface has a default → the compiler inlines the default
   implementation onto the type (zero vtable overhead)
3. The type does not provide it, and the interface has no default → compile error

**Design principle:** Default methods are similar to automatic derivation for `Copy`/`Clone`—the
compiler generates them on demand, and users may override them. No `virtual`/`override`/`super`
keywords are introduced.

---

## Implementation Stages

| Stage    | Contents                                                                    | Dependencies |
| -------- | --------------------------------------------------------------------------- | ------------ |
| Phase 1  | Interface declaration syntax (`(Self: Type) -> Type`) + Self type parameter | RFC-011      |
| Phase 2  | Interface instantiation (`Animal(Dog)`) + Self ↦ ConcreteType substitution  | Phase 1      |
| Phase 3  | Internal/external method declarations                                       | Phase 2      |
| Phase 4  | Overloading and overriding rules                                            | Phase 3      |
| Phase 5  | Default value syntax                                                        | Phase 3      |
| Phase 6  | Interface inheritance                                                       | Phase 4      |
| Phase 7  | Default method implementations                                              | Phase 6      |
| Phase 8  | Implementation proof generation                                             | Phase 7      |
| Phase 9  | Compile-time type collection                                                | Phase 8      |
| Phase 10 | Dynamic dispatch implementation                                             | Phase 9      |

---

## Design Decision Record

| Decision                          | Resolution                                                                                                                             | Rationale                                                                                                                                                                |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Interface declaration syntax      | An interface is the parameterized type `(Self: Type) -> Type`, instantiated during implementation                                      | Eliminates the `Self` magic keyword and fully aligns with RFC-011's generics system                                                                                      |
| Self type parameter               | Explicit type parameter; only syntax is checked at interface definition, with full checking at the instantiation point                 | Avoids free type variables in HM inference                                                                                                                               |
| Dynamic dispatch                  | Compile-time type collection + automatic enum generation                                                                               | No vtable, zero runtime lookups, transparent to users                                                                                                                    |
| External method declarations      | Supported                                                                                                                              | Equivalent flexibility to internal declarations; the compiler collects definitions across files                                                                          |
| Overriding                        | Prohibited (an error for identical signatures)                                                                                         | Overriding leads to unpredictable behavior, while overloading covers all cases                                                                                           |
| Interface inheritance             | Supported, with no new syntax                                                                                                          | Uses the same syntactic position as type-level interface declarations. Encourages composition (multiple interface instantiations) and discourages deep inheritance trees |
| Default method implementation     | Supported, similar to automatic Copy/Clone derivation                                                                                  | The interface provides a default body and the compiler inlines it onto the implementing type; users may override it. No virtual/override keywords                        |
| Default method constraints        | Validated at interface definition: only same-interface methods may be referenced, and superinterface implementations cannot be assumed | An interface is a closed contract. Inheritance may assume superinterface implementations, but an interface cannot assume the implementor's fields/methods                |
| Type collection strategy          | Ownership tracking, incremental builds—collection at every append/construction point                                                   | Not a global scan of all implementors; the enum is expanded incrementally at ownership operation points                                                                  |
| ImplementationProof               | Purely a compile-time concept; erased at runtime                                                                                       | Runtime uses enum match dispatch; the proof is used only for compile-time verification                                                                                   |
| Cross compilation unit            | LTO merges enum variants                                                                                                               | Existential types cross compilation-unit boundaries; each unit generates partial enums, which are merged during LTO                                                      |
| Field/method namespace            | Unified namespace; conflicts produce errors                                                                                            | Field access `point.x` and method call `point.x()` are syntactically indistinguishable; unification avoids ambiguity                                                     |
| Heterogeneous container ownership | Move semantics; the original variable is unavailable after insertion                                                                   | Consistent with RFC-009's ownership model                                                                                                                                |
| Brand projection                  | Match pattern bindings produce child brands, equivalent to field projection                                                            | Consistent with RFC-009a's brand-tree mechanism; enum variant projection is a legal path in the brand tree                                                               |
| Receiver spelling convention      | `&Self` borrow / `&mut Self` mutable borrow / by value = Move                                                                          | Receivers follow signature semantics (RFC-009); interfaces default to borrowing; historical by-value spelling is migrated to &Self                                       |

## Open Questions

- [x] ~~Interface inheritance (an interface may inherit other interfaces)~~ → Supported, with no new
      syntax. `Pet: (Self: Type) -> Type = { Animal(Self), ... }`
- [x] ~~Default method implementations (interfaces may provide default implementations)~~ →
      Supported, similar to automatic Copy derivation. The interface provides the body, and the
      compiler inlines it on demand
- [x] ~~Self as an implicit magic keyword~~ → Eliminated. `Self` is an explicit type parameter, and
      an interface is `(Self: Type) -> Type`
- [ ] Advanced uses of interface constraints (associated types, GAT)—associated types are
      implemented through generic interface parameters (`Container: (Self: Type, T: Type) -> Type`),
      while GAT requires further design
- [ ] Interaction with closures (closures implementing interfaces)—initial strategy: closures do not
      directly implement interfaces and require a wrapper type. Interface implementation for
      anonymous types is deferred to a future RFC

---

## References

- [RFC-011: Generic Type System Design](011-generic-type-system.md) — Parent RFC
- [RFC-009: Ownership Model Design](009-ownership-model.md) — Ownership system
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md) — Brand mechanism
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — Unified syntax

---

## Lifecycle and Destination

| Status       | Location                    | Description            |
| ------------ | --------------------------- | ---------------------- |
| **Accepted** | `docs/design/rfc/accepted/` | Formal design document |

---
title: 'RFC-011a: Interface Implementation and Dynamic Dispatch'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-14'
updated: '2026-08-19'
group: 'rfc-011'
---

# RFC-011a: Interface Implementation and Dynamic Dispatch

> **Parent RFC**: [RFC-011: Generic Type System Design](011-generic-type-system.md)
>
> **This RFC supplements and supersedes the interface-constraint portion of RFC-011 §2.1-2.4.**

## Summary

RFC-011 defines the generics system, but does not specify the interface implementation mechanism in
detail. This document supplements it as follows:

1. **Interface declarations**: An interface is a parameterized type—`(Self: Type) -> Type`—and a
   concrete type is passed when implementing it
2. **Method implementations**: Both internal and external declarations are supported
3. **Overloading rules**: Different signatures may overload; identical signatures produce an error
   (overriding is forbidden)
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

# External declaration (overloading)
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"

# Heterogeneous container (dynamic dispatch)
animals: List(Animal) = [Dog.new(), Cat.new()]
animals[0].speak()  # "Woof"
```

**Receiver spelling convention** (used in conjunction with RFC-009 ownership semantics):

- The method receiver follows signature semantics: `&Self` = borrow (the interface default—method
  calls do not consume the receiver), `&mut Self` = mutable borrow, and by-value `Self` = consume
  the receiver (Move, RFC-009).
- `Self` in an impl-side signature is an alias for the impl type: the interface
  `speak: (self: &Self)` matches either impl signature `(self: &Dog)` or `(self: &Self)` (after
  substituting `Self` with the impl type, they are exactly identical; §3).
- By-value receiver spelling in historical examples (`(self: Self)`) meant borrow; this document has
  uniformly migrated to explicit `&Self`. From now on, by-value spelling retains "consume" semantics
  and is no longer used interchangeably.

**Eliminated complexity**:

- ❌ No `impl` keyword
- ❌ No `Self` magic keyword (`Self` is an explicit type parameter, no different from `T`)
- ❌ No `dyn Trait + 'a` annotations
- ❌ No vtable (compile-time type collection + enum wrapping)
- ❌ No overriding (a unified set of overloading rules)

---

## Motivation

### Shortcomings of RFC-011

RFC-011 defines the generics system, but does not specify the following in detail:

| Issue                          | Description                                         |
| ------------------------------ | --------------------------------------------------- |
| Interface declaration syntax   | How to declare that a type implements an interface? |
| Method implementation location | Internal declaration or external declaration?       |
| Overloading rules              | How are methods with the same name handled?         |
| Default value syntax           | How are default values assigned to fields?          |
| Dynamic dispatch               | How are heterogeneous containers implemented?       |

### Design goals

1. **Concise**: No `impl` keyword is required
2. **Flexible**: Method implementations are supported both internally and externally
3. **Unified**: Consistent overloading rules
4. **Convenient**: Concise default value syntax
5. **Zero overhead**: No vtable; compile-time type collection

### Comparison with Rust

| Feature                 | Rust                                 | YaoXiang                            |
| ----------------------- | ------------------------------------ | ----------------------------------- |
| Interface declaration   | `impl Animal for Dog { ... }`        | `Dog: Type = { Animal(Dog), ... }`  |
| Method implementation   | In an `impl` block                   | Internal or external                |
| Overloading             | Not supported                        | Supported (different signatures)    |
| Default value           | Requires `#[default]`                | Write `= value` directly            |
| Heterogeneous container | `Vec<Box<dyn Animal + 'a>>`          | `List(Animal)`                      |
| Dynamic dispatch        | Vtable lookup                        | Compile-time type collection        |
| Self keyword            | Magic keyword, implicitly quantified | Explicit type parameter, equal to T |

---

## Proposal

### 1. Interface declarations

**Core rule**: An interface is a parameterized type `(Self: Type) -> Type`. `Self` is an explicit
type parameter, not a magic keyword. To implement an interface, call it with a concrete type.

```yaoxiang
# Interface definition (exactly matches RFC-011 generic types)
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

1. Recognize `Animal(Dog)` as an instantiation call of `(Self: Type) -> Type`
2. Perform the `Self ↦ Dog` substitution: expand `Animal(Dog)` → `{ speak: (self: &Dog) -> String }`
3. Check whether `Dog` provides every required method (signature matching)
4. If it passes → generate an implementation proof
5. If it fails → compile error

**Expansion equivalence**:

```yaoxiang
Dog: Type = {
    x: Int,
    Animal(Dog),  # Expanded into Animal's methods, retaining the source marker
}

# Equivalent to (preserving source information)
Dog: Type = {
    x: Int,
    speak: (self: &Dog) -> String,  # From Animal; Self has been replaced with Dog
}
```

**Why source markers are needed**:

- Direct expansion loses source information
- Source markers are used to generate implementation proofs
- At runtime, the proof locates the correct method

#### 1.1 The Self type parameter and type-checking timing

`Self` is an explicit type parameter of the interface, not a magic keyword.
`Animal: (Self: Type) -> Type` and `List: (T: Type) -> Type` are the same kind of
thing—`(Type) -> Type` type constructors.

**Type-checking timing**:

- **When the interface is defined**: `Self` in `{ speak: (self: &Self) -> String }` is an abstract
  type parameter and undergoes syntax checking only.
- **At the instantiation point**: `Self ↦ Dog` is performed for `Animal(Dog)`, followed by complete
  type checking (signature matching and method existence).

This avoids the problem of `Self` acting as an implicit magic keyword in RFC-011. `Self` does not
appear in type definitions; it appears exactly once, in the interface's parameter list, and is
completely equal to `T`.

#### 1.2 The namespace for field and method names

A type's field names and method names share the same namespace. After an interface is expanded, an
interface method name that conflicts with a type field name causes a **compile error**:

```yaoxiang
Drawable: (Self: Type) -> Type = {
    x: (self: &Self) -> Int,    // Method named x
}

Point: Type = {
    x: Int,                     // Field also named x
    Drawable(Point),            // ❌ Compile error: Drawable requires method x, which conflicts with field x
}
```

Field access `point.x` and method call `point.x()` are syntactically indistinguishable. A unified
namespace avoids ambiguity.

### 2. Method implementations

**Core rule**: Method implementations are supported in both internal and external declarations.

#### 2.1 Internal declarations

```yaoxiang
Dog: Type = {
    x: Int = 10,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",  # Method implemented internally
}
```

#### 2.2 External declarations

```yaoxiang
Dog: Type = {
    x: Int,
    Animal(Dog),
}

# Method implemented externally
Dog.speak: (self: &Dog) -> String = "Woof"
```

#### 2.3 Mixed declarations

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

1. Collect all definitions (both internal and external)
2. Group them by signature (overloading)
3. Check for overriding (report an error)
4. Check interface completeness
5. Generate an implementation proof

### 3. Overloading and overriding

**Core rules**:

- Different signatures → overloading → allowed
- Identical signatures → overriding → error

#### 3.1 Overloading (allowed)

```yaoxiang
# Different parameter types; overloading is allowed
Dog.speak: (self: &Dog) -> String = "Woof"
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"
```

#### 3.2 Overriding (forbidden)

```yaoxiang
# Exactly the same signature; overriding is forbidden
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

#### 3.3 Unified rules

**Internal and external declarations follow the same overloading/overriding rules**:

```yaoxiang
# Internal declaration
Dog: Type = {
    x: Int,
    Animal(Dog),
    speak: (self: &Dog) -> String = "Woof",
}

# External declaration (overloading; allowed)
Dog.speak: (self: &Dog, volume: Int) -> String = "WOOF"

# External declaration (overriding; forbidden)
Dog.speak: (self: &Dog) -> String = "Bark"  # ❌ Error
```

### 4. Default values

**Core rule**: Write `= value` directly after a field, eliminating the need for a constructor.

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

# Some fields have default values → generate a constructor with some parameters
Dog.new: (x: Int) -> Dog = { x: x, y: 20 }
Dog.new: (y: Int) -> Dog = { x: 10, y: y }

# Constructor taking all arguments
Dog.new: (x: Int, y: Int) -> Dog = { x: x, y: y }
```

**Default values for external declarations**:

```yaoxiang
Dog: Type = {
    x: Int,
    y: Int,
    Animal(Dog),
}

# External declaration with a default value
Dog.x: Int = 10
Dog.y: Int = 20
```

**Equivalent to internal declarations**.

### 5. Compiler implementation

#### 5.1 Interface descriptors

```rust
// Compiler internals: interface descriptor
struct InterfaceDescriptor {
    name: String,
    self_param: TypeParam,     // Self type parameter
    methods: Vec<MethodSignature>,
}
```

#### 5.2 Type definitions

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

#### 5.3 Implementation proofs

```rust
// Compiler internals: implementation proof
struct ImplementationProof {
    type_id: TypeId,
    interface_id: InterfaceId,
    methods: Vec<MethodPointer>,
}
```

#### 5.4 Compilation pipeline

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

### 6. Dynamic dispatch

**Core design**: Compile-time type collection + interface matching, with no vtable.

#### 6.1 Heterogeneous containers

`Animal` is a `(Self: Type) -> Type`. `List(Animal)` uses the uninstantiated interface type
constructor as an **existential type**: `∃S. Animal(S)`—"there exists some type S that implements
Animal(S)".

```yaoxiang
# Interface definition
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definition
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

# Heterogeneous container — Animal is uninstantiated = existential type
animals: List(Animal) = [Dog.new(), Cat.new()]
animals[0].speak()  # "Woof"
animals[1].speak()  # "Meow"
```

**Ownership semantics**: Placing a value into a heterogeneous container uses Move semantics
(RFC-009). `Dog.new()` is moved into the `AnimalGroup::Dog` enum variant, and the original variable
is no longer usable.

```yaoxiang
dog = Dog.new()
animals: List(Animal) = [dog]
# dog.speak()  ← ❌ Compile error: dog has been moved
```

#### 6.2 Compile-time type collection

**Core strategy: ownership tracking with incremental construction.** Rather than scanning all types
that implement the interface at compile time, types are collected incrementally at each **ownership
operation point** of every `List(Animal)`:

```yaoxiang
// Construction point
animals: List(Animal) = [Dog.new()]       // AnimalGroup = { Dog(Dog) }

// append point
animals.append(Cat.new())                  // The compiler sees Cat at append → expands it to { Dog, Cat }
animals.append(Bird.new())                 // Expand it further to { Dog, Cat, Bird }
```

**Compiler processing** (incremental):

1. When `List(Animal)` is constructed for the first time → generate the initial enum (all
   construction types known within the current compilation unit)
2. On every `append` / `push` / indexed assignment → check whether the value's type is already
   present in the enum; if not, add an enum variant
3. Generate monomorphized `match` dispatch code for the final enum
4. Across compilation units: rely on LTO (link-time optimization) to merge enum variants. When
   `Animal` is passed as an existential type across a compilation-unit boundary, each unit generates
   a partial set of enum variants, and the link stage merges them into the complete enum.

**Automatically generated enum**:

```yaoxiang
# Automatically generated by the compiler (invisible to the user)
AnimalGroup: Type = {
    Dog(Dog),
    Cat(Cat),
    Bird(Bird),    # ← append(Bird.new()) triggers incremental expansion
}

# List(Animal) is internally equivalent to List(AnimalGroup)
```

#### 6.3 Interface matching checks

**Key insight**: Interface matching is checked at compile time, even if the type comes from a
dynamically loaded plugin.

```yaoxiang
# Plugin system
plugin = load_plugin("bird.so")

# Compiler check: the return type of plugin.create_bird() must implement Animal
bird: Animal = plugin.create_bird()  # Compile-time check; existential type

# Place into the heterogeneous container — the append point triggers enum expansion
animals: List(Animal) = [Dog.new(), Cat.new()]
animals.append(bird)                 # Compiler: (1) verify bird implements Animal (2) expand the enum
```

**Compiler processing**:

1. Check the return type of the `append` argument
2. Verify that the type implements the target interface
3. If it passes → expand the enum and permit insertion
4. If it fails → compile error

#### 6.4 Runtime dispatch

**Invocation flow (compile-time enum match; ImplementationProof has been erased):**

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
`animals → animals[0] → d → ReadToken(d)`, and the borrow checker validates conflicts through
brand-tree prefix matching.

**Indexed access type**: `animals[0]` returns `&AnimalGroup` (the compiler-generated enum type);
users cannot directly obtain `&mut Animal`. Mutable access is implemented indirectly through
interface methods (for example, `animals[0].mutate()` internally expands to
`AnimalGroup::Dog(d) => d.mutate()`).

**Comparison with vtables**:

|                         | Vtable (Rust)                   | Compile-time enum (YaoXiang)                               |
| ----------------------- | ------------------------------- | ---------------------------------------------------------- |
| Lookup method           | Vtable pointer → method pointer | Enum match → direct call                                   |
| Runtime overhead        | One indirect lookup             | A branch (which can be optimized by CPU branch prediction) |
| Compile-time generation | Vtable                          | Enum + match                                               |
| User annotation         | Requires `dyn Trait + 'a`       | Not needed                                                 |
| ImplementationProof     | Not applicable                  | Erased at compile time; does not exist at runtime          |

**YaoXiang advantages**:

- No brand annotations are required
- Compile-time type safety
- Transparent to users (there is no need to write `dyn Animal`)
- ImplementationProof is a compile-time-only concept with zero runtime overhead

#### 6.5 Limitations and scope

**Within the current phase (a single compilation unit):** Fully supported. Ownership tracking covers
every `append`/construction point, and enum construction is incremental.

**Across compilation units:** Relies on LTO (link-time optimization) to merge enum variants.
`Animal` is passed as an existential type (`∃S. Animal(S)`) across compilation-unit boundaries. Each
unit generates a partial set of enum variants, which are merged during the link stage.

**Not supported:** Runtime dynamic types (full duck typing). The type set is fully known at compile
time.

#### 6.6 Implementation form

The implementation form in §6 is concretized at the mechanism level as follows:

- **Type collection**: Collect the implementation type set for the entire compilation unit in one
  pass according to `ImplementationProof`, replacing the "incremental collection at each ownership
  operation point" described in §6.2. The two approaches are semantically equivalent within a single
  compilation unit (additional dead variants are harmless). The value of incremental collection lies
  in cross-unit scenarios and is deferred to v2.
- **Representation**: The compiler synthesizes an `Animal$Group` variant type as a pure
  IR/bytecode/runtime artifact (instructions `CreateVariant`/`VariantTag`/`VariantPayload`, runtime
  value `RuntimeValue::Enum`). MonoType is unaware of it—the user-visible type at the typecheck
  layer remains the interface name. Every concrete value that enters an existential-type position is
  automatically wrapped as a variant value (a uniform opaque representation with the semantics
  described in §6.4).
- **Wrapping point**: Typecheck performs a targeted traversal at points where the "concrete vs.
  existential" distinction is made (annotated let/call argument/return/list literal element),
  producing a span-keyed mandatory table. IR generation injects wrapping according to the span.
  Missing wrapping is loudly rejected by a runtime guard (`VariantTag`/`VariantPayload` must verify
  that the value is a variant value belonging to the named group). In the worst case, this produces
  an explicit runtime error during testing; it never silently produces incorrect data.
- **Dispatch**: A jump chain of variant-number comparisons unpacks the payload in each arm and then
  makes a static call to the concrete method. The RFC-004 rebinding form (`Type.method = fn[n]`)
  likewise participates in dispatch after being reordered according to the binding site.
- **Isolation**: Legacy trait constraints (such as `Drawable: Type = {..}`, without generic
  parameters) do not use variant dispatch, and their behavior remains unchanged.

**v1 boundary (later stages)**: Cross-unit LTO variant merging (§6.5); pattern matching on Group
values (dependent on IR support for variant patterns in `match`); reflection interactions;
Move-into-container semantics; `Any`/type-variable forwarding and inference-type lambda boundaries
(fallback = runtime guard).

---

## Use-case analysis

### Basic interface implementation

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

### Multiple interface implementations

```yaoxiang
# Multiple interfaces
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

Pet: (Self: Type) -> Type = {
    name: (self: &Self) -> String,
}

# The type implements multiple interfaces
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

### Generic interfaces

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

### Heterogeneous containers

```yaoxiang
# Interface definition
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

# Type definition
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

### Plugin systems

```yaoxiang
# Interface definition
Plugin: (Self: Type) -> Type = {
    name: (self: &Self) -> String,
    execute: (self: &Self) -> Void,
}

# Main program
main: () -> Void = {
    # Load the plugin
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

1. **Concise**: No `impl` keyword is required
2. **Flexible**: Method implementations are supported both internally and externally
3. **Unified**: Consistent overloading rules
4. **Convenient**: Concise default value syntax
5. **Zero overhead**: No vtable; compile-time type collection
6. **Type safety**: Interface matching is checked at compile time
7. **Transparent to users**: There is no need to write `dyn Animal + 'a`

### Disadvantages

1. **Limitation**: Runtime dynamic types (full duck typing) are not supported
2. **Compile-time overhead**: An enum variant and match dispatch code must be generated for each
   interface
3. **Type set**: The type set must be fully known at compile time (within a single compilation unit)

### Mitigations

1. **Plugin systems**: Supported through compile-time interface matching checks
2. **Type set**: Ownership tracking with incremental construction—collection occurs at each
   `append`/construction point rather than through a global scan
3. **Across compilation units**: Enum variant sets are merged at link time, sharing the mechanism
   used for link-time monomorphization

---

## Alternatives

| Option               | Why it was not selected                  |
| -------------------- | ---------------------------------------- |
| `impl` keyword       | Increases syntactic complexity           |
| Vtable (`dyn Trait`) | Requires brand annotations (`'a`)        |
| Full duck typing     | Runtime overhead and lack of type safety |
| Manual enum wrapping | Places a heavy burden on users           |

---

## Relationship to RFC-009

**Brands and interface implementations**:

- Interface implementations occur at the type layer and do not involve brands
- Brands exist at the borrow-proof layer (RFC-009a)
- The two are orthogonal and do not affect each other

**Dynamic dispatch and brands**:

- Dynamic dispatch uses an implementation proof and requires no brand annotations
- The implementation proof is generated at compile time, with zero runtime lookup
- This avoids the complexity of `dyn Trait + 'a`

**Ownership of heterogeneous containers**:

- Placing a value into `List(Animal)` uses Move semantics (RFC-009), and the original variable
  cannot be accessed again
- Indexed access `animals[0]` returns `&AnimalGroup` (the compiler-generated enum), and the brand
  projection chain is `animals → animals[0] → enum_variant → field`
- Mutable access is implemented indirectly through interface methods, without exposing
  `&mut AnimalGroup` to users

## Interface inheritance

Interfaces may contain other interfaces. **No new syntax is introduced**—the same syntactic position
used when a type declares an interface is used:

```yaoxiang
Animal: (Self: Type) -> Type = {
    speak: (self: &Self) -> String,
}

Pet: (Self: Type) -> Type = {
    Animal(Self),                       # Pet inherits Animal — no new keyword
    name: (self: &Self) -> String,
}

# When Dog implements Pet, it must satisfy all methods of Animal and Pet
Dog: Type = {
    x: Int,
    Pet(Dog),
    speak: (self: &Dog) -> String = "Woof",  # From Animal
    name: (self: &Dog) -> String = "Buddy",  # From Pet
}
```

**Design principles:** Inheritance exists, but should not be overused. The primary composition
mechanism is multiple interface instantiation (`Dog: Type = { Animal(Dog), Pet(Dog), ... }`). A type
can directly declare every interface it satisfies without expressing the relationship through an
inheritance tree. Interface inheritance should only be used when there is an explicit "is-a"
hierarchy.

**Compiler processing:** Expand the inheritance chain. `Pet(Self)` expands to
`{ all methods of Animal(Self), name: ... }`. When `Dog` declares `Pet(Dog)`, `Self ↦ Dog` is
substituted, and the compiler verifies that `Dog` satisfies all methods of both `Animal(Dog)` and
`Pet(Dog)`.

**Self substitution in interface inheritance**: In
`Pet: (Self: Type) -> Type = { Animal(Self), ... }`, the `Self` in `Animal(Self)` is `Pet`'s `Self`
parameter and is substituted later. When `Dog` implements `Pet(Dog)`, `Self ↦ Dog`, and
`Animal(Self)` becomes `Animal(Dog)`. This is exactly consistent with the argument-passing semantics
of generic functions.

## Default method implementations

Interfaces may provide default method implementations. Implementing types may choose to override
them or inherit the default implementation:

```yaoxiang
fmt: (Self: Type) -> Type = {
    display: (self: &Self) -> String,                      # Must be implemented
    debug: (self: &Self) -> String = self.display(),       # ✅ References a method from the same interface
    summary: (self: &Self) -> String = f"<{self.name}>",  # ❌ Compile error: self.name is not in fmt
}
```

**Core constraint: an interface cannot assume anything about its implementations.** A default method
may only reference methods already declared in the same interface. Fields of the concrete type and
methods from other interfaces are invisible to default methods—the interface is a closed contract
and cannot reach into the implementing type's pockets. Violating this constraint is reported
directly at **interface definition time**.

**Inheritance can assume base-interface implementations:** When interface `Pet(Self)` inherits
`Animal(Self)`, `Pet`'s default methods may use methods declared by `Animal`, because inheritance
guarantees their presence.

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

**Compile-time behavior:** When a type implements an interface, the compiler processes each method
as follows:

1. The type provides it → use the type's method
2. The type does not provide it, but the interface has a default → inline the default implementation
   into the type (zero vtable overhead)
3. The type does not provide it, and the interface has no default → compile error

**Design principle:** Default methods are similar to the automatic derivation mechanism for
`Copy`/`Clone`—the compiler generates them when needed, and users may override them. No
`virtual`/`override`/`super` keywords are introduced.

---

## Implementation phases

| Phase    | Content                                                                     | Dependencies |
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

## Design decision record

| Decision                          | Resolution                                                                                                                       | Rationale                                                                                                                                                                            |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Interface declaration syntax      | Interfaces are parameterized types `(Self: Type) -> Type` and are instantiated during implementation                             | Eliminates the `Self` magic keyword and fully aligns with RFC-011's generics system                                                                                                  |
| Self type parameter               | Explicit type parameter; only syntax checking at interface definition and complete checking at instantiation points              | Avoids free type variables in HM inference                                                                                                                                           |
| Dynamic dispatch                  | Compile-time type collection + automatic enum generation                                                                         | No vtable, zero runtime lookup, and transparent to users                                                                                                                             |
| External method declaration       | Supported                                                                                                                        | As flexible as internal declarations; the compiler collects definitions across files                                                                                                 |
| Overriding                        | Forbidden (identical signatures produce an error)                                                                                | Overriding leads to unpredictable behavior, while overloading covers all cases                                                                                                       |
| Interface inheritance             | Supported, with no new syntax                                                                                                    | Uses the same syntactic position as a type declaring an interface. Composition through multiple interface instantiations is encouraged, while deep inheritance trees are discouraged |
| Default method implementation     | Supported, similar to automatic Copy/Clone derivation                                                                            | The interface provides a default body that the compiler inlines into the implementing type; users may override it. No virtual/override keywords are introduced                       |
| Default method constraint         | Validated at interface definition: only methods from the same interface may be referenced, and implementations cannot be assumed | An interface is a closed contract. Inheritance may assume base-interface implementations, but an interface cannot assume the implementation type's fields/methods                    |
| Type collection strategy          | Ownership tracking with incremental construction—collection occurs at each append/construction point                             | Rather than globally scanning every implementor, enum variants are expanded incrementally at ownership operation points                                                              |
| ImplementationProof               | Compile-time-only concept; erased at runtime                                                                                     | Runtime dispatch uses enum matching, and the proof is used only for compile-time validation                                                                                          |
| Across compilation units          | LTO merges enum variants                                                                                                         | Existential types cross compilation-unit boundaries; each unit generates partial enums, which are merged during the LTO stage                                                        |
| Field/method namespace            | Unified namespace; conflicts produce an error                                                                                    | Field access `point.x` and method call `point.x()` are syntactically indistinguishable, so a unified namespace avoids ambiguity                                                      |
| Heterogeneous container ownership | Move semantics; the original variable is unusable after insertion                                                                | Consistent with the RFC-009 ownership model                                                                                                                                          |
| Brand projection                  | Match pattern bindings produce child brands equivalent to field projection                                                       | Consistent with the RFC-009a brand-tree mechanism; enum variant projections are valid brand-tree paths                                                                               |
| Receiver spelling convention      | `&Self` borrow / `&mut Self` mutable borrow / by-value = Move                                                                    | The receiver follows signature semantics (RFC-009); interfaces borrow by default, and historical by-value spellings have been migrated to `&Self`                                    |

## Open questions

- [x] ~~Interface inheritance (an interface can inherit other interfaces)~~ → Supported, with no new
      syntax. `Pet: (Self: Type) -> Type = { Animal(Self), ... }`
- [x] ~~Default method implementations (interfaces can provide default implementations)~~ →
      Supported, similar to automatic Copy derivation. The interface provides the body, which the
      compiler inlines on demand
- [x] ~~Self as an implicit magic keyword~~ → Eliminated. `Self` is an explicit type parameter, and
      an interface is `(Self: Type) -> Type`
- [ ] Advanced uses of interface constraints (associated types, GAT)—associated types are
      implemented through generic interface parameters (`Container: (Self: Type, T: Type) -> Type`),
      while GAT requires further design
- [ ] Interaction with closures (closures implementing interfaces)—the initial strategy is that
      closures cannot directly implement interfaces and require a wrapper type. Interface
      implementations for anonymous types are deferred to a later RFC

---

## References

- [RFC-011: Generic Type System Design](011-generic-type-system.md) — parent RFC
- [RFC-009: Ownership Model Design](009-ownership-model.md) — ownership system
- [RFC-009a: Borrow Proof Pipeline](009a-borrow-proof-pipeline.md) — brand mechanism
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — unified syntax

---

## Lifecycle and disposition

| Status       | Location                    | Description            |
| ------------ | --------------------------- | ---------------------- |
| **Accepted** | `docs/design/rfc/accepted/` | Formal design document |

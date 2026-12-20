# Module System Specification

This document defines the module system specification for YaoXiang: how modules are defined, how
`use` imports them, what the export surface is, and how scopes are organized.

Design basis: [RFC-029 Module Semantics](../../rfc/accepted/029-module-semantics.md),
[RFC-029g Removing the `pub` Keyword and Automatic Binding](../../rfc/accepted/029g-remove-pub-and-auto-bind.md).

For user-facing guidance, see [Module System](../../guide/modules).

---

## Chapter 1: Module Definitions

### 1.1 A Module Is a File

A module uses a file as its boundary. Each `.yx` file is a module, with no `module` / `mod`
declaration keywords.

```yaoxiang
// math/geometry.yx
Point: Type = { x: Float, y: Float }

distance: (a: Point, b: Point) -> Float = { ... }
```

### 1.2 A Module = a Set of Top-Level Bindings

The “contents” of a module are precisely its set of top-level bindings. In the preceding example,
the contents of the `math.geometry` module are equivalent to:

```
{ Point: Type, distance: (Point, Point) -> Float }
```

A module is therefore an **open record**—there is no export list that must be declared item by item;
the module is all of its top-level bindings.

### 1.3 Path Mapping

A module path maps segment by segment to files, with the **file form checked before the directory
form**:

| Module path | Lookup order                                        |
| ----------- | --------------------------------------------------- |
| `a.b`       | `<base>/a/b.yx` → if not found, `<base>/a/b/mod.yx` |
| `a`         | `<base>/a.yx` → if not found, `<base>/a/mod.yx`     |

`mod.yx` is the **convention** for a directory entry file (the “house number”), not the sole entry
point (the “lock”)—both `a.yx` and `a/mod.yx` can host module `a`.

::: danger Do not use `index.yx` Following the Rust convention, `index.yx` is **not recognized** in
YaoXiang. When using `src/helper/index.yx`, `use helper` reports E5001. Directory entry files must
be named `mod.yx`. :::

When both forms exist simultaneously, the module path becomes ambiguous and an error is reported
(RFC-029 §4).

### 1.4 Lookup Starting Point

`<base>` is resolved by trying the following locations in order:

1. The importer's directory
2. The project root

---

## Chapter 2: Module Imports

`use` performs record destructuring: it brings the target module's bindings into the current scope.

### 2.1 Grammar

```
Import       ::= 'use' ModuleRef ImportSpec?
ImportSpec   ::= 'as' Identifier
              |  '{' ImportItems '}'
ImportItems  ::= ImportItem (',' ImportItem)* ','?
ImportItem   ::= Identifier ('as' Identifier)?
ModuleRef    ::= Identifier ('.' Identifier)*
```

### 2.2 Forms

| Syntax              | Semantics                                              | Example                                  |
| ------------------- | ------------------------------------------------------ | ---------------------------------------- |
| `use path`          | Introduces the `path` namespace; access it as `path.x` | `use std.io` → `io.print(...)`           |
| `use path.{x, y}`   | Directly binds `x` and `y` in the current scope        | `use std.math.{sqrt}` → `sqrt(...)`      |
| `use path.{x as y}` | Binds `x` as `y`                                       | `use std.io.{print as say}` → `say(...)` |
| `use path as alias` | Introduces the `path` namespace and renames it         | `use helper as h` → `h.label(...)`       |

The two paths bound by `use path.{a, b}` refer to **the same set of top-level bindings**, so
`use a.{Point}` and `use a.geometry.{Point}` point to the same binding.

### 2.3 Explicitly Unsupported Syntaxes

The following forms are explicitly rejected in RFC-029, and the implementation rejects them as well:

| Syntax                     | Disposition                        | Actual behavior                                    |
| -------------------------- | ---------------------------------- | -------------------------------------------------- |
| `use path.*`               | Wildcard import; not adopted       | Parsing fails                                      |
| `from path use item`       | Python-style; not adopted          | Parsing fails                                      |
| `use path.{item} as alias` | Positional alias; not adopted      | Parsing fails; suggests `use path.{item as alias}` |
| `use .relative`            | Relative import; not in the design | Parsing fails (E0011)                              |

::: warning Positional aliases and inline aliases are not the same `use std.io.{print} as p` (an
alias **after** the braces) is explicitly rejected; `use std.io.{print as p}` (an alias **inside**
the braces) is supported. The compiler's diagnostic points this out. :::

### 2.4 Name Conflicts

When two module paths refer to bindings with the same name, the import fails. Use an inline alias to
distinguish them.

---

## Chapter 3: Export Surface

### 3.1 No Visibility Mechanism

**This language does not introduce any visibility mechanism.** There is no `pub`, `private`, or
`export`.

RFC-029 makes this decision, and RFC-029g further removes the `pub` keyword entirely from the lexer,
AST, type checker, dead-code exemptions, formatter, and LSP.

### 3.2 All Top-Level Bindings Are Importable by Default

Every top-level binding in a module—functions, types, and constants, whether or not annotated with a
type—is visible to all code that can write that module's path.

```yaoxiang
// helper/mod.yx
plain: () -> String = "顶层绑定可被导入"

// Another module can import it directly
use helper

main = () => {
    print(helper.plain())
}
```

All top-level bindings are importable by default, without visibility modifiers.

Accessing a name that does not exist on the module, or that is not a top-level binding, reports
E1043, “The module does not export this member.” To bring in only selected names, use the braced
form `use helper.{plain}` to import them selectively.

### 3.3 Method Bindings Are Explicit

Methods are not bound automatically through `pub`. The method form is an **explicit composition**:

```yaoxiang
Point: Type = { x: Float, y: Float }

// Explicit method: the first parameter is self
Point.distance: (self: &Point, other: &Point) -> Float = {
    dx = self.x - other.x
    dy = self.y - other.y
    (dx * dx + dy * dy).sqrt()
}
```

The explicit form is strictly more expressive—it supports multi-position bindings and unit
bindings—and is the only method form.

---

## Chapter 4: Scopes

### 4.1 Scope Hierarchy

- **Module scope**: bindings at the top level of a file
- **Block scope**: each `{}` establishes a level; declarations in an inner scope do not leak into
  the outer scope
- **Function scope**: inside a function body

### 4.2 Declarations and Shadowing

YaoXiang has no `let` keyword. Is `x = value` a declaration or an assignment? Follow one principle:

**Assignments take priority.** A declaration happens only once, but an assignment happens many
times. Keep the high-frequency operation on the shortest path.

```
x = value:
    沿作用域链向外查找 x
      → 找到 mut x          ：赋值，OK（通过 &mut 令牌）
      → 找到 x（不可变，存活）：E2010 不可重新赋值
      → 找不到：在当前作用域新声明（唯一的声明路径）

mut x = value:
    → 当前作用域已存在 x ：E2002 重复定义
    → 外层作用域存在 x   ：E2013 禁止遮蔽（显式新声明不能与外层同名）
    → 无冲突：新可变声明
```

- **Same scope**: A name may be declared only once (E2002)
- **Inner scope without `mut`**: Look outward first, then assign or report an error
- **Inner scope with `mut`**: An explicit new declaration; sharing a name with the outer scope is
  forbidden (E2013)

> **Blocks are true scopes**: The premise of "looking up the scope chain" is that each `{}` block
> actually establishes a level—names declared in the inner scope **do not leak into the outer
> scope**.

#### Same Scope

```yaoxiang
x = 10
x = 20              // E2010: 'x' is immutable and cannot be reassigned

mut y = 10
y = 20              // OK: same binding, reassigned
mut y = 30          // E2002: 'y' is already defined in this scope (the explicit new declaration conflicts with the existing name)

z = 10
mut z = 20          // E2002: 'z' is already defined in this scope (mut cannot replace an existing declaration)
```

Note that `x = 20` reports **E2010** (immutable and cannot be reassigned), not E2002 (duplicate
definition): `x = value` without `mut` is semantically an **assignment** that searches outward along
the scope chain, not “declaring another x.” Only `mut x = value` is an explicit new declaration, and
a name collision there reports E2002.

#### Rebinding After a Move

When the value of an immutable variable is moved (consumed), the variable enters the **moved**
state—the name still occupies a slot in the scope, but the value is no longer accessible.

**The moved state is not an input to the declaration decision.** To make the name available again,
use an **explicit redeclaration**:

```yaoxiang
// Pipeline-style data flow: each step consumes the old value and produces a new one
mut data = fetch()           // Explicit mutable declaration
mut data = transform(data)   // E2002: data already exists in the same scope
```

The moved state is a path-sensitive data-flow property: a move in a branch produces a conservative
result at the merge point. Redeclaring a name follows the assignment-first rule in 4.2.

**Rebinding requires an explicit `mut` declaration:**

```yaoxiang
// Equivalent explicit form
mut data1 = fetch()
data2 = transform(data1)  // data1 is moved and cannot be used again
mut data3 = filter(data2)
```

**Semantic separation:**

| Operation                 | Meaning                                             | Mechanism              | Syntax                             |
| ------------------------- | --------------------------------------------------- | ---------------------- | ---------------------------------- |
| **Rebinding**             | The old value disappears and a new value is created | Move + new declaration | `mut x = f(x)` (new name or `mut`) |
| **In-place modification** | The value at the same memory location changes       | mut assignment         | `mut x = v`; `x = w`               |

**Constraints:**

- Only values that own their contents can be moved. References (`&T`, `&mut T`) are copied rather
  than moved
- Move checking is performed at compile time (CFG + data flow), and reading a variable in the moved
  state in any expression reports E2014
- A declaration must include an initializer:
  `LetStmt ::= ('mut')? Identifier (':' TypeExpr)? '=' Expr`—a pure annotation declaration such as
  `x: Int` does not conform to the grammar and reports E0012

```yaoxiang
// Reading after a move → error
data = fetch()
result = process(data)   // data is moved
print(data)              // E2014: 'data' has been moved and cannot be used again

// References do not trigger a move
ref_data = &value
copy1 = ref_data         // The reference is copied; ref_data remains usable
copy2 = ref_data         // OK

// Across scopes: the moved state propagates
data = fetch()
{
    data = transform(data)  // Moves the outer data → rebinding (a new declaration in the inner scope)
    print(data)             // OK: uses the inner data
}
print(data)                 // E2014: the outer data has been moved
```

#### Across Scopes

```yaoxiang
// Outer immutable; inner assignment → an immutable variable cannot be reassigned
x = 10
{
    x = 20          // E2010: 'x' is immutable and cannot be reassigned
}
{
    mut x = 20      // E2013: cannot shadow the existing variable 'x' (explicitly declares a new binding)
}

// Outer mut; inner assignment → modifies the same binding
mut y = 10
{
    y = 20          // OK: same binding, modified through an &mut token
}
print(y)            // 20

// Outer mut; the inner scope cannot declare the same name
mut z = 10
{
    z = 30          // OK: same binding
}
{
    mut z = 30      // E2013: cannot shadow the existing variable 'z'
}

// Multiple nested levels: mut reaches through every level
mut a = 0
{
    {
        a = 10      // OK
    }
}
print(a)            // 10

// Immutable values also cannot be reassigned at any nesting level
b = 0
{
    {
        b = 10      // E2010: 'b' is immutable and cannot be reassigned
    }
}
```

#### `for` Loops

```yaoxiang
// The loop variable is a new binding on each iteration, not a modification
for i in 1..5 {
    print(i)        // OK: binds a new value on each iteration
    i = 10          // E2010: the immutable loop variable cannot be reassigned
}

for mut i in 1..5 {
    i = 10          // OK: mutable loop variable
}

// The loop variable cannot shadow an outer variable
i = 0
for i in 1..5 {     // E2013: cannot shadow the existing variable 'i'
}

// A mut outer accumulator can be modified inside the loop
mut sum = 0
for i in 1..5 {
    sum = sum + i   // OK: same binding, modified through an &mut token
}
print(sum)          // 15

// An immutable outer variable cannot be modified inside the loop
sum2 = 0
for i in 1..5 {
    sum2 = sum2 + i // E2010: 'sum2' is immutable and cannot be reassigned
}
```

#### Related Error Codes

| Error code | Message                                        | Trigger                                                                             |
| ---------- | ---------------------------------------------- | ----------------------------------------------------------------------------------- |
| E2002      | `'{name}' is already defined in this scope`    | Duplicate declaration in the same scope, whether mut or not                         |
| E2010      | `Cannot assign to immutable variable '{name}'` | Inner assignment without `mut` where the outer variable is immutable and not moved  |
| E2013      | `Cannot shadow existing variable '{name}'`     | Inner explicit declaration (`mut x` or `x: Type`) has the same name as an outer one |
| E2014      | `'{name}' has been moved and cannot be used`   | Reading a variable that has been moved                                              |

---

## Chapter 5: Directory Organization

### 5.1 Structure

```
src/
├── main.yx          // Top-level file
├── math/
│   ├── mod.yx       // Directory entry (module math)
│   ├── vector.yx    // Module math.vector
│   └── matrix.yx    // Module math.matrix
└── utils/
    ├── mod.yx       // Directory entry (module utils)
    └── string.yx    // Module utils.string
```

### 5.2 Directory Entry

A directory's `mod.yx` serves as the module entry point for that directory:

```yaoxiang
// math/mod.yx
use math.vector
use math.matrix

Vector = vector.Vector
Matrix = matrix.Matrix
```

Notice that there is **no `pub`** here—`Vector` and `Matrix` are ordinary top-level bindings and are
directly visible to importing code (see §3.2).

---

## Chapter 6: Diagnostics

| Error code | Meaning                                           | Typical trigger                                                                |
| ---------- | ------------------------------------------------- | ------------------------------------------------------------------------------ |
| E5001      | Module not found                                  | Incorrect path; `index.yx` used as a directory entry; dependency not installed |
| E5003      | The requested export does not exist in the module | Import name is misspelled, such as `read` instead of `read_line`               |

In project mode, E5001 includes an additional hint: when a dependency is missing, it recommends
running `yx install`.

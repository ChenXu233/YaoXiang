# FFI Specification

This document defines the FFI (foreign function interface) specification for the YaoXiang
programming language, including type definitions, function declarations, method bindings, and the
handling of opaque types.

> **Detailed design**: The complete design, motivations, and trade-offs of FFI are described in
> [RFC-026: FFI Core Mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).

---

## Chapter 1: Overview

### 1.1 Core Principles of FFI

```
所有 {} 中的 return 都是将内容返回给上一作用域
默认没有 return 为返回 Void
```

### 1.2 Components of FFI

| Component            | Description                                 | Syntax                 |
| -------------------- | ------------------------------------------- | ---------------------- |
| Type definition      | Defines an FFI type (opaque or transparent) | `unsafe {}` + `return` |
| Function declaration | Declares an external function               | `native("symbol")`     |
| Method binding       | Binds a method to a type                    | `[0]` syntax           |

---

## Chapter 2: FFI Type Definitions

### 2.1 Opaque Types

Opaque types are defined in an `unsafe {}` block and returned to the enclosing scope with `return`:

```yaoxiang
// Define an opaque type in an unsafe block
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void  // Raw pointer
    }
    return SqliteDb
}

// SqliteDb is available outside the unsafe block
db = sqlite3_open("test.db")

// ❌ Compilation error: the handle field requires unsafe permissions
handle = db.handle

// ✅ Use a method call
db.close()
```

### 2.2 Transparent Types

Transparent types are defined directly and do not require an `unsafe {}` block:

```yaoxiang
// Transparent type
Point: Type = {
    x: Int32,
    y: Int32
}

// Users can create instances directly
p: Point = Point { x: 1, y: 2 }
```

### 2.3 Identifying Opaque Types

The compiler automatically determines whether a type is opaque or empty:

```yaoxiang
// Opaque type (referenced by a native function)
SqliteDb: Type = {}
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
// → SqliteDb is referenced by a native function → opaque type

// Empty type (not referenced by any native function)
MyType: Type = {}
// → MyType is not referenced by any native function → empty type
```

**Identification rules**:

- If the type is referenced by a `native` function → opaque type
- Otherwise → empty type

---

## Chapter 3: FFI Function Declarations

### 3.1 native Syntax

Declare external functions using the `native("symbol")` syntax:

```yaoxiang
// FFI function declaration
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
sqlite3_close: (db: SqliteDb) -> Int32 = native("sqlite3_close")
sqlite3_exec: (db: SqliteDb, sql: String) -> Int32 = native("sqlite3_exec")
```

### 3.2 Parameter Type Mapping

FFI function parameters use YaoXiang types directly, and the compiler automatically handles C type
mapping:

| C type               | YaoXiang type                     |
| -------------------- | --------------------------------- |
| `int`                | `Int32`                           |
| `long`               | `Int64`                           |
| `float`              | `Float32`                         |
| `double`             | `Float64`                         |
| `char`               | `Char`                            |
| `char*`              | `String`                          |
| `bool`               | `Bool`                            |
| `size_t`             | **No direct mapping** (see below) |
| `void*`              | `*Void`                           |
| `struct T*`          | `T` (transparent type)            |
| `typedef struct T T` | `T` (opaque type)                 |

> **`size_t` has no corresponding YaoXiang type**: the type system has only **signed** integer types
> (`src/frontend/core/types/mono.rs:618-632`: `Int` / `Int8` / `Int16` / `Int32` / `Int64`) and
> floating-point types (`Float` / `Float32` / `Float64`), with **no `Uint` or any unsigned types**.
> Use `Int64` for size or length parameters and enforce the upper bound yourself (the actual values
> of `size_t` will never exceed `i64::MAX`, but you must guard against upstream conventions that
> pass negative values back).
>
> (The name `Uint` does appear in the repository, but only in two **non-type** contexts: the
> completion candidate table in `src/lsp/world.rs`, and the `sizeof` fallback branch in
> `src/frontend/core/types/eval/const_eval/eval.rs`. It is not an available type name.)

### 3.3 Return Types

FFI function return types use YaoXiang types directly:

```yaoxiang
// Return an opaque type
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")

// Return a transparent type
get_point: () -> Point = native("get_point")

// Return a primitive type
get_value: () -> Int32 = native("get_value")
```

---

## Chapter 4: Method Bindings

### 4.1 `[0]` Syntax

Use the `[0]` syntax to specify the position of the self parameter in the function's parameter
tuple:

```yaoxiang
// FFI function
sqlite3_close: (db: SqliteDb) -> Int32 = native("sqlite3_close")
sqlite3_exec: (db: SqliteDb, sql: String) -> Int32 = native("sqlite3_exec")

// Method binding (self at position 0)
SqliteDb.close = sqlite3_close[0]
SqliteDb.exec = sqlite3_exec[0]
```

**Invocation**:

```yaoxiang
db = sqlite3_open("test.db")

// Method call
db.close()  // Equivalent to sqlite3_close(db)
db.exec("SELECT * FROM users")  // Equivalent to sqlite3_exec(db, "SELECT * FROM users")
```

### 4.2 Constructor Bindings

Constructor bindings do not use `[0]`; bind them as ordinary functions:

```yaoxiang
// FFI function
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")

// Constructor binding (ordinary function)
SqliteDb.open = sqlite3_open
```

**Invocation**:

```yaoxiang
// Create an instance through the constructor
db = SqliteDb.open("test.db")
```

### 4.3 Binding Location

Method bindings can appear anywhere because types are data containers:

```yaoxiang
// Bind after the type definition
SqliteDb.close = sqlite3_close[0]

// Bind in another file
SqliteDb.exec = sqlite3_exec[0]

// The compiler checks it eventually
```

---

## Chapter 5: FFI Behavior in spawn Blocks

### 5.1 Automatic Serialization of Resource Types

If an FFI type is a resource type, it is automatically serialized in spawn blocks:

```yaoxiang
// SqliteDb is a resource type
(a, b) = spawn {
    db1 = SqliteDb.open("db1.sqlite"),  // SqliteDb resource
    db2 = SqliteDb.open("db2.sqlite")   // Different instance, can run in parallel
}

(a, b) = spawn {
    result1 = db.exec("SELECT ..."),  // The same SqliteDb
    result2 = db.exec("INSERT ...")   // Automatically serialized
}
```

### 5.2 Non-Resource Types Can Run in Parallel

If an FFI type is not a resource type, it can run in parallel in spawn blocks:

```yaoxiang
// Float is not a resource type
(a, b) = spawn {
    result1 = sin(1.0),  // Can run in parallel
    result2 = cos(1.0)   // Can run in parallel
}
```

---

## Chapter 6: yx-bindgen Toolchain (Planned, Not Yet Implemented)

> **Status: Not implemented.** Automatically generating bindings from C header files is the goal of
> [RFC-026b](../../rfc/accepted/026-ffi-core-mechanism.md) (the automation sub-proposal for this
> chapter; there is no separate document in the repository yet), and there is currently **no
> executable entry point**:
>
> - `Cargo.toml` declares only one binary, `[[bin]] yaoxiang-rs`, and does not include `yx-bindgen`;
> - Writing `[build].headers` in the package manifest causes an **immediate error**——
>   `[build].headers requires yx-bindgen (RFC-026b, not yet implemented); remove headers or use [binaries] for precompiled distribution`
>   (`src/package/build/mod.rs:152-159`).

Therefore, this section records only the **design intent** (the form that should be generated after
RFC-026b is implemented), not a currently usable CLI. To do the same thing today, manually write the
content of Chapters 2 through 4—the `unsafe {}` type definitions, `native("symbol")` declarations,
and `[0]` method bindings described in those chapters are all implemented.

### 6.1 Planned Generated Content

- FFI type definitions (unsafe block + return)
- FFI function declarations (native syntax)
- Method bindings ([0] syntax)

### 6.2 Planned Usage and Handwritten Equivalent

```bash
# Planned, not yet implemented:
# yx-bindgen --header /usr/include/sqlite3.h --output sqlite3_bindings.yx
```

The generated output is equivalent to the following handwritten version:

```
// sqlite3_bindings.yx (currently must be written by hand)
// Automatically generated; do not edit manually

// ============================================================================
// Type definitions
// ============================================================================

SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void
    }
    return SqliteDb
}

SqliteStmt = unsafe {
    SqliteStmt: Type = {
        handle: *Void
    }
    return SqliteStmt
}

// ============================================================================
// FFI function declarations
// ============================================================================

sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
sqlite3_close: (db: SqliteDb) -> Int32 = native("sqlite3_close")
sqlite3_exec: (db: SqliteDb, sql: String) -> Int32 = native("sqlite3_exec")
sqlite3_prepare_v2: (db: SqliteDb, sql: String) -> SqliteStmt = native("sqlite3_prepare_v2")
sqlite3_step: (stmt: SqliteStmt) -> Int32 = native("sqlite3_step")
sqlite3_finalize: (stmt: SqliteStmt) -> Int32 = native("sqlite3_finalize")

// ============================================================================
// Method bindings
// ============================================================================

// Constructor (ordinary function)
SqliteDb.open = sqlite3_open

// Method (self at position 0)
SqliteDb.close = sqlite3_close[0]
SqliteDb.exec = sqlite3_exec[0]
SqliteDb.prepare = sqlite3_prepare_v2[0]

// Methods of SqliteStmt
SqliteStmt.step = sqlite3_step[0]
SqliteStmt.finalize = sqlite3_finalize[0]
```

---

## Appendix: FFI Syntax Quick Reference

### A.1 Type Definitions

```yaoxiang
// Opaque type
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void
    }
    return SqliteDb
}

// Transparent type
Point: Type = {
    x: Int32,
    y: Int32
}
```

### A.2 Function Declarations

```yaoxiang
// FFI function declaration
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
sqlite3_close: (db: SqliteDb) -> Int32 = native("sqlite3_close")
```

### A.3 Method Bindings

```yaoxiang
// Constructor (ordinary function)
SqliteDb.open = sqlite3_open

// Method (self at position 0)
SqliteDb.close = sqlite3_close[0]
```

### A.4 Invocation

```yaoxiang
// Create an instance through the constructor
db = SqliteDb.open("test.db")

// Invoke through a method
db.close()
db.exec("SELECT * FROM users")
```

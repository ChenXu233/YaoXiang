---
title: 'RFC-021: Library-Driven FFI Extension and Cross-Language Invocation Support'
status: 'Deprecated'
author: '晨煦'
created: '2026-03-14'
updated: '2026-06-05 (Deprecated)'
---

# RFC-021: Library-Driven FFI Extension and Cross-Language Invocation Support

> **⚠️ Deprecated**: This document has been deprecated, and its content has been merged into
> [RFC-026: FFI Core Mechanism](../accepted/026-ffi-core-mechanism.md).

> **References**:
>
> - [RFC-001: Spawn Model and Error Handling System](001-concurrent-model-error-handling.md)
> - [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](../accepted/008-runtime-concurrency-model.md)
> - [RFC-026: FFI Core Mechanism](../accepted/026-ffi-core-mechanism.md)

## Summary

This document proposes a **library-driven** FFI (Foreign Function Interface) extension approach. The
sole entry point for FFI is the `native("symbol")` declaration and the `FfiRegistry` runtime
registry; the core introduces no second mechanism. Dynamic library loading, cross-language
invocation bindings, and other capabilities are provided on top of this through the standard
library. Invocation bindings for specific languages (such as C, Python, and JavaScript) are
generated automatically by the official toolchain or written as needed by individual projects.

## Motivation

### Shortcomings of the Current Implementation

The current FFI implementation already provides the following capabilities:

- The `native("symbol")` syntax for declaring external functions
- The `FfiRegistry` function registry

However, its functionality is relatively limited:

- It lacks dynamic library loading support
- It has no infrastructure for cross-language invocation
- It lacks an automated binding-generation tool

### Design Philosophy

YaoXiang follows the principle of **"Keep the core simple; push complexity down into libraries"**:

> **Good Taste**: A language's responsibility is to provide atomic capabilities, not an
> all-encompassing feature set. Complexity should be solved through libraries rather than
> accumulated in the compiler.

Therefore, this proposal provides:

- ✅ **Zero syntax changes** — Fully backward compatible; the only FFI entry point is
  `native("symbol")`
- ✅ **Library as Language** — Functionality is extended through standard libraries
- ✅ **Toolchain automation** — Bindings are generated automatically by `yx-bindgen`, rather than
  maintained manually
- ✅ **Progressive enhancement** — Developers bring in capabilities as needed

## Proposal

### 1. Core FFI Library Enhancements

Expand the `std.ffi` module. Note that all calls to external functions still go through a
`native("symbol")` declaration; `std.ffi` provides only helper capabilities.

#### 1.1 Dynamic Library Loading

```yaoxiang
import ffi

# Load a dynamic library (.so/.dll/.dylib)
lib = ffi.load_library("./libmyext.so")

# Obtain function symbols from the library and return symbol names usable by native
ffi.register_library_symbols(lib, [
    "my_function",
    "another_func",
])
```

`load_library` returns a `DynamicLibrary` handle, while `register_library_symbols` registers symbol
names in FfiRegistry's table of known symbols. Users then continue to use them through `native`
declarations:

```yaoxiang
my_func: (a: Int, b: Int) -> Int = native("my_function")
```

There is no second invocation syntax and no `try_call` wrapper.

#### 1.2 Library Management

```yaoxiang
# List loaded libraries
loaded = ffi.loaded_libraries()

# Unload a library
ffi.unload_library(lib)

# Check the library version
ffi.check_version(lib, "1.0.0")
```

#### 1.3 Symbol Resolution

```yaoxiang
# Look up a symbol by name (returns a Symbol struct)
sin_sym = ffi.dlsym("libm.so", "sin")
```

Cross-language calling conventions and type conversion are not handled through a generic runtime
wrapper. Instead, `yx-bindgen` generates them at compile time.

### 2. Dynamic Library Loading Implementation

#### 2.1 Core Data Structures

```rust
pub struct DynamicLibrary {
    handle: *mut std::ffi::c_void,
    path: String,
}

impl DynamicLibrary {
    pub fn load(path: &str) -> Result<Self, FfiError>;
    pub fn get_symbol(&self, name: &str) -> Result<*mut std::ffi::c_void, FfiError>;
    pub fn unload(self) -> Result<(), FfiError>;
}
```

#### 2.2 Error Types

```rust
pub enum FfiError {
    LibraryNotFound { name: String, os_error: Option<OsError> },
    SymbolNotFound { name: String, os_error: Option<OsError> },
    CallFailed { message: String, os_error: Option<OsError> },
    Timeout,
}

pub struct OsError {
    pub code: i32,
    pub message: String,
}
```

`OsError` carries the platform-native error code (`dlerror()` on Linux, `GetLastError()` on
Windows), ensuring debuggability.

### 3. Multi-Language Bindings: A Toolchain Approach

Abandon the fantasy that community maintainers for each language will write binding libraries.
Instead, the official toolchain will generate bindings automatically.

#### 3.1 Architecture Design

```
┌───────────────────────────────────────────────┐
│  YaoXiang 代码                                │
│                                               │
│  // User only writes native declarations       │
│  my_func: (a: Int) -> Int = native("my_func") │
└───────────────────────────────────────────────┘
         ↑                          ↑
         |  编译时                   | 运行时
┌──────────────────┐   ┌────────────────────────┐
│  yx-bindgen       │   │  std.ffi + FfiRegistry  │
│  (C 头文件 → .yx) │   │  - dlopen/dlsym         │
│                   │   │  - LoadLibrary/GetProc  │
└──────────────────┘   └────────────────────────┘
```

#### 3.2 Binding Generator (`yx-bindgen`)

`yx-bindgen` is a standalone CLI tool that generates YaoXiang FFI binding code from C header files:

```bash
yx-bindgen --header /usr/include/sqlite3.h --output sqlite3.yx
```

Example generated output:

```yaoxiang
# Automatically generated; do not edit manually
# Source: /usr/include/sqlite3.h

sqlite3_open: (filename: *const u8, ppDb: *mut *mut opaque) -> Int
    = native("sqlite3_open")

sqlite3_close: (db: *mut opaque) -> Int
    = native("sqlite3_close")

sqlite3_exec: (
    db: *mut opaque,
    sql: *const u8,
    callback: *mut opaque,
    arg: *mut opaque,
    errmsg: *mut *mut u8,
) -> Int
    = native("sqlite3_exec")
```

`yx-bindgen` is officially maintained and guarantees:

- Complete type mappings (`int` → `Int`, `char*` → `*const u8`, `void*` → `*mut opaque`)
- Struct layout alignment (automatic `#[repr(C)]` equivalent)
- Callback signature conversion

#### 3.3 Officially Maintained Binding Packages

The YaoXiang core team does not promise to maintain generic binding libraries for every language.
However, it provides an official `libc` binding package covering a subset of the POSIX and Windows
APIs as an FFI best-practice example and foundational capability.

Bindings for other languages and libraries will:

- Be generated independently using `yx-bindgen`
- Be publishable as YaoXiang packages, such as `libsqlite3`, `libcurl`, and `libsdl2`
- Not be maintained by the core team, although package publishing and version-management mechanisms
  will be provided

### 4. Type Conversion Layer

#### 4.1 Compile-Time Type Mapping

Type conversion is statically determined when `yx-bindgen` generates code, rather than being
implemented through runtime wrappers:

| C Type       | YaoXiang Type     | Conversion Method           |
| ------------ | ----------------- | --------------------------- |
| `int`        | `Int`             | Direct value passing        |
| `char*`      | `*const u8`       | Pointer passing             |
| `void*`      | `*mut opaque`     | Opaque pointer              |
| `struct T`   | `extern struct T` | Memory layout matching      |
| `int*`       | `*mut Int`        | Pointer passing (mutable)   |
| `const int*` | `*const Int`      | Pointer passing (read-only) |

#### 4.2 Manual Conversion (Standard Library Assistance)

```yaoxiang
# Explicit conversion
raw_ptr = ffi.to_pointer(my_bytes)
c_string = ffi.to_c_string(my_string)
```

### 5. Memory Ownership Model

#### 5.1 Basic Principles

Every memory allocation that crosses an FFI boundary must explicitly answer two questions:

1. **Who allocates it?** (the C-side `malloc` / the YaoXiang-side runtime)
2. **Who frees it?** (the C-side `free` / the YaoXiang-side runtime)

When generating code, `yx-bindgen` adds annotations for common patterns:

```yaoxiang
# Allocated in C; the caller must free it
sqlite3_exec: (...) -> Int
    = native("sqlite3_exec")
    # memory: C-allocated, caller must free errmsg via sqlite3_free

# The caller allocates the pointer
read: (fd: Int, buf: *mut u8, count: Int) -> Int
    = native("read")
    # memory: caller-allocated buf
```

The runtime does not automatically manage pointer references across FFI boundaries—ownership
explicitly belongs to the caller.

#### 5.2 String Handling

A `char*` returned by a C function is copied immediately when converted to a YaoXiang `String`.
Ownership of the original pointer is determined by the C function, as declared through annotations,
and it is not automatically freed.

### 6. Safety Considerations

#### 6.1 Concurrency Safety

FFI function calls **do not participate in DAG scheduling by default** and are treated as blocking
operations. C functions confirmed to be reentrant may be marked with `@concurrent`:

```yaoxiang
# Pure function with no global state; safe for concurrent use
sin_safe: (x: Float) -> Float = native("sin")
    # reentrant: true

# Has global state; cannot be used concurrently
strtok: (s: *const u8, delim: *const u8) -> *const u8 = native("strtok")
    # reentrant: false
```

Wherever possible, `yx-bindgen` annotates standard C library functions with reentrancy information,
such as the `_r` variants of `strtok`.

**Requirements for asynchronous callers:** Before invoking an FFI function, the caller must ensure
that the target function is reentrant. The runtime does not perform automatic detection—this is not
a problem that can be solved statically.

#### 6.2 Error Isolation

- FFI call errors are propagated through the `Result` type, if the function declares a `Result`
  return type
- A timeout mechanism prevents external functions from deadlocking

```yaoxiang
# Call with a timeout (implemented at the FfiRegistry layer)
result = ffi.call_with_timeout("blocking_func", 5000)  # 5-second timeout
```

#### 6.3 Pointer Safety

- Pointer parameters require an `unsafe` marker on the YaoXiang side
- The caller is responsible for guaranteeing pointer lifetimes across FFI boundaries

### 7. Compiler Changes

**Zero syntax changes** — Only a `native("symbol")` declaration is required, which is already
implemented in the current compiler.

Add the following to the interpreter/runtime:

- Dynamic library loading instruction (the FFI binding for `DynamicLibrary`)
- Timeout mechanism

### 8. Rejected Features

The following features were explicitly excluded after review and will no longer be included in the
RFC:

- **`ffi.try_call`**: Redundant; `native` and a `Result` return type already exist
- **`ffi.verify_signature`**: Performing the compiler's job at runtime is the wrong abstraction
  layer
- **`ffi.async_call`**: Can be considered only after the reentrancy contract model has been
  clarified
- **Community-maintained binding table**: Not actionable; replaced by the `yx-bindgen` toolchain
  approach

## Trade-offs

### Advantages

- ✅ **Zero syntax changes** — The only FFI entry point is `native("symbol")`, providing full
  backward compatibility
- ✅ **Library as Language** — Functionality is introduced progressively through standard libraries
- ✅ **Toolchain-driven** — `yx-bindgen` automatically handles binding generation
- ✅ **Memory safety** — The ownership model is explicit, with no use-after-free caused by automatic
  reclamation
- ✅ **Debuggability** — Errors carry native OS error codes

### Disadvantages

- ⚠️ Type safety is limited by the expressive capabilities of C headers (`void*` cannot be
  distinguished statically)
- ⚠️ `yx-bindgen` requires ongoing maintenance to keep up with developments in the C standard
- ⚠️ Bindings for non-C languages (Python/JS/Java) must be handled by individual projects, with no
  unified solution

## Implementation Strategy

### Phase 1: Core Library (v0.7)

- [ ] Expand the `std.ffi` module
- [ ] Implement the `DynamicLibrary` structure
- [ ] Support Linux/macOS (`dlopen`/`dlsym`)
- [ ] Support Windows (`LoadLibrary`/`GetProcAddress`)
- [ ] Add a timeout mechanism to the runtime
- [ ] Add unit tests

### Phase 2: yx-bindgen (v0.8)

- [ ] Implement a C header parser (based on existing Clang bindings or a hand-written parser)
- [ ] Implement the type-mapping system
- [ ] Generate `native("symbol")` declarations
- [ ] Generate struct layouts
- [ ] Add integration tests that generate bindings for real C libraries such as SQLite3 and libcurl

### Phase 3: Ecosystem Foundation (v0.9)

- [ ] Publish an official `libc` binding package covering a subset of the POSIX and Windows APIs
- [ ] Establish binding package publishing specifications
- [ ] Add documentation on FFI best practices, memory ownership, and concurrency safety contracts

## Relationship to Other RFCs

- **RFC-001**: FFI invocations are treated as external functions and default to `@block` (no
  participation in DAG scheduling)
- **RFC-008**: Scheduler decoupling design, with FFI invocations treated as independent tasks
- **RFC-020**: Detailed scheduling-layer design covering the scheduling semantics of FFI nodes in
  DAGs, Phi nodes, loop unrolling, and related topics

## Open Questions

- [ ] Does `yx-bindgen` need to be integrated into the build system (`yaoxiang build`)?
- [ ] How should FFI support be designed for the WASM platform? (WASM's import mechanism is
      completely different from `dlopen`)
- [ ] Should `cxx-bindgen` be provided to handle C++ name mangling? (Optional; to be considered
      after v1.0)

---

## Appendix A: Design Decision Record

| Decision                                  | Resolution                               | Rationale                                   | Date       | Author |
| ----------------------------------------- | ---------------------------------------- | ------------------------------------------- | ---------- | ------ |
| Unify the FFI entry point                 | Keep only `native("symbol")`             | Avoid API fragmentation                     | 2026-05-29 | 晨煦   |
| Exclude `try_call`                        | Do not implement                         | Redundant; the `Result` type already exists | 2026-05-29 | 晨煦   |
| Exclude `verify_signature`                | Do not implement                         | Performing the compiler's job at runtime    | 2026-05-29 | 晨煦   |
| Community-maintained bindings → toolchain | Generate automatically with `yx-bindgen` | An unworkable fantasy                       | 2026-05-29 | 晨煦   |
| OS error codes                            | `FfiError` must include `os_error`       | An API that cannot be debugged is useless   | 2026-05-29 | 晨煦   |
| Zero syntax changes                       | Depend on library implementation         | Keep the core simple                        | 2026-03-14 | 晨煦   |
| Dynamic library loading                   | Use `dlopen`/`dlsym`                     | Standard OS interfaces                      | 2026-03-14 | 晨煦   |
| Error handling                            | Use the `Result` type                    | Consistency                                 | 2026-03-14 | 晨煦   |

## Appendix B: Example Code

### Complete Example: Using a C Library

```yaoxiang
# Load the C math library
libm = ffi.load_library("libm.so")

# Register C symbols with the runtime table (yx-bindgen does this at compile time)
ffi.register_library_symbols(libm, ["sin", "cos", "sqrt"])

# Use them through native declarations
sin_f: (x: Float) -> Float = native("sin")
cos_f: (x: Float) -> Float = native("cos")

# Call directly
result = sin_f(3.14159 / 2)

# Use Result when calling a C function that may fail
file_open: (path: *const u8, mode: *const u8) -> Result(*mut opaque, Int)
    = native("fopen")
```

### Using yx-bindgen

```bash
# Automatically generate all declarations; no manual writing needed
yx-bindgen --header /usr/include/math.h --output math_bindings.yx

# Import into YaoXiang
import "math_bindings.yx"
# sin_f / cos_f and other symbols are automatically declared as native("sin") / native("cos")
```

---

## References

- [RFC-001: Spawn Model and Error Handling System](001-concurrent-model-error-handling.md)
- [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](../accepted/008-runtime-concurrency-model.md)
- [RFC-026: FFI Core Mechanism](../accepted/026-ffi-core-mechanism.md)
- [Python ctypes Documentation](https://docs.python.org/3/library/ctypes.html)
- [Rust libloading crate](https://docs.rs/libloading/latest/libloading/)

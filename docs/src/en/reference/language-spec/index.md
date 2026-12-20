# Language Specification

The syntax and semantic specification for the YaoXiang programming language.

## Contents

- [Syntax Specification](syntax.md) - Lexical structure, grammar rules, operator precedence
- [Type System](type-system.md) - Primitive types, compound types, generics, interfaces
- [Module System](modules.md) - Module definitions, imports and exports, scopes
- [FFI Specification](ffi.md) - `native` extensions, C ABI type mappings, and opaque types
- [Concurrency Model](concurrency.md) - Block semantics, spawn concurrency primitives, error
  handling, resource types
- [Standard Library](stdlib.md) - Module overview, core library, IO library, math library

## Overview

This specification defines the core syntax and semantics of the YaoXiang programming language. It is
the authoritative reference for the language and is intended for compiler and toolchain
implementers.

### Specification Structure

1. **Syntax Specification**: Defines the language's lexical structure, grammar rules, and operator
   precedence
2. **Type System**: Defines the language's type system, including primitive types, compound types,
   generics, and traits
3. **Module System**: Defines the language's module system, including module definitions, imports
   and exports, and scopes
4. **FFI Specification**: Defines `native("symbol")` declarations, `unsafe {}` opaque types, and
   `[0]` method bindings
5. **Concurrency Model**: Defines the language's concurrency model, including spawn primitives and
   the memory model
6. **Standard Library**: Defines the language's standard library, including the core library, IO
   library, and math library

### Version Information

- Compiler version: Synchronized with the `version` in `Cargo.toml`; currently <!-- yx-version -->
- Status: Specification
- Author: 晨煦

The specification version is synchronized with the compiler version. See `CHANGELOG.md` and
`Cargo.toml` in the repository root for the version number.

The **module-level API signatures** in this directory are derived from `StdModule::exports()` and
protected by a gate (see
[Standard Library Reference](../stdlib/index.md#documentation-maintenance)).

### Related Resources

- [Tutorial](../../tutorial/index.md) - introductory tutorial and sample code
- [Design Documents](../../explanation/) - language design documents
- [RFC Documents](../../rfc/) - language change proposals

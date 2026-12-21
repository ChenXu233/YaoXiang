---
title: 'RFC-026a: Extensible FFI Mechanism System'
status: 'Under Review'
issue: '#135'
author: 'Chenxu'
created: '2026-06-05'
updated: '2026-10-14'
group: 'rfc-026'
---

# RFC-026a: Extensible FFI Mechanism System

> **Parent RFC**: [RFC-026: FFI Core Mechanism](../accepted/026-ffi-core-mechanism.md)
>
> This RFC defines the extensibility portion of RFC-026—how to integrate FFI mechanisms beyond the C
> ABI (Wasm, Python, custom ABIs) as plugins, as well as the dynamic loading model.

## Abstract

RFC-026 defines the core FFI mechanism, with `Native.c("lib")` using the built-in C ABI. This RFC
represents the ABI mechanism through a pluggable `FfiMechanism`, so that the core does not hard-code
any specific ABI:

1. **`FfiMechanism` abstraction**: Defines the four operations every mechanism must implement
   (library loading, symbol resolution, marshalling, and invocation)
2. **Mechanism tag as mechanism selection**: `Native.c` / `Native.wasm` / `Native.python` each
   select a registered mechanism
3. **Compile-time mechanism registry**: Mechanism tags are validated at compile time; an
   unregistered tag causes a compile error
4. **Static vs. dynamic loading**: Both modes preserve RFC-026's safety boundaries

## Motivation

RFC-026 includes only the C ABI (`Native.c`). However, YaoXiang may need the following in the
future:

- Calling Wasm modules (`Native.wasm`)
- Embedding Python extensions (`Native.python`)
- Supporting user-defined ABIs (proprietary hardware, RPC bridges)

Rather than hard-coding these ABIs into the compiler, abstract "how to load libraries, how to
resolve symbols, how to marshal, and how to invoke" into a trait, with each mechanism implemented as
a plugin. The core recognizes only `FfiMechanism` and no concrete ABI.

### Design Constraints

1. **Compile-time validation of mechanism tags**: The `xxx` in `Native.xxx(...)` must be a
   registered mechanism; otherwise, a compile error is produced
2. **No hard-coded mechanisms**: The compiler does not embed a mechanism list (except for `.c` as
   the reference implementation); mechanisms are registered by plugins. **Status of `.rs` (clarified
   2026-10-14)**: The current code already contains two mechanism tags—`.c` (C ABI, RFC-026) and
   `.rs` (YaoXiang std internal Rust function dispatch, documented in the `interpreter/ffi.rs`
   module and registered by `Native.rs` in `typecheck/mod.rs`). `.rs` is an std implementation
   detail and **not a public mechanism**—it does not use plugin registration and does not expose
   third-party implementations. This RFC's mechanism registry manages only externally pluggable
   mechanisms (starting with `.c`), while `.rs` remains a hard-coded bypass.
3. **Preserve RFC-026's safety boundaries**: Every mechanism must adhere to the type dichotomy,
   marshalling scratch-area isolation, and Move + RAII
4. **Bootstrap compatibility**: The mechanism registry eventually reduces to a YaoXiang `Dict`/`Set`

---

## Proposal

### 1. The `FfiMechanism` Abstraction

Every FFI mechanism implements four operations. This is the key to keeping the core free of
hard-coded ABIs—the compiler calls only this interface and does not know whether the implementation
is backed by C, Wasm, or something else:

```rust
trait FfiMechanism {
    /// Mechanism tag, such as "c" / "wasm" / "python"
    fn tag(&self) -> &str;

    /// Loads a library. C: dlopen/static link; Wasm: instantiate module; Python: import.
    /// Returns a library handle internal to the mechanism.
    fn load_library(&self, id: &str) -> Result<LibraryHandle>;

    /// Resolves a symbol. May be called at compile time to verify that the symbol exists.
    /// C: dlsym/symbol table lookup; Wasm: export table lookup.
    fn resolve(&self, lib: &LibraryHandle, symbol: &str) -> Result<SymbolHandle>;

    /// Invokes. Marshal arguments according to the YaoXiang signature, execute, and marshal the return value.
    /// Must comply with the marshalling rules in RFC-026 §3 (scratch-area isolation).
    fn invoke(
        &self,
        sym: &SymbolHandle,
        args: &[RuntimeValue],
        sig: &Signature,
    ) -> Result<RuntimeValue>;
}
```

**Key**: The implementation of `invoke` must comply with RFC-026 §3—copying arguments into a scratch
area, copying the return value with `memcpy`, and restricting borrowed values to a single
invocation. A mechanism may choose its own ABI details, but **must not violate the safety
boundaries**. This is the plugin's obligation.

### 2. Mechanism Tags as Mechanism Selection

```yaoxiang
// .c → C ABI mechanism (built-in reference implementation in RFC-026)
sqlite3 = Native.c("libsqlite3")
SqliteDb.open: (f: String) -> ?SqliteDb = sqlite3("sqlite3_open")

// .wasm → Wasm mechanism (registered by the yx_wasm_ffi plugin)
wasm_mod = Native.wasm("mymodule.wasm")
process: (input: String) -> String = wasm_mod("process")

// .python → Python mechanism (registered by the yx_python_ffi plugin)
np = Native.python("numpy")
```

The `.c` / `.wasm` in `Native.c` / `Native.wasm` are **mechanism tags** that select which registered
`FfiMechanism` to use. The core includes `.c` as a reference implementation; the others are supplied
by plugins.

### 3. Mechanism Registration and Compile-Time Validation

A plugin declares the mechanism tags it provides to the mechanism registry via a `.so` at compile
time:

```text
use yx_wasm_ffi
  → 加载 libyx_wasm_ffi.so
  → 调 yx_register_mechanism()
  → 注册 FfiMechanism { tag: "wasm", ... }
  → 机制注册表新增 "wasm"

// Afterwards:
Native.wasm("mod.wasm")    // ✅ Compiles successfully; "wasm" is registered
Native.foo("x")            // ❌ Compile error: Unknown FFI mechanism 'foo'
                           //    Try: `use yx_foo_ffi`
```

The compile-time mechanism registry **stores only mechanism tags** (strings) and pointers to
corresponding `FfiMechanism` instances. When compiling `Native.xxx(...)`, the table is consulted; if
the tag does not exist, a compile error is produced.

#### 3.1 Plugin Trust Model (Added 2026-10-14)

Loading `.so` plugins at compile time means **the compilation process executes arbitrary local
code**—plugins run in the same process and with the same permissions as the compiler. This is not
unique to this RFC (proc-macros and compiler plugin systems all share this property), but an
explicit position must be established before acceptance rather than assumed:

| Layer              | Measures                                                                                                                                                                                                | Status                                                                      |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Source constraints | Mechanism plugins may only come from trusted-source installation paths managed by the package manager (RFC-014); **the compiler must not search `PATH` or load `.so` files from the current directory** | Fixed by this RFC                                                           |
| Transparency       | The path of each plugin actually loaded is printed in compiler diagnostics (visible by default with `--verbose`), and builds are reproducible                                                           | Fixed by this RFC                                                           |
| Signing            | The registry (RFC-014a) signs plugin packages, and the compiler verifies the signature before loading                                                                                                   | Deferred to joint design with RFC-014a                                      |
| ABI versioning     | The `yx_register_mechanism` entry point takes a version-negotiation parameter (the `ABI_VERSION` constant); a mismatch causes loading to be rejected and a compile error to be reported                 | Fixed by this RFC; the exact value will be determined during implementation |

**Threat characterization**: A mechanism plugin constitutes arbitrary code execution at compile
time. It has the same trust level as a Rust proc-macro and is controlled through source constraints
and a versioned control plane; no sandboxing is promised. This is consistent with the philosophy of
RFC-026 §6 (unsafe escape hatch): explicit trust, with no hidden isolation.

### 4. Static vs. Dynamic Loading

The implementation of `load_library` determines when loading occurs. Both modes preserve RFC-026's
safety boundaries:

| Mode                        | `load_library` behavior                                   | Symbol validation                            | Type                                        |
| --------------------------- | --------------------------------------------------------- | -------------------------------------------- | ------------------------------------------- |
| **Static** (default, C ABI) | Compile-time `-llib`; the library enters the symbol table | Read the symbol table at compile time        | Fully concrete                              |
| **Dynamic**                 | `dlopen`/instantiate on the first invocation at runtime   | Validate on first load; fail fast if missing | Declaration trusted; validated upon loading |

```yaoxiang
// Static: C library linked at compile time
sqlite3 = Native.c("libsqlite3")           // Compile-time -lsqlite3

// Dynamic: plugin discovered at runtime (syntax carrier TBD; see Open Question Q2)
plugin = <动态加载入口>("./plugins/foo.so")   // Runtime dlopen
```

> **⚠️ Syntax TBD (2026-10-14)**: The original document used `Native.c.dynamic(...)` here. The
> current frontend registers `Native.c` as a fully qualified dotted-name variable, and `FieldAccess`
> constructs and resolves the path from `Var("Native")` via `extract_namespace_path` (the comments
> in `typecheck/mod.rs:218-247` explicitly state that "Native itself must be a Struct and have
> fields"). `.dynamic` is a third-level path, which the current mechanism does not support.
> Candidate approaches and trade-offs are discussed in “Open Question Q2”; until a decision is made,
> `Native.c.dynamic` is not promised syntax.

Whether static or dynamic, marshalling uses the scratch-area isolation defined in RFC-026 §3. In
dynamic mode, a missing symbol produces a **clean runtime error** (fail-fast), not a crash.

### 5. Complete Information Flow

```
use yx_wasm_ffi                     ← 注册 "wasm" 机制
       │
       ▼
wasm_mod = Native.wasm("mod.wasm")
  编译期：查机制注册表 "wasm" 存在 ✅
         → 调 wasm 机制的 load_library("mod.wasm")
         → 实例化 Wasm 模块，返回库句柄
       │
       ▼
process: (input: String) -> String = wasm_mod("process")
  编译期：调 wasm 机制的 resolve(lib, "process") 验证导出存在 ✅
         → 生成 CallNative { mechanism: "wasm", lib, symbol: "process", sig }
       │
       ▼  运行期
  CallNative 执行
  → 机制的 invoke(sym, args, sig)
  → 按 sig 编组（临时区隔离）→ 执行 Wasm → 编组返回
```

### 6. Post-Bootstrap Degradation

During the Rust-hosted phase, the `FfiMechanism` trait and mechanism registry degrade into ordinary
YaoXiang structures after bootstrapping:

```yaoxiang
// After bootstrapping, the mechanism registry is a Dict
let mechanisms: Dict(String, FfiMechanism) = {}
mechanisms["c"] = c_mechanism
mechanisms["wasm"] = wasm_mechanism

// FfiMechanism is an interface in YaoXiang (RFC-011a dynamic dispatch)
// Native.c("lib") → mechanisms["c"].load_library("lib")
```

The Rust phase uses a trait object (`Box<dyn FfiMechanism>`), whereas after bootstrapping it uses a
YaoXiang interface (RFC-011a). The interface is consistent in both cases: loading, resolution,
marshalling, and invocation.

---

## Trade-offs

### Advantages

1. **Zero hard-coded ABIs**: The core recognizes only `FfiMechanism`; a new ABI means a new plugin
2. **Unified safety boundaries**: Every mechanism is required to follow the RFC-026 §3 marshalling
   rules
3. **Compile-time mechanism validation**: A missing mechanism tag produces an error at compile time
   rather than being discovered at runtime
4. **Unified static and dynamic abstraction**: Implementation details of `load_library` are hidden
   within the mechanism

### Disadvantages

1. **Plugin authoring barrier**: Implementing `FfiMechanism` requires understanding the target ABI
   and the marshalling contract
2. **Mechanism obligations rely on convention, but the convention must have teeth (added
   2026-10-14)**: Marshalling scratch-area isolation depends on plugin compliance; the core cannot
   fully statically verify arbitrary plugin implementations at compile time. Layered enforcement
   provisions:
   - **Interface obligation (mandatory)**: The `FfiMechanism` trait method signatures are the
     contract—`invoke` must marshal according to `sig`; violating the signature is an implementation
     defect, with a runtime panic as a fallback;
   - **Official plugin obligation (mandatory)**: Official plugins such as `yx_wasm_ffi` must run
     **mechanism contract tests** as part of the compiler test suite (a standard set of marshalling
     cases: cross-boundary `String`/`List`/structs, out-of-bounds writes, and dangling pointers); a
     failing contract test blocks the release;
   - **Third-party plugin obligation (convention + documentation)**: The registry records each
     plugin's self-declared compliance with the obligations, and the documentation explicitly states
     that "marshalling safety for non-official mechanisms is the responsibility of the plugin
     author". The core provides a contract-test framework for third parties to run self-tests.

---

## Open Questions (2026-10-14 Review Addendum)

**Q1: Responsibility for plugin signature verification**. This RFC mandates source constraints and
ABI versioning, while signature verification is deferred to a joint design with RFC-014a (the
registry). If RFC-014a lands after Phase 1b, mechanism plugins will rely solely on source-path
constraints during the interim—is this acceptable? (Tentative answer: acceptable, consistent with
the early proc-macro ecosystem; verification will be added once RFC-014a is finalized.)

**Q2: Syntax support for the dynamic loading entry point**. `Native.c.dynamic(...)` is unreachable
under the current `FieldAccess` resolution design (see the warning box in §4). Candidates:

| Option                                                          | Advantages                                                | Disadvantages                                                                                    |
| --------------------------------------------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| a. `Native.c_dynamic("path")` (flat tag)                        | No parser changes; carried directly by the tag table      | Pollutes the tag namespace with compound tags containing `_`                                     |
| b. `Native.dynamic("c", "path")` (parameterized)                | Orthogonal syntax; the mechanism tag remains single-level | `dynamic` becomes a reserved special name and is itself a special case                           |
| c. Standard-library function `std.ffi.dynamic_load(mech, path)` | No compiler changes; implemented entirely in std          | Bypasses compile-time mechanism validation (the tag is a runtime string), violating Constraint 1 |

(Tentative answer: b—`dynamic` is an orthogonal dimension of the loading mode rather than a new
mechanism, so the parameterized form is the most honest; the cost is that `FieldAccess` must support
single-level special-method dispatch, which is a manageable implementation effort. Phase 1b excludes
dynamic loading until a decision is made.)

**Q3: Whether to retain the hard-coded `.rs` bypass long term**. This RFC classifies it as an std
implementation detail (see Design Constraint 2). If std is eventually rewritten entirely using
YaoXiang self-hosting, whether `.rs` should be retired or converted into an ordinary mechanism is
left to the self-hosting roadmap (RFC-039).

**Q4: GC boundary for Wasm mechanisms**. How do the lifetimes of objects in Wasm linear memory and
the YaoXiang heap's Move + RAII (RFC-026 §4) interoperate—is the Wasm instance forcibly released
when `LibraryHandle` is dropped? These questions must be answered when designing the reference
plugin `yx_wasm_ffi`; this RFC does not prejudge them.

---

## Implementation Strategy

### Phase 1a: Mechanism Abstraction (v0.8)

- [ ] Define the `FfiMechanism` trait (`load_library` / `resolve` / `invoke`)
- [ ] Refactor RFC-026's C ABI implementation into `CMechanism: FfiMechanism`
- [ ] Implement a compile-time mechanism registry (tag → mechanism instance)
- [ ] Perform compile-time registry lookup and validation for `Native.xxx`

### Phase 1b: Dynamic Loading + Plugins (v0.9)

- [ ] Implement `.so` plugin loading (`yx_register_mechanism`, including ABI version negotiation)
- [ ] Implement the dynamic library loading mode (syntax pending Q2)
- [ ] Reference plugin: `yx_wasm_ffi` (Wasm mechanism; must pass mechanism contract tests)

---

## Relationship to Other RFCs

- **RFC-026** (parent): FFI Core Mechanism—`FfiMechanism` must comply with its marshalling rules and
  safety boundaries
- **RFC-011a**: Interfaces and Dynamic Dispatch—after bootstrapping, `FfiMechanism` degrades into a
  YaoXiang interface
- **RFC-014**: Package Management System—discovery and loading of `.so` plugins depend on the
  package manager
- **RFC-021** (deprecated): Library-Driven FFI Extension—this RFC moves its `ffi.load_library` API
  down into the mechanism plugin layer

---

## Design Decision Record

| Decision                 | Decision                                                           | Rationale                                                            | Date       |
| ------------------------ | ------------------------------------------------------------------ | -------------------------------------------------------------------- | ---------- |
| Mechanism abstraction    | `FfiMechanism` trait with four operations                          | The core does not hard-code ABIs and recognizes only the interface   | 2026-07-03 |
| Mechanism obligations    | Plugins must follow RFC-026 marshalling rules                      | Safety boundaries are not weakened by differences between mechanisms | 2026-07-03 |
| Mechanism tag validation | Compile-time registry lookup                                       | Unregistered mechanisms produce compile-time errors                  | 2026-07-03 |
| Static/dynamic           | Determined by the `load_library` implementation                    | Timing is a mechanism detail; safety boundaries remain unchanged     | 2026-07-03 |
| Bootstrap degradation    | trait → YaoXiang interface (RFC-011a)                              | Avoid over-abstracting the host language                             | 2026-07-03 |
| Plugin trust model       | Source constraints + ABI versioning; no sandboxing                 | Same trust level as proc-macros; made explicit                       | 2026-10-14 |
| `.rs` status             | std implementation detail; bypasses the registry                   | Aligns with the statement “everything except `.c` is a plugin”       | 2026-10-14 |
| `.dynamic` syntax        | Returned to Open Question Q2; the original example is not promised | The current `FieldAccess` design does not support three-level paths  | 2026-10-14 |

---

## Lifecycle and Final Destination

| Status           | Location                    | Description               |
| ---------------- | --------------------------- | ------------------------- |
| **Under Review** | `docs/design/rfc/review/`   | Open community discussion |
| **Accepted**     | `docs/design/rfc/accepted/` | Formal design document    |

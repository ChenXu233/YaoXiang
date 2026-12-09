---
title: 'RFC-018: LLVM AOT Compiler Design'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-02-15'
updated: '2026-11-17'
issue: '#14'
tracking_issue: 'https://github.com/ChenXu233/YaoXiang/issues/134'
---

# RFC-018: LLVM AOT Compiler Design

> **Implementation status**: The AOT-0/AOT-1 prototypes are located in `src/backends/llvm/`, are
> explicitly enabled through the Cargo feature `llvm`, and are pinned to Inkwell 0.11.0 and LLVM
> 18.1. Currently, only the Linux x86-64 single-file, straight-line scalar subset is supported,
> including direct calls, module initialization, checked integer arithmetic, and minimal native
> diagnostics. General control flow, multiple files, runtime values/closures/resources, external
> FFI, spawn, debug formatting, and target-platform release acceptance remain incomplete. Bare
> `build` continues to generate `.42` by default; `--emit exe` selects the prototype's native path,
> while `--emit bytecode` explicitly selects bytecode.
>
> **References**:
>
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
> - [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](008-runtime-concurrency-model.md)
> - [RFC-009: Ownership Model Design](009-ownership-model.md)
> - [RFC-026: Core FFI Mechanism](026-ffi-core-mechanism.md)
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)

> **Deprecations**:
>
> - Old “bottom-up automatic DAG analysis” model — superseded by RFC-024's spawn-block
>   direct-subexpression model
> - `@IO`/`@Pure` implicit side-effect inference — superseded by RFC-024's resource-type mechanism
> - `Arc(T)` type mapping — superseded by the `ref` keyword in RFC-009 v9

## Summary

This document specifies the LLVM AOT (Ahead-of-Time) compiler for the YaoXiang language. The LLVM
backend and the VM backend (interpreter) share the same compilation frontend, forming the
dual-backend architecture defined by [RFC-008](008-runtime-concurrency-model.md): the VM is used for
development and debugging, while LLVM is used for production releases.

**Core responsibilities**:

```
源码 → 前端（共享）→ IR → LLVM Codegen → .o → 链接调度器静态库 → exe
```

The compiler translates YaoXiang source code into native machine code, where:

| Language Feature       | Compilation Strategy                                                                                           |
| ---------------------- | -------------------------------------------------------------------------------------------------------------- |
| Ordinary code          | Sequential machine code with zero scheduling overhead                                                          |
| `spawn { }` blocks     | Direct subexpressions → task dispatch + synchronous waiting (aligned with [RFC-024](024-concurrency-model.md)) |
| `native("symbol")`     | LLVM `declare external` + argument marshalling (aligned with [RFC-026](026-ffi-core-mechanism.md))             |
| `.drop` destructors    | RAII cleanup insertion (aligned with [RFC-009](009-ownership-model.md))                                        |
| `&T` / `&mut T` tokens | Zero-sized types that disappear after compilation                                                              |
| Shared `ref T`         | `{ refcount_ptr, data_ptr }` fat pointer; the compiler automatically selects Rc/Arc                            |

**Relationship to RFC-024**: RFC-024 defines the **user-facing semantics** of spawn blocks (creating
tasks from direct subexpressions and synchronously blocking while waiting). This document defines
**how those semantics are compiled into machine code**.

**Relationship to RFC-026**: RFC-026 defines the **user-facing syntax** for FFI (`native()`, `[0]`
method bindings, and `.drop`). This document defines **how FFI calls generate LLVM IR**.

---

## Motivation

### Why Is an LLVM AOT Compiler Needed?

YaoXiang currently has only an interpreter as its execution backend:

| Problem                 | Impact                                                            |
| ----------------------- | ----------------------------------------------------------------- |
| Performance bottleneck  | Interpreted execution is 10–100× slower than machine code         |
| Deployment complexity   | The interpreter and runtime must be shipped alongside it          |
| Production environments | The interpreter is unsuitable for performance-sensitive workloads |

### LLVM in the Dual-Backend Model

[RFC-008](008-runtime-concurrency-model.md) §6 defines the dual-backend architecture:

```
                    ┌─────────────────────┐
                    │   编译前端（统一）     │
                    │   Lexer → Parser     │
                    │   → TypeCheck        │
                    │   → spawn 分析       │
                    │   → 逃逸分析          │
                    └──────────┬──────────┘
                               │
                  ┌────────────┴────────────┐
                  ▼                         ▼
      ┌───────────────────┐     ┌───────────────────┐
      │   VM 后端（开发）   │     │  LLVM 后端（生产）  │
      │   IR → 解释执行    │     │  IR → 原生代码      │
      │   步进调试         │     │  链接调度器静态库   │
      │   快速迭代         │     │  输出 .exe         │
      └───────────────────┘     └───────────────────┘
```

The two backends have **exactly identical behavior**; they differ only in how execution is
performed. They use the same source code, the same type checking, and the same spawn-analysis
results.

---

## Proposal

### 1. Compiler Architecture

The LLVM backend is located at the final stage of the compilation pipeline. It receives IR from the
frontend and generates native code:

```
src/
├── frontend/                          # 编译前端（所有后端共享）
│   ├── core/
│   │   ├── spawn/                     # spawn 模块（VM 和 LLVM 后端共享的并发分析）
│   │   │   ├── mod.rs                 # spawn 模块入口
│   │   │   ├── placement.rs           # spawn 出现位置合法性检查
│   │   │   └── analysis.rs            # [! 规划中] 任务识别、依赖分析、资源冲突检测
│   │   └── typecheck/
│   │       └── ...
│
├── middle/
│   ├── core/
│   │   ├── ir.rs                      # IR 定义（VM 和 LLVM 共用）
│   │   └── ir_gen.rs                  # IR 生成
│   └── passes/
│       ├── codegen/
│       │   ├── mod.rs                 # 编排层（当前输出 BytecodeFile）
│       │   ├── translator.rs          # IR → 字节码翻译（VM 后端用）
│       │   ├── emitter.rs             # 字节码发射 + 跳转回填（VM 后端用）
│       │   ├── buffer.rs              # 常量池 + 字节码缓冲区（VM 后端用）
│       │   ├── bytecode.rs            # 字节码格式定义 + 序列化（VM 后端用）
│       │   ├── flow.rs                # 寄存器分配 + 标签生成 + 符号表（VM 后端用）
│       │   └── operand.rs             # 操作数解析（VM 后端用）
│       ├── lifetime/                  # 生命周期/令牌活性分析
│       └── mono/                      # 单态化
│
├── backends/
│   ├── common/                        # 共享值/堆/操作码
│   ├── interpreter/                   # 树遍历解释器（VM 后端）
│   ├── llvm/                          # [! 规划中] LLVM 后端代码生成（见下方文件列表）
│   │   ├── mod.rs                     # [! 规划中] LLVM 后端入口
│   │   ├── context.rs                 # [! 规划中] LLVM 上下文管理
│   │   ├── types.rs                   # [! 规划中] 类型映射（YaoXiang → LLVM IR）
│   │   ├── values.rs                  # [! 规划中] 值映射
│   │   ├── func.rs                    # [! 规划中] 函数翻译
│   │   ├── spawn.rs                   # [! 规划中] spawn 块展开
│   │   ├── ffi.rs                     # [! 规划中] FFI 调用代码生成
│   │   └── drop.rs                    # [! 规划中] 析构函数插入
│   └── runtime/                       # 编译型运行时（静态库链接进 exe）
│       ├── engine.rs                  # 任务调度引擎
│       ├── facade.rs                  # 对外接口
│       └── task.rs                    # 任务表示
│
└── util/
    └── diagnostic/                    # 错误诊断（共享）
```

### 2. Compilation Flow

```
Phase 1: 前端（与 VM 后端共享）
  - 解析、类型检查、spawn 块分析、逃逸分析
  - 输出：类型标注的 IR

Phase 2: LLVM IR 生成
  - 类型映射、函数声明、指令翻译
  - 输出：LLVM Module

Phase 3: LLVM 优化
  - 标准 LLVM 优化 pipeline（O0/O1/O2/O3）
  - 内联、常量折叠、死代码消除

Phase 4: 目标代码生成
  - LLVM TargetMachine → .o 文件
  - 平台：Linux (ELF)、macOS (Mach-O)、Windows (COFF)

Phase 5: 链接
  - 链接运行时静态库（调度器、分配器）
  - 输出：可执行文件
```

### 3. Type Mapping

#### 3.1 YaoXiang → LLVM IR Type Mapping

| YaoXiang Type    | LLVM IR Type                  | Description                                                        |
| ---------------- | ----------------------------- | ------------------------------------------------------------------ |
| `Int`            | `i64`                         | Default 64-bit signed integer                                      |
| `Int32`          | `i32`                         | Explicit 32-bit integer, primarily for FFI                         |
| `Float`          | `f64`                         | Default 64-bit floating-point number                               |
| `Float32`        | `f32`                         | Explicit 32-bit floating-point number, primarily for FFI           |
| `Bool`           | `i1`                          | Boolean value                                                      |
| `Char`           | `i32`                         | Unicode code point                                                 |
| `String`         | `{ i8*, i64 }`                | Pointer + byte length                                              |
| `Void`           | `{}`                          | Zero-sized empty type                                              |
| `&T`             | —                             | Zero-sized token; disappears after compilation and generates no IR |
| `&mut T`         | —                             | Zero-sized token; disappears after compilation and generates no IR |
| `ref T`          | `{ i64*, T* }`                | Fat pointer: reference-count pointer + data pointer                |
| `*T`             | `T*`                          | Raw pointer                                                        |
| `[T; N]`         | `[N x T]`                     | Fixed-length array                                                 |
| `List(T)`        | `{ T*, i64, i64 }`            | Data pointer + length + capacity                                   |
| Struct           | Corresponding LLVM struct     | Fields are laid out in definition order                            |
| Tagged enum      | `{ i64, [max_payload_size] }` | Tag + union of the maximum payload size                            |
| `?T`             | `{ i1, T }`                   | Has-value flag + data (general representation)                     |
| Opaque FFI type  | `{ i8* }`                     | Wraps a C pointer                                                  |
| Function pointer | `T (...)*`                    | Function pointer type                                              |

> **Zero runtime overhead for `&T` / `&mut T`**: [RFC-009](009-ownership-model.md) §2.7 defines that
> the compiler internally assigns tokens a brand identity (a compile-time-unique integer). After
> monomorphization and inlining, the brand disappears entirely—no trace of the token remains in the
> generated machine code.

#### 3.2 FFI Parameter Type Mapping

Aligned with [RFC-026](026-ffi-core-mechanism.md) §2.2, with an additional LLVM IR column:

| C Type               | YaoXiang Type     | LLVM IR        | Description                                 |
| -------------------- | ----------------- | -------------- | ------------------------------------------- |
| `int`                | `Int32`           | `i32`          |                                             |
| `long`               | `Int64`           | `i64`          |                                             |
| `float`              | `Float32`         | `f32`          |                                             |
| `double`             | `Float64`         | `f64`          |                                             |
| `char`               | `Char`            | `i32`          | C char → YaoXiang Char (Unicode-compatible) |
| `char*`              | `String`          | `{ i8*, i64 }` | Marshalling: C string → YaoXiang String     |
| `bool`               | `Bool`            | `i1`           |                                             |
| `size_t`             | `Uint`            | `i64`          |                                             |
| `void*`              | `*Void`           | `i8*`          |                                             |
| `struct T*`          | `T` (transparent) | `T*`           | Pass the pointer                            |
| `typedef struct T T` | `T` (opaque)      | `{ i8* }`      | Wrap the C pointer                          |

### 4. IR Normalization and Instruction Translation

#### 4.0 IR Normalization (Stack → Registers)

The current IR (`src/middle/core/ir.rs`) contains stack-operation instructions
(`Push`/`Pop`/`Dup`/`Swap`), designed for the bytecode VM. LLVM IR uses SSA form and does not accept
stack operations.

**Processing strategy**: On the LLVM path, a lightweight normalization pass runs before instruction
translation:

| Stack Instruction | Normalization Strategy                                 |
| ----------------- | ------------------------------------------------------ |
| `Push(r)`         | Record `stack.push(r)`; generate no IR                 |
| `Pop(r)`          | `r = stack.pop()`; generate `load` from the stack slot |
| `Dup`             | `stack.push(stack.top())`; generate no IR              |
| `Swap`            | Swap the top two stack elements; generate no IR        |

After normalization, all operands are register or local-variable references, and all stack
operations are eliminated. This pass runs as the first step of `translator.rs`.

> **Why not eliminate stack instructions at the IR level?** The VM backend requires stack semantics.
> Normalizing at the LLVM translation entry point preserves a shared IR for both backends—each
> backend consumes the same IR according to its own requirements.
>
> **Prerequisite**: The IR-generation stage guarantees stack balance—all control-flow paths reaching
> the same program point have the same stack depth (the VM bytecode backend depends on the same
> prerequisite; otherwise, bytecode execution would fail). The normalization pass does not check
> this prerequisite; violations result in undefined behavior in the LLVM backend.

#### 4.1 Instruction Translation Table

The following table lists the LLVM IR translation strategy for every variant of the `Instruction`
enum. Instruction names exactly match those in `src/middle/core/ir.rs`.

**Arithmetic instructions**:

| IR Instruction          | LLVM IR                                          | Description                                                 |
| ----------------------- | ------------------------------------------------ | ----------------------------------------------------------- |
| `Add { dst, lhs, rhs }` | `add` (integer) / `fadd` (floating point)        | Select integer or floating-point addition based on the type |
| `Sub { dst, lhs, rhs }` | `sub` / `fsub`                                   |                                                             |
| `Mul { dst, lhs, rhs }` | `mul` / `fmul`                                   |                                                             |
| `Div { dst, lhs, rhs }` | `sdiv` / `udiv` / `fdiv`                         | Signed, unsigned, or floating-point division                |
| `Mod { dst, lhs, rhs }` | `srem` / `urem`                                  | Signed or unsigned remainder                                |
| `Neg { dst, src }`      | `sub 0, src` (integer) / `fneg` (floating point) |                                                             |

> **Advance notice for revising the `Mod` row (note dated 2026-09-22, accompanying RFC-011b)**:
> `srem` / `urem` produce a **truncated remainder** (whose sign follows the dividend), so the term
> “modulo” in this row's Description column is a terminology mix-up.
> [RFC-011b](011b-operator-overloading.md) confirms that the established semantics of `%` are
> **mathematical modulo** (the result's sign follows the divisor; the language reference's
> operator-precedence table places “multiplication, division, and modulo” in the same precedence
> group). Once this semantics is implemented, this mapping must be changed to `srem` plus a
> sign-correction sequence (or a `sdiv` + `mul` + `sub` composition). The implementation side (the
> interpreter's `checked_rem`, constant folding, and bytecode `I64_REM`) must be updated
> accordingly.

**Bitwise instructions**:

| IR Instruction          | LLVM IR | Description            |
| ----------------------- | ------- | ---------------------- |
| `And { dst, lhs, rhs }` | `and`   |                        |
| `Or { dst, lhs, rhs }`  | `or`    |                        |
| `Xor { dst, lhs, rhs }` | `xor`   |                        |
| `Shl { dst, lhs, rhs }` | `shl`   | Left shift             |
| `Shr { dst, lhs, rhs }` | `lshr`  | Logical shift right    |
| `Sar { dst, lhs, rhs }` | `ashr`  | Arithmetic shift right |

**Comparison instructions**:

| IR Instruction         | LLVM IR                 | Description |
| ---------------------- | ----------------------- | ----------- |
| `Eq { dst, lhs, rhs }` | `icmp eq` / `fcmp oeq`  |             |
| `Ne { dst, lhs, rhs }` | `icmp ne` / `fcmp one`  |             |
| `Lt { dst, lhs, rhs }` | `icmp slt` / `fcmp olt` |             |
| `Le { dst, lhs, rhs }` | `icmp sle` / `fcmp ole` |             |
| `Gt { dst, lhs, rhs }` | `icmp sgt` / `fcmp ogt` |             |
| `Ge { dst, lhs, rhs }` | `icmp sge` / `fcmp oge` |             |

**Control-flow instructions**:

| IR Instruction          | LLVM IR                                     | Description          |
| ----------------------- | ------------------------------------------- | -------------------- |
| `Jmp(label)`            | `br label %L`                               | Unconditional jump   |
| `JmpIf(cond, label)`    | `br i1 %cond, label %L, label %fallthrough` | Conditional jump     |
| `JmpIfNot(cond, label)` | `br i1 %cond, label %fallthrough, label %L` | Conditional non-jump |
| `Ret(Some(v))`          | `ret T %v`                                  | Return a value       |
| `Ret(None)`             | `ret void`                                  | Return no value      |

**Call instructions**:

| IR Instruction                             | LLVM IR                                | Description                                       |
| ------------------------------------------ | -------------------------------------- | ------------------------------------------------- |
| `Call { dst, func, args }`                 | `%r = call T @func(...)`               | Static call                                       |
| `CallVirt { dst, obj, method_name, args }` | vtable GEP + `call` (function pointer) | Virtual method call, looked up through the vtable |
| `CallDyn { dst, func, args }`              | `%r = call T %func(...)`               | Dynamic call (closure/function pointer)           |
| `TailCall { func, args }`                  | `musttail call` / `tail call`          | Tail-call optimization                            |

**Memory instructions**:

| IR Instruction                        | LLVM IR                                                        | Description                                                                             |
| ------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| `Move { dst, src }`                   | —                                                              | Becomes a register copy after normalization; SSA construction can eliminate most copies |
| `Load { dst, src }`                   | `%v = load T, T* %src`                                         |                                                                                         |
| `Store { dst, src }`                  | `store T %src, T* %dst`                                        |                                                                                         |
| `Alloc { dst, size }`                 | `%p = alloca T` (stack) / `call @malloc` (escapes to heap)     | Escape analysis determines the allocation location                                      |
| `Free(ptr)`                           | `call @free(%ptr)` (heap) / — (stack, automatically reclaimed) |                                                                                         |
| `AllocArray { dst, size, elem_size }` | `%p = alloca [N x T]` (stack) / `call @malloc` (heap)          |                                                                                         |

**Struct/array access instructions**:

| IR Instruction                            | LLVM IR                                                | Description                             |
| ----------------------------------------- | ------------------------------------------------------ | --------------------------------------- |
| `LoadField { dst, src, field }`           | `%ptr = getelementptr T, T* %src, 0, field` + `load`   |                                         |
| `StoreField { dst, field, src }`          | `%ptr = getelementptr T, T* %dst, 0, field` + `store`  |                                         |
| `LoadIndex { dst, src, index }`           | `%ptr = getelementptr T, T* %src, 0, %index` + `load`  |                                         |
| `StoreIndex { dst, index, src }`          | `%ptr = getelementptr T, T* %dst, 0, %index` + `store` |                                         |
| `CreateStruct { dst, type_name, fields }` | `insertvalue` chain                                    | Construct an LLVM struct in field order |

**Type-conversion instructions**:

| IR Instruction                   | LLVM IR                                                                                                     | Description                                                                  |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `Cast { dst, src, target_type }` | `bitcast` / `trunc` / `zext` / `sext` / `fptrunc` / `fpext` / `sitofp` / `fptosi` / `inttoptr` / `ptrtoint` | Select the appropriate cast instruction based on the source and target types |
| `TypeTest(val, type)`            | —                                                                                                           | Compile-time type test; generates an `icmp eq` type-tag comparison           |

**Ownership and borrowing instructions**:

| IR Instruction                 | LLVM IR                                              | Description                                                                         |
| ------------------------------ | ---------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `Borrow { dst, src, mutable }` | —                                                    | **Zero-sized token that disappears completely after compilation**, generating no IR |
| `Release(val)`                 | —                                                    | **Zero-sized token that disappears completely**                                     |
| `Move { dst, src }`            | —                                                    | Ownership transfer; becomes a register copy after normalization                     |
| `Drop(val)`                    | `call void @T.drop(T* %val)`                         | Invokes the type's destructor function (see §7)                                     |
| `ShareRef { dst, src }`        | `call %T* @Arc_new(%src)` / `call %T* @Rc_new(%src)` | The compiler automatically selects Arc or Rc based on cross-thread use              |
| `ArcNew { dst, src }`          | `call %T* @Arc_new(%src)`                            | Atomic reference count = 1                                                          |
| `ArcClone { dst, src }`        | `call %T* @Arc_clone(%src)`                          | Atomically increments the reference count                                           |
| `ArcDrop(val)`                 | `call void @Arc_drop(%val)`                          | Atomically decrements the count and conditionally releases                          |

**Concurrency instructions**:

| IR Instruction                     | LLVM IR                                 | Description                                                                              |
| ---------------------------------- | --------------------------------------- | ---------------------------------------------------------------------------------------- |
| `Spawn { closures, plan, result }` | Expanded into a scheduler call sequence | See §5; runtime `task_spawn` + `task_wait_all`                                           |
| `Yield`                            | —                                       | Spawn blocks synchronously wait on the AOT path and therefore do not need yield; ignored |

**unsafe blocks and raw-pointer instructions**:

| IR Instruction            | LLVM IR                                                       | Description                              |
| ------------------------- | ------------------------------------------------------------- | ---------------------------------------- |
| `UnsafeBlockStart`        | —                                                             | **Compile-time marker; generates no IR** |
| `UnsafeBlockEnd`          | —                                                             | **Compile-time marker; generates no IR** |
| `PtrFromRef { dst, src }` | `%p = ptrtoint T* %src to i64` (or copy the pointer directly) |                                          |
| `PtrDeref { dst, src }`   | `%v = load T, T* %src`                                        |                                          |
| `PtrStore { dst, src }`   | `store T %src, T* %dst`                                       |                                          |
| `PtrLoad { dst, src }`    | `%v = load T, T* %src`                                        |                                          |

**String instructions**:

| IR Instruction                      | LLVM IR                                     | Description                                        |
| ----------------------------------- | ------------------------------------------- | -------------------------------------------------- |
| `StringLength { dst, src }`         | `%len = extractvalue { i8*, i64 } %src, 1`  | String is `{ ptr, len }`; the length is in field 1 |
| `StringConcat { dst, lhs, rhs }`    | `call String @yx_string_concat(%lhs, %rhs)` | Runtime helper function                            |
| `StringGetChar { dst, src, index }` | `getelementptr` + `load i32`                | Includes bounds checking                           |
| `StringFromInt { dst, src }`        | `call String @yx_string_from_int(%src)`     | Runtime helper function                            |
| `StringFromFloat { dst, src }`      | `call String @yx_string_from_f64(%src)`     | Runtime helper function                            |

**Closure instructions**:

| IR Instruction                           | LLVM IR                                                                                               | Description                                  |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| `MakeClosure { dst, func: String, env }` | Allocate a closure struct + fill in the function pointer (looked up by function name) and environment | `{ fn_ptr, env_fields... }`                  |
| `LoadUpvalue { dst, upvalue_idx }`       | `%v = extractvalue %env, upvalue_idx`                                                                 | Read an upvalue from the closure environment |
| `StoreUpvalue { src, upvalue_idx }`      | `%env = insertvalue %env, %src, upvalue_idx`                                                          | Write to the closure environment             |
| `CloseUpvalue(val)`                      | Copy a stack upvalue to the heap                                                                      |                                              |

**Other instructions**:

| IR Instruction                  | LLVM IR                                       | Description                        |
| ------------------------------- | --------------------------------------------- | ---------------------------------- |
| `HeapAlloc { dst, type_id }`    | `call i8* @malloc(i64 size)` + type-tag write | Heap allocation + type information |
| `NewDict { dst, keys, values }` | `call Dict @yx_dict_new(%keys, %values)`      | Runtime helper function            |

> **Note**: `Push`/`Pop`/`Dup`/`Swap` have already been eliminated during the normalization phase in
> §4.0 and do not appear in the translation table. `Borrow`/`Release` are zero-sized compile-time
> tokens and generate no machine code.

### 5. spawn Block Code Generation

Aligned with [RFC-024](024-concurrency-model.md), compilation of spawn blocks consists of the
following steps.

#### 5.1 Semantic Recap

```yaoxiang
(r1, r2) = spawn {
    t1 = fetch("url1"),   // Direct subexpression → task 1
    t2 = fetch("url2"),   // Direct subexpression → task 2
    return (t1, t2)       // Synchronously wait and assemble the result
}
```

**Rules** (RFC-024 §2.1):

- The **direct subexpressions** of a spawn block (top-level comma-separated statements) create
  parallel tasks
- Expressions nested inside `{}` are not direct subexpressions and do not become independent tasks
- The entire spawn block blocks synchronously, waits for all tasks to finish, and then returns

#### 5.2 Compilation Steps

```
Step 1: 识别直接子表达式
  遍历 spawn 块体，收集顶层语句

Step 2: 依赖分析
  对每个直接子表达式，分析它引用了哪些由前面任务产生的变量
  无依赖 → 可立即并行调度
  有依赖 → 排队等待依赖任务完成

Step 3: 资源冲突检测（RFC-024 §2.5）
  检查同一资源类型实例是否被多个任务使用
  同实例冲突 → 标记串行执行顺序

Step 4: 生成任务函数
  每个直接子表达式生成一个独立的 LLVM 函数（闭包）

Step 5: 生成调度代码
  调用运行时 scheduler 的 task_spawn / task_wait

Step 6: 结果组装
  收集所有任务输出，拼装 return 元组
```

#### 5.3 LLVM IR Generation Pattern

```llvm
; spawn block entry
%task_count = 2
%tasks = alloca [2 x %TaskHandle]

; Create task 1: fetch("url1")
%task1_fn = @spawn_closure_1
call @runtime_task_spawn(%tasks[0], %task1_fn, ...)

; Create task 2: fetch("url2")
%task2_fn = @spawn_closure_2
call @runtime_task_spawn(%tasks[1], %task2_fn, ...)

; Synchronously wait for all tasks
call @runtime_task_wait_all(%tasks, %task_count)

; Assemble the return value
%r1 = call @runtime_task_result(%tasks[0])
%r2 = call @runtime_task_result(%tasks[1])
ret { %r1, %r2 }
```

#### 5.4 Dependent Tasks

```yaoxiang
result = spawn {
    data = fetch("url"),       // Task 1: no dependencies
    processed = parse(data),   // Task 2: depends on data produced by task 1
    return processed
}
```

The compiler detects that `parse(data)` references `data` produced by task 1 and marks the
dependency while generating scheduling code:

```llvm
; Task 2 is created with a dependency on task 1
call @runtime_task_spawn_with_dep(%tasks[1], %task2_fn, %tasks[0])
;                                                              ↑
;                                                 Dependency task 0 (fetch) completed
```

#### 5.5 Automatic Serialization for Resource Types

The resource types defined by [RFC-024 §2.5](024-concurrency-model.md) (`FilePath`, `HttpUrl`,
`DBUrl`, `Console`, and user-defined resource types) are automatically serialized within spawn
blocks:

```yaoxiang
(a, b) = spawn {
    r1 = db.exec("SELECT ..."),   // Uses SqliteDb (resource type)
    r2 = db.exec("INSERT ...")    // Same instance → automatically serialized
}
```

The compiler detects that the same resource instance is used by two tasks and generates a
serialization dependency:

```llvm
; Task 2 depends on task 1 (the same resource is automatically serialized)
call @runtime_task_spawn_with_dep(%tasks[1], %task2_fn, %tasks[0])
```

#### 5.6 spawn for Data Parallelism

```yaoxiang
results = spawn for item in items {
    process(item)
}
```

The compiler expands this into N independent tasks (N = the length of items), subject to the maximum
concurrency limit.

### 6. FFI Code Generation

> ⚠️ **Dependency note**: The **architecture** for FFI code generation defined in this section
> (`native("x")` → `declare external @x` → marshalling wrapper function → call) is stable and does
> not change with revisions to the RFC-026 syntax. The detailed argument-marshalling rules table
> (§6.2) and opaque-type layout (§6.3) refer to RFC-026's definitions—if RFC-026's `native()` syntax
> or marshalling rules change, only the corresponding mapping tables in this document need to be
> updated; the architecture layer is unaffected. Current status of RFC-026: **Under review**, in the
> same `review/` directory as this document.
>
> **Acceptance prerequisite**: Before this RFC is accepted, the portions of RFC-026 related to §6 of
> this document (`native()` declaration syntax, argument-marshalling rules, the `{ i8* }`
> opaque-type layout, and the `.drop` binding convention) should first be frozen or accepted
> alongside 026. Otherwise, the mapping tables in §6.2/§6.3/§7 may become obsolete before
> implementation begins.

Aligned with [RFC-026](026-ffi-core-mechanism.md), this section defines the LLVM IR generation
strategy for FFI calls.

#### 6.1 native() Function Declarations

```yaoxiang
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
```

Compiled to LLVM IR:

```llvm
; Declare the external C function
declare i8* @sqlite3_open(i8*)

; YaoXiang wrapper function (handles marshalling)
define { i8* } @__yx_sqlite3_open({ i8*, i64 } %filename) {
    ; marshalling: YaoXiang String → C string
    %c_str = extractvalue { i8*, i64 } %filename, 0
    ; Call the C function
    %raw = call i8* @sqlite3_open(i8* %c_str)
    ; unmarshalling: C pointer → opaque type
    %result = insertvalue { i8* } undef, i8* %raw, 0
    ret { i8* } %result
}
```

**Key points**:

- `native("sqlite3_open")` → `declare external @sqlite3_open`
- The compiler automatically generates a marshalling wrapper function
- The wrapper function's signature uses YaoXiang types and converts internally to C types

#### 6.2 Parameter Marshalling

| Direction                                       | Conversion                                  |
| ----------------------------------------------- | ------------------------------------------- |
| YaoXiang `String` → C `char*`                   | Extract and pass the `.ptr` field           |
| YaoXiang `Int32` → C `int`                      | Pass directly (`i32`)                       |
| YaoXiang `*Void` → C `void*`                    | Pass directly (`i8*`)                       |
| YaoXiang `T` (transparent type) → C `struct T*` | Pass its address                            |
| YaoXiang `T` (opaque type) → C `struct T*`      | Extract and pass the pointer from `{ i8* }` |

#### 6.3 LLVM Layout for Opaque Types

The opaque type defined by [RFC-026](026-ffi-core-mechanism.md) §4.1:

```yaoxiang
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void
    }
    return SqliteDb
}
```

LLVM layout: `{ i8* }` — a struct containing a C pointer.

**Layout optimization**: When an opaque type has only one `handle: *Void` field, it can be optimized
to use `i8*` directly, omitting the outer struct. The optimized ABI exactly matches a C pointer and
has zero marshalling overhead. The compiler enables this optimization by default, with no
user-visible impact.

#### 6.4 LLVM Representation of Nullable `?T` Return Values

The FFI nullable return value defined by [RFC-026](026-ffi-core-mechanism.md) §7.6:

```yaoxiang
sqlite3_open: (filename: String) -> ?SqliteDb = native("sqlite3_open")
```

General LLVM representation: `{ i1, { i8* } }` — a has-value flag plus data.

**Optimization for FFI null pointers**: If `T` in `?T` is an opaque type (internally a pointer), the
compiler uses a **null pointer = None** optimization:

```llvm
; Optimized LLVM representation: directly use a nullable pointer
define i8* @__yx_sqlite3_open(...) {
    %raw = call i8* @sqlite3_open(...)
    ; null → None, non-null → Some (wrapped as an opaque type)
    ret i8* %raw
}
```

The caller:

```llvm
%raw = call i8* @__yx_sqlite3_open(...)
%is_null = icmp eq i8* %raw, null
br i1 %is_null, label %none_branch, label %some_branch
```

This optimization makes FFI calls involving `?SqliteDb` **zero-overhead**—exactly equivalent to a
null check in C.

#### 6.5 yx-bindgen Integration

The automatically generated binding file from [yx-bindgen](026-ffi-core-mechanism.md) §6 is
processed as ordinary YaoXiang source code at compile time. The compiler does not need to know that
the code came from bindgen—`native()` declarations and `unsafe {}` type definitions are handled in
exactly the same way.

### 7. Destructor Code Generation

Aligned with the RAII semantics of [RFC-009](009-ownership-model.md) and the `.drop` convention of
[RFC-026](026-ffi-core-mechanism.md) §7.

#### 7.1 `.drop` Binding Recognition

```yaoxiang
SqliteDb.drop = sqlite3_close[0]
```

The compiler recognizes the `.drop` binding and marks the destructor function pointer in the type
metadata.

#### 7.2 Cleanup Insertion at Scope Exit

```
用户代码：
{
    db = SqliteDb.open("test.db")
    stmt = db.prepare("SELECT ...")
    stmt.step()
    // ← Scope ends
}

编译器插入的 cleanup（逆序）：
    call @sqlite3_finalize(%stmt)    // stmt.drop()
    call @sqlite3_close(%db)          // db.drop()
```

**Insertion locations**:

- Normal scope exit (`}`)
- Early return (before `return`)
- `?` error-propagation path (before `?`)
- Spawn-block exit (destruction of task-local variables)

#### 7.3 Move and Destruction

```yaoxiang
db = SqliteDb.open("test.db")
db2 = db                // Move: ownership transfers to db2
// db is now invalid; no drop is inserted for db here
// ← Scope ends: insert drop only for db2
```

The compiler tracks Move semantics ([RFC-009](009-ownership-model.md) §1) and inserts destructor
calls only at a variable's final holder.

#### 7.4 Destructor Failure Handling

```llvm
; debug mode: check the destructor's return value
%ret = call i32 @sqlite3_close(i8* %handle)
%ok = icmp eq i32 %ret, 0
br i1 %ok, label %done, label %panic
panic:
  call @__yx_panic("destructor failed")
  unreachable
done:
  ret void

; release mode: ignore the return value
call i32 @sqlite3_close(i8* %handle)
ret void
```

### 8. Compilation Artifact Structure

A compilation artifact contains the following components (the exact struct definitions will be
determined during implementation):

- **Machine code**: The LLVM-compiled target file (`.o`), containing all translated functions
- **spawn metadata**: The task function pointers, dependency relationships, and resource-conflict
  serialization pairs for each spawn block
- **FFI symbol table**: References to external C symbols (symbol name + whether it is a weak
  reference)
- **Entry-point table**: The list of entry functions in the executable
- **Type information**: Reflection metadata stored in the `.reflect` section and mmaped by the
  runtime on demand

### 9. Runtime Library

Aligned with [RFC-008 §6.2](008-runtime-concurrency-model.md), the runtime is linked into the final
executable as a **static library**.

```
最终 exe 内部结构：

┌────────────────────────────────────────────┐
│  用户代码（原生机器码）                       │
│  ├── 普通函数（顺序执行）                    │
│  ├── spawn 块展开（任务函数 + 调度调用）     │
│  ├── FFI marshalling 包装函数               │
│  └── RAII 析构代码                          │
├────────────────────────────────────────────┤
│  运行时静态库（约 500KB-1MB，取决于平台和功能选择）  │
│  ├── 线程池（num_workers）                  │
│  ├── 事件循环（libuv / io_uring）           │
│  ├── 工作窃取队列（仅 Full Runtime）         │
│  ├── 内存分配器（jemalloc / mimalloc）      │
│  └── 反射元数据（.reflect 段，按需 mmap）    │
│                                              │
│  没有：                                      │
│  ❌ 字节码解释器                             │
│  ❌ JIT 编译器                               │
│  ❌ GC                                      │
│  ❌ 虚拟机                                    │
└────────────────────────────────────────────┘
```

**Key design**: Spawn-block task identification and dependency analysis are completed at compile
time. At runtime, the system only performs “create task → dispatch to the thread pool → wait for
completion”—the data structures are fixed, and the behavior is predictable.

> **Difference from RFC-008's size estimate**: RFC-008 §4 estimates the scheduler at approximately
> 200–500KB and includes only the core task-scheduling logic. This document's 500KB–1MB estimate
> additionally includes the memory allocator (jemalloc/mimalloc), event loop (libuv/io_uring), and
> reflection-metadata section. The actual size depends on the platform and feature selection, and
> the implementation phase will provide precise figures.

**Relationship between the three runtime layers and LLVM** (aligned with RFC-008 §1):

| Runtime      | LLVM AOT Behavior                                                                                                       |
| ------------ | ----------------------------------------------------------------------------------------------------------------------- |
| **Embedded** | No spawn support; directly generates sequential machine code                                                            |
| **Standard** | Supports spawn blocks; DAG within a spawn block + single-threaded scheduling (`num_workers=1`)                          |
| **Full**     | Supports spawn blocks; DAG within a spawn block + multithreaded scheduling (`num_workers>1`), with WorkStealing support |

---

## Detailed Design

### Module Directory Structure

Aligned with the directory layout in [RFC-008](008-runtime-concurrency-model.md) §6. The
`[! Planned]` marker indicates that the file or directory has not yet been created and will be
introduced during this RFC's implementation phase.

```
src/
├── frontend/                          # Compilation frontend (shared by all backends)
│   ├── core/
│   │   ├── spawn/                     # spawn module (concurrency analysis shared by VM and LLVM backends)
│   │   │   ├── mod.rs                 # spawn module entry point
│   │   │   ├── placement.rs           # spawn occurrence legality checks
│   │   │   └── analysis.rs            # [! Planned] Task identification, dependency analysis, resource-conflict detection
│   │   └── typecheck/
│   │       └── ...
│
├── middle/
│   ├── core/
│   │   ├── ir.rs                      # IR definitions (shared by VM and LLVM)
│   │   └── ir_gen.rs                  # IR generation
│   └── passes/
│       ├── codegen/
│       │   ├── mod.rs                 # Orchestration layer (currently outputs BytecodeFile)
│       │   ├── translator.rs          # IR → bytecode translation (VM backend)
│       │   ├── emitter.rs             # Bytecode emission + jump backpatching (VM backend)
│       │   ├── buffer.rs              # Constant pool + bytecode buffer (VM backend)
│       │   ├── bytecode.rs            # Bytecode format definitions + serialization (VM backend)
│       │   ├── flow.rs                # Register allocation + label generation + symbol table (VM backend)
│       │   └── operand.rs             # Operand resolution (VM backend)
│       ├── lifetime/                  # Lifetime/token liveness analysis
│       └── mono/                      # Monomorphization
│
├── backends/
│   ├── common/                        # Shared values/heap/opcodes
│   ├── interpreter/                   # Tree-walking interpreter (VM backend)
│   ├── llvm/                          # [! Planned] LLVM backend code generation (see the file list below)
│   │   ├── mod.rs                     # [! Planned] LLVM backend entry point
│   │   ├── context.rs                 # [! Planned] LLVM context management
│   │   ├── types.rs                   # [! Planned] Type mapping (YaoXiang → LLVM IR)
│   │   ├── values.rs                  # [! Planned] Value mapping
│   │   ├── func.rs                    # [! Planned] Function translation
│   │   ├── spawn.rs                   # [! Planned] spawn-block expansion
│   │   ├── ffi.rs                     # [! Planned] FFI call code generation
│   │   └── drop.rs                    # [! Planned] Destructor insertion
│   └── runtime/                       # Compiled runtime (statically linked into the executable)
│       ├── engine.rs                  # Task-scheduling engine
│       ├── facade.rs                  # Public interface
│       └── task.rs                    # Task representation
│
└── util/
    └── diagnostic/                    # Error diagnostics (shared)
```

> **Key change**: Spawn-block analysis (task identification, dependency analysis, and
> resource-conflict detection) will be implemented in `frontend/core/spawn/` (shared by the
> frontend). The existing `frontend/core/typecheck/passes/spawn_placement.rs` (spawn occurrence
> checks) will be migrated to `frontend/core/spawn/placement.rs`; see RFC-024. The LLVM backend
> consumes only the analysis results and generates the corresponding scheduling code.
>
> **Current status**: The current `buffer.rs`, `emitter.rs`, `bytecode.rs`, `flow.rs`, and
> `operand.rs` under `middle/passes/codegen/` serve the VM backend's bytecode generation
> (`CodegenContext::generate()` → `BytecodeFile`). The LLVM backend will be implemented under
> `backends/llvm/`, at the same level as the interpreter backend and runtime. Both consume the same
> `ModuleIR` input and produce different output formats (bytecode vs. native code).

### Platform ABI Support

| Platform       | Target Triple              | Output Format | Calling Convention (FFI Default) |
| -------------- | -------------------------- | ------------- | -------------------------------- |
| Linux x86_64   | `x86_64-unknown-linux-gnu` | ELF           | System V AMD64                   |
| macOS x86_64   | `x86_64-apple-darwin`      | Mach-O        | System V AMD64                   |
| macOS ARM64    | `aarch64-apple-darwin`     | Mach-O        | ARM64 AAPCS                      |
| Windows x86_64 | `x86_64-pc-windows-msvc`   | COFF          | Microsoft x64                    |

FFI calls use the platform's C calling convention by default. Users can override it with options
such as `native("symbol", cc = "stdcall")`, aligned with the future extensions in
[RFC-026](026-ffi-core-mechanism.md).

### Floating-Point Semantic Consistency (VM ↔ LLVM)

The core promise of the dual-backend architecture is that the VM (development and debugging) and
LLVM (production releases) behave identically. Floating-point operations have several potential
points of inconsistency between the two execution modes:

| Scenario          | Risk                                                                         | Strategy                                                                                                    |
| ----------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| NaN propagation   | The VM and LLVM may handle NaN sign bits and payloads differently            | The compiler normalizes the NaN representation at the IR level; NaN comparisons consistently use `fcmp uno` |
| Rounding mode     | LLVM defaults to round-to-nearest-even, while the VM depends on the host CPU | Non-default rounding modes are not exposed; the VM and LLVM uniformly use RTNE                              |
| Division by zero  | IEEE 754 defines ±Inf, but some platforms may trap                           | Debug mode checks division by zero and reports a diagnostic; release mode follows IEEE 754                  |
| `-0.0` vs `+0.0`  | Comparison operations may not be equivalent                                  | Uniformly use the IEEE 754 rules: `+0.0 == -0.0`                                                            |
| Subnormal numbers | Some platforms flush them to zero                                            | LLVM does not enable the `denormal-fp-math` attribute and preserves full IEEE 754 semantics                 |

> **Testing strategy**: Implement a cross-backend floating-point consistency test suite—the same
> YaoXiang source code is executed by the VM and LLVM backends, and the outputs are compared value
> by value. These tests are mandatory CI gates.

---

## Trade-offs

### Advantages

1. **Performance**: AOT compilation is 10–100× faster than interpreted execution
2. **Unified frontend**: The VM and LLVM share the same frontend and behave identically
3. **Zero scheduling overhead**: Ordinary code directly generates sequential machine code, with no
   DAG overhead outside spawn blocks
4. **Static linking**: There are no external runtime dependencies; a single executable can be
   deployed
5. **Zero GC**: RAII provides deterministic destruction with no pauses
6. **Zero-overhead FFI**: The `?T` null-pointer optimization and opaque-type-layout optimization
   make FFI call costs equivalent to C
7. **Compile-time analysis**: Spawn-block task identification and dependency analysis are completed
   at compile time; the runtime only executes

### Disadvantages

1. **LLVM integration complexity**: Requires an in-depth understanding of the inkwell API and LLVM
   IR
2. **Compilation time**: AOT compilation is slower than interpretation (a one-time cost)
3. **Debugging experience**: Debugging native code requires DWARF/PDB symbol support (the compiler
   must generate debug information)
4. **Incremental compilation**: Incremental compilation of large projects requires additional design
5. **Floating-point semantic consistency**: The VM and LLVM may differ in edge behavior involving
   NaN propagation, rounding modes, division by zero, and other cases. Normalization strategies are
   required to ensure consistent behavior across both backends (see §10)

### Consistency with Related RFCs

| RFC                                   | Consistency                                                                |
| ------------------------------------- | -------------------------------------------------------------------------- |
| RFC-024 spawn-block concurrency model | ✅ spawn block direct subexpressions → task dispatch                       |
| RFC-008 runtime architecture          | ✅ Dual backend + statically linked scheduler + module directory structure |
| RFC-009 ownership model v9            | ✅ `&T`/`&mut T` tokens (zero-sized), `ref T` (fat pointer), `?T` (Option) |
| RFC-026 core FFI mechanism            | ✅ `native()` → declare + marshalling, `.drop` → RAII cleanup              |

---

## Alternatives

| Alternative                            | Description                  | Why Not Selected                                                               |
| -------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------ |
| Interpreter only                       | No AOT needed                | Insufficient performance                                                       |
| Pure static compilation (no runtime)   | No scheduler is linked       | Spawn blocks require runtime task scheduling                                   |
| Cranelift backend                      | Faster compilation speed     | Runtime performance is inferior to LLVM; retained as a future optional backend |
| Link against the external LLVM runtime | Uses LLVM's built-in runtime | Introduces an unnecessary dependency                                           |

---

## Implementation Strategy

### Phase Breakdown

#### Phase 1: Foundation

- [ ] Add the inkwell dependency
- [ ] Implement LLVM context initialization (`context.rs`)
- [ ] Implement basic type mapping (`types.rs`)

#### Phase 2: Function Translation

- [ ] Implement function-declaration translation (`func.rs`)
- [ ] Implement basic instruction translation (arithmetic, control flow, calls) (`translator.rs`)
- [ ] Implement value mapping (`values.rs`)

#### Phase 3: Ownership Type Translation

- [ ] Implement `&T`/`&mut T` tokens (zero-sized and absent after compilation)
- [ ] Implement `ref T` (fat pointer `{ i64*, T* }`)
- [ ] Implement `?T` (`{ i1, T }` tagged union)
- [ ] Implement `List(T)` (`{ T*, i64, i64 }`)
- [ ] Implement Move-semantics tracking (used to determine whether to insert destructors)

#### Phase 4: spawn Block Code Generation

- [ ] Consume the analysis results from `spawn_placement.rs`
- [ ] Generate task functions from direct subexpressions
- [ ] Generate dependency-task scheduling code
- [ ] Serialize resource conflicts
- [ ] Expand spawn for

#### Phase 5: FFI Code Generation

- [ ] `native()` → `declare external` (`ffi.rs`)
- [ ] Argument marshalling / return-value unmarshalling
- [ ] Opaque-type layout, including the single-field optimization
- [ ] `?T` null-pointer optimization (FFI-specific)

#### Phase 6: Destructor Code Generation

- [ ] Recognize `.drop` bindings
- [ ] Insert cleanup at scope exit, in reverse order (`drop.rs`)
- [ ] Insert cleanup on early-return paths
- [ ] Insert cleanup on `?` error-propagation paths

#### Phase 7: Runtime Library Linking

- [ ] Implement runtime functions such as `runtime_task_spawn` / `runtime_task_wait_all`
- [ ] Link the runtime static library
- [ ] Add end-to-end integration tests

### Dependencies

- RFC-024 (spawn-block concurrency) → input for Phase 4
- RFC-009 v9 (ownership) → input for Phases 3 and 6
- RFC-008 (runtime architecture) → input for Phase 7
- RFC-026 (FFI mechanism) → input for Phase 5

---

## Related Work

### Lazy Task Creation (1990)[^1]

| Attribute       | Description                                                              |
| --------------- | ------------------------------------------------------------------------ |
| Organization    | MIT                                                                      |
| Authors         | James R. Larus, Robert H. Halstead Jr.                                   |
| Core            | Lazy creation of subtasks on demand                                      |
| Reference value | Theoretical foundation for on-demand task scheduling within spawn blocks |

**Core idea**: Tasks are not created immediately; a child task is created only when the parent task
needs its value. This addresses the performance overhead of fine-grained parallel tasks[^1].
YaoXiang's spawn-block scheduling draws on this idea—tasks are identified at compile time, but are
dispatched to the thread pool on demand at runtime.

### Lazy Scheduling (2014)[^2]

| Attribute       | Description                                                  |
| --------------- | ------------------------------------------------------------ |
| Organization    | University of Maryland                                       |
| Authors         | Tzannes, Caragea                                             |
| Core            | Runtime-adaptive scheduling with no additional state         |
| Reference value | Reference for the Full Runtime WorkStealing scheduler design |

### SISAL Language[^3]

| Attribute       | Description                                                                   |
| --------------- | ----------------------------------------------------------------------------- |
| Organization    | Lawrence Livermore National Laboratory (LLNL)                                 |
| Core            | Single-assignment language, Dataflow graph, implicit parallelism              |
| Reference value | Demonstrates the feasibility of the Dataflow model in industrial applications |

**Key distinction**: SISAL's parallelism is **implicit**—the language uses single-assignment
semantics, and the compiler automatically analyzes the whole program's data-dependency graph to
determine parallelism. YaoXiang's parallelism is **explicit**—users mark parallel regions with
`spawn {}` blocks, and the compiler analyzes dependencies only within spawn blocks. This avoids
SISAL's whole-program analysis complexity while retaining user control over parallel behavior.

### Mul-T Parallel Scheme[^4]

| Attribute       | Description                                               |
| --------------- | --------------------------------------------------------- |
| Organization    | MIT                                                       |
| Core            | Future construction and Lazy Task Creation implementation |
| Reference value | Concrete implementation reference                         |

### Comparative Summary

| Technology             | Lazy Creation | Parallelism Marker           | Analysis Scope          | Ownership                    |
| ---------------------- | ------------- | ---------------------------- | ----------------------- | ---------------------------- |
| Lazy Task Creation[^1] | ✅            | Implicit                     | Whole program           | N/A                          |
| Lazy Scheduling[^2]    | ✅            | Implicit                     | Whole program           | N/A                          |
| SISAL[^3]              | ✅            | Implicit (single assignment) | Whole program           | N/A                          |
| Mul-T[^4]              | ✅            | Explicit (future)            | Call site               | N/A                          |
| **YaoXiang**           | ✅            | **Explicit (spawn blocks)**  | **Within spawn blocks** | **✅ (Move + tokens + ref)** |

**YaoXiang's innovation**: Parallelism marking is elevated from “each function call” (future) to a
“structured block” (spawn). Users write ordinary code and place spawn blocks where parallelism is
needed. The analysis scope is constrained to spawn blocks, resulting in efficient compilation and
controllable behavior.

---

## Appendix

### Appendix A: Comparison with Rust async

| Feature              | Rust async                               | YaoXiang LLVM AOT                                                 |
| -------------------- | ---------------------------------------- | ----------------------------------------------------------------- |
| Compilation artifact | State machine + machine code             | Machine code + spawn task metadata                                |
| Runtime              | tokio                                    | Statically linked scheduler (approximately 500KB–1MB)             |
| Concurrency marker   | `async`/`await` keywords                 | `spawn { }` blocks                                                |
| Task creation        | State machines generated at compile time | Direct subexpressions identified at compile time → task functions |
| Function coloring    | async contagion                          | **No function coloring**                                          |
| Synchronous waiting  | `.await`                                 | Spawn blocks automatically block synchronously                    |
| Memory management    | GC (runtime)                             | **RAII (deterministic)**                                          |
| Sharing mechanism    | `Arc::new()` + manual Weak               | **`ref` keyword (the compiler automatically selects Rc/Arc)**     |

### Appendix B: Design Decision Record

| Decision                    | Resolution                                                                                                                                                                                                                                                                                                                                                  | Date       |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Adopt LLVM AOT              | Direct code generation without excessive abstraction                                                                                                                                                                                                                                                                                                        | 2026-02-15 |
| Align the concurrency model | Align with RFC-024's spawn-block direct-subexpression model                                                                                                                                                                                                                                                                                                 | 2026-06-10 |
| DAG analysis scope          | Within spawn blocks; does not cross spawn blocks (aligned with RFC-024)                                                                                                                                                                                                                                                                                     | 2026-06-05 |
| Align the ownership model   | Align with RFC-009 v9: `&T`/`&mut T` tokens + the `ref` keyword                                                                                                                                                                                                                                                                                             | 2026-06-10 |
| Dual-backend model          | VM (development) + LLVM (production), aligned with RFC-008                                                                                                                                                                                                                                                                                                  | 2026-05-11 |
| Build-artifact entry point  | `yx build` eventually defaults to generating a native executable; `--emit exe` explicitly selects the native artifact, and `--emit bytecode` explicitly generates `.42`. First add `--emit` while retaining the old default, then switch the default in one step after the release gate is met; do not use `--backend llvm` as the long-term user interface | 2026-11-17 |
| Scheduler form              | A static library linked into the executable, approximately 500KB–1MB depending on platform and features, with no GC                                                                                                                                                                                                                                         | 2026-05-11 |
| FFI code generation         | Integrate RFC-026: `native()` declaration + marshalling                                                                                                                                                                                                                                                                                                     | 2026-06-10 |
| Destructors                 | `.drop` → RAII cleanup insertion, aligned with RFC-026 §7                                                                                                                                                                                                                                                                                                   | 2026-06-10 |
| Side-effect handling        | Remove `@IO`/`@Pure` inference and use RFC-024 resource types instead                                                                                                                                                                                                                                                                                       | 2026-06-10 |
| Reflection metadata         | Compile into the executable's `.reflect` section and load on demand with mmap                                                                                                                                                                                                                                                                               | 2026-05-11 |
| Paper references            | Retain Lazy Task Creation and related work while clarifying YaoXiang's differences                                                                                                                                                                                                                                                                          | 2026-02-16 |

---

## References

[^1]:
    Larus, J. R., & Halstead, R. H. (1990). _Lazy Task Creation: A Technique for Increasing the
    Granularity of Parallel Programs_. MIT.

[^2]:
    Tzannes, A., & Caragea, G. (2014). _Lazy Scheduling: A Runtime Adaptive Scheduler for
    Declarative Parallelism_. University of Maryland.

[^3]:
    Feo, J. T., et al. (1990). _A report on the SISAL language project_. Lawrence Livermore National
    Laboratory.

[^4]: Mohr, E., et al. (1991). _Mul-T: A high-performance parallel lisp_. MIT.

- [inkwell LLVM bindings](https://github.com/TheDan64/inkwell)
- [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
- [RFC-008: Runtime Concurrency Model and Scheduler Decoupling Design](008-runtime-concurrency-model.md)
- [RFC-009: Ownership Model Design](009-ownership-model.md)
- [RFC-026: Core FFI Mechanism](026-ffi-core-mechanism.md)

---

## Lifecycle and Disposition

| Status           | Location                    | Description                                    |
| ---------------- | --------------------------- | ---------------------------------------------- |
| **Draft**        | `docs/design/rfc/`          | Author's draft, awaiting submission for review |
| **Under review** | `docs/design/rfc/review/`   | Open community discussion and feedback         |
| **Accepted**     | `docs/design/rfc/accepted/` | Becomes an official design document            |
| **Rejected**     | `docs/design/rfc/`          | Retained in the RFC directory                  |

> Current status: **Accepted** — aligned with RFC-024's spawn-block concurrency model, RFC-009 v9's
> ownership model, and RFC-026's FFI mechanism

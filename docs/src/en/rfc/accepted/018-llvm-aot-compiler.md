---
title: 'RFC-018: LLVM AOT Compiler Design'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-02-15'
updated: '2026-12-15'
issue: '#14'
tracking_issue: 'https://github.com/ChenXu233/YaoXiang/issues/134'
---

# RFC-018: LLVM AOT Compiler Design

> **Implementation Status**: The AOT-0/AOT-1 prototype is located in `src/backends/llvm/`, is
> explicitly enabled through the Cargo feature `llvm`, and uses Inkwell 0.11.0 with LLVM 23.1. It
> currently supports only a single-file, straight-line scalar subset for Linux x86-64, including
> direct calls, module initialization, checked integer operations, and minimal native diagnostics.
> General control flow, multiple files, runtime values/closures/resources, external FFI, spawn,
> debug formatting, and target-platform release acceptance remain unfinished. Bare `build` continues
> to generate `.42` by default; `--emit exe` selects the prototype's native path, while
> `--emit bytecode` explicitly selects bytecode.
>
> **References**:
>
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
> - [RFC-008: Decoupling the Runtime Concurrency Model from the Scheduler](008-runtime-concurrency-model.md)
> - [RFC-009: Ownership Model Design](009-ownership-model.md)
> - [RFC-026: Core FFI Mechanism](026-ffi-core-mechanism.md)
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)

> **Retired**:
>
> - Old “bottom-up automatic DAG analysis” model — replaced by RFC-024's spawn-block direct child
>   expression model
> - `@IO`/`@Pure` implicit side-effect inference — replaced by RFC-024's resource type mechanism
> - `Arc(T)` type mapping — replaced by the `ref` keyword in RFC-009 v9

## Summary

This document designs the LLVM AOT (Ahead-of-Time) compiler for the YaoXiang language. The LLVM
backend and VM backend (interpreter) share the same compilation frontend, forming the dual-backend
architecture defined by [RFC-008](008-runtime-concurrency-model.md): the VM is used for development
and debugging, while LLVM is used for production releases.

**Core Responsibilities**:

```
源码 → 前端（共享）→ IR → LLVM Codegen → .o → 链接调度器静态库 → exe
```

The compiler translates YaoXiang source code into native machine code, where:

| Language Feature       | Compilation Strategy                                                                                           |
| ---------------------- | -------------------------------------------------------------------------------------------------------------- |
| Ordinary code          | Sequential machine code, with zero scheduling overhead                                                         |
| `spawn { }` blocks     | Direct child expressions → task dispatch + synchronous wait (aligned with [RFC-024](024-concurrency-model.md)) |
| `native("symbol")`     | LLVM `declare external` + parameter marshalling (aligned with [RFC-026](026-ffi-core-mechanism.md))            |
| `.drop` destructors    | RAII cleanup code insertion (aligned with [RFC-009](009-ownership-model.md))                                   |
| `&T` / `&mut T` tokens | Zero-sized types that disappear after compilation                                                              |
| Shared `ref T`         | `{ refcount_ptr, data_ptr }` fat pointer; the compiler automatically selects Rc/Arc                            |

**Relationship to RFC-024**: RFC-024 defines the **user-facing semantics** of spawn blocks (direct
child expressions create tasks, followed by synchronous blocking waits). This document defines **how
those semantics are compiled into machine code**.

**Relationship to RFC-026**: RFC-026 defines the **user-facing syntax** for FFI (`native()`, `[0]`
method binding, and `.drop`). This document defines **how FFI calls generate LLVM IR**.

---

## Motivation

### Why Is an LLVM AOT Compiler Needed?

YaoXiang currently has only an interpreter as its execution backend:

| Problem                | Impact                                                            |
| ---------------------- | ----------------------------------------------------------------- |
| Performance bottleneck | Interpreted execution is 10–100× slower than machine code         |
| Deployment complexity  | Requires shipping the interpreter and runtime                     |
| Production use         | The interpreter is unsuitable for performance-sensitive scenarios |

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

The two backends have **exactly identical behavior**—the only difference is how they execute. They
consume the same source code, use the same type checking, and consume the same spawn analysis
results.

---

## Proposal

### 1. Compiler Architecture

The LLVM backend is the final stage of the compilation pipeline. It receives IR from the frontend
and generates native code:

```
源码
  → Lexer / Parser（frontend/core/）
  → TypeCheck + spawn 分析（frontend/core/typecheck/）
  → IR 生成（middle/core/ir_gen.rs）
  → LLVM Codegen（backends/llvm/）
      ├── 类型映射：YaoXiang 类型 → LLVM IR 类型
      ├── 函数翻译：IR 指令 → LLVM IR 指令
      ├── spawn 展开：直接子表达式 → 任务函数 + 调度调用
      ├── FFI 展开：native() 调用 → declare + marshalling
      └── 析构插入：作用域结束 → .drop() 调用
  → LLVM 优化 + 目标代码生成
  → 链接运行时静态库 → 可执行文件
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

| YaoXiang Type    | LLVM IR Type                  | Description                                                    |
| ---------------- | ----------------------------- | -------------------------------------------------------------- |
| `Int`            | `i64`                         | Default 64-bit signed integer                                  |
| `Int32`          | `i32`                         | Explicit 32-bit integer, primarily for FFI                     |
| `Float`          | `f64`                         | Default 64-bit floating-point number                           |
| `Float32`        | `f32`                         | Explicit 32-bit float, primarily for FFI                       |
| `Bool`           | `i1`                          | Boolean value                                                  |
| `Char`           | `i32`                         | Unicode code point                                             |
| `String`         | `{ i8*, i64 }`                | Pointer + byte length                                          |
| `Void`           | `{}`                          | Zero-sized empty type                                          |
| `&T`             | —                             | Zero-sized token; disappears after compilation and emits no IR |
| `&mut T`         | —                             | Zero-sized token; disappears after compilation and emits no IR |
| `ref T`          | `{ i64*, T* }`                | Fat pointer (reference-count pointer + data pointer)           |
| `*T`             | `T*`                          | Raw pointer                                                    |
| `[T; N]`         | `[N x T]`                     | Fixed-size array                                               |
| `List(T)`        | `{ T*, i64, i64 }`            | Data pointer + length + capacity                               |
| Struct           | Corresponding LLVM struct     | Fields are laid out in declaration order                       |
| Tagged enum      | `{ i64, [max_payload_size] }` | Tag + union containing the maximum payload                     |
| `?T`             | `{ i1, T }`                   | Has-value flag + data (generic representation)                 |
| FFI opaque type  | `{ i8* }`                     | Wrapped C pointer                                              |
| Function pointer | `T (...)*`                    | Function pointer type                                          |

> **Zero runtime overhead for `&T` / `&mut T`**: [RFC-009](009-ownership-model.md) §2.7 defines
> branded identities for tokens inside the compiler (compile-time-unique integers). After
> monomorphization and inlining, the brands disappear entirely—the generated machine code contains
> no trace of the tokens.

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
(`Push`/`Pop`/`Dup`/`Swap`), which were designed for the bytecode VM. LLVM IR uses SSA form and does
not accept stack operations.

**Handling Strategy**: Before instruction translation, the LLVM path first passes the IR through a
lightweight normalization pass:

| Stack Instruction | Normalization Strategy                                   |
| ----------------- | -------------------------------------------------------- |
| `Push(r)`         | Record `stack.push(r)`; emit no IR                       |
| `Pop(r)`          | `r = stack.pop()`, emitting a `load` from the stack slot |
| `Dup`             | `stack.push(stack.top())`; emit no IR                    |
| `Swap`            | Swap the top two stack elements; emit no IR              |

After normalization, all operands are register or local-variable references, and all stack
operations have been eliminated. This pass runs as the first step of `translator.rs`.

> **Why not eliminate stack instructions at the IR layer?** The VM backend requires stack semantics.
> Normalizing at the LLVM translation entry point keeps the IR shared by both backends—each backend
> consumes the same IR according to its own requirements.
>
> **Prerequisite**: The IR generation stage guarantees stack balance—all control-flow paths reaching
> the same program point have the same stack depth (the VM bytecode backend depends on the same
> prerequisite; otherwise, bytecode execution will fail). The normalization pass does not verify
> this prerequisite; violating it causes undefined behavior in the LLVM backend.

#### 4.1 Instruction Translation Table

The following table lists the LLVM IR translation strategy for every variant of the `Instruction`
enum. Instruction names exactly match those in `src/middle/core/ir.rs`.

**Arithmetic Instructions**:

| IR Instruction          | LLVM IR                                 | Description                                                 |
| ----------------------- | --------------------------------------- | ----------------------------------------------------------- |
| `Add { dst, lhs, rhs }` | `add` (integer) / `fadd` (float)        | Select integer or floating-point addition based on the type |
| `Sub { dst, lhs, rhs }` | `sub` / `fsub`                          |                                                             |
| `Mul { dst, lhs, rhs }` | `mul` / `fmul`                          |                                                             |
| `Div { dst, lhs, rhs }` | `sdiv` / `udiv` / `fdiv`                | Signed, unsigned, or floating-point division                |
| `Mod { dst, lhs, rhs }` | `srem` / `urem`                         | Signed or unsigned remainder                                |
| `Neg { dst, src }`      | `sub 0, src` (integer) / `fneg` (float) |                                                             |

> **Advance notice for revising the `Mod` row (note dated 2026-09-22, together with RFC-011b)**:
> `srem` / `urem` produces a **truncated remainder** (whose sign follows the dividend), so the term
> “modulo” in this row's description is a terminology mix-up.
> [RFC-011b](011b-operator-overloading.md) confirms that the established semantics of `%` are
> **mathematical modulo** (the result's sign follows the divisor; the “multiplication, division, and
> modulo” operator-precedence table in the language reference gives it precedence), and once this
> semantics is implemented, this mapping must change to `srem` plus a sign-correction sequence (or a
> `sdiv` + `mul` + `sub` composition). The implementation side (the interpreter's `checked_rem`,
> constant folding, and bytecode `I64_REM`) must be updated in tandem.

**Bitwise Instructions**:

| IR Instruction          | LLVM IR | Description            |
| ----------------------- | ------- | ---------------------- |
| `And { dst, lhs, rhs }` | `and`   |                        |
| `Or { dst, lhs, rhs }`  | `or`    |                        |
| `Xor { dst, lhs, rhs }` | `xor`   |                        |
| `Shl { dst, lhs, rhs }` | `shl`   | Left shift             |
| `Shr { dst, lhs, rhs }` | `lshr`  | Logical right shift    |
| `Sar { dst, lhs, rhs }` | `ashr`  | Arithmetic right shift |

**Comparison Instructions**:

| IR Instruction         | LLVM IR                 | Description |
| ---------------------- | ----------------------- | ----------- |
| `Eq { dst, lhs, rhs }` | `icmp eq` / `fcmp oeq`  |             |
| `Ne { dst, lhs, rhs }` | `icmp ne` / `fcmp one`  |             |
| `Lt { dst, lhs, rhs }` | `icmp slt` / `fcmp olt` |             |
| `Le { dst, lhs, rhs }` | `icmp sle` / `fcmp ole` |             |
| `Gt { dst, lhs, rhs }` | `icmp sgt` / `fcmp ogt` |             |
| `Ge { dst, lhs, rhs }` | `icmp sge` / `fcmp oge` |             |

**Control-Flow Instructions**:

| IR Instruction          | LLVM IR                                     | Description                 |
| ----------------------- | ------------------------------------------- | --------------------------- |
| `Jmp(label)`            | `br label %L`                               | Unconditional jump          |
| `JmpIf(cond, label)`    | `br i1 %cond, label %L, label %fallthrough` | Conditional jump            |
| `JmpIfNot(cond, label)` | `br i1 %cond, label %fallthrough, label %L` | Conditional jump when false |
| `Ret(Some(v))`          | `ret T %v`                                  | Returns a value             |
| `Ret(None)`             | `ret void`                                  | Returns no value            |

**Call Instructions**:

| IR Instruction                             | LLVM IR                                | Description                                       |
| ------------------------------------------ | -------------------------------------- | ------------------------------------------------- |
| `Call { dst, func, args }`                 | `%r = call T @func(...)`               | Static call                                       |
| `CallVirt { dst, obj, method_name, args }` | vtable GEP + `call` (function pointer) | Virtual method call, looked up through the vtable |
| `CallDyn { dst, func, args }`              | `%r = call T %func(...)`               | Dynamic call (closure/function pointer)           |
| `TailCall { func, args }`                  | `musttail call` / `tail call`          | Tail-call optimization                            |

**Memory Instructions**:

| IR Instruction                        | LLVM IR                                                        | Description                                                                                        |
| ------------------------------------- | -------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `Move { dst, src }`                   | —                                                              | Becomes a register copy after normalization; most copies can be eliminated during SSA construction |
| `Load { dst, src }`                   | `%v = load T, T* %src`                                         |                                                                                                    |
| `Store { dst, src }`                  | `store T %src, T* %dst`                                        |                                                                                                    |
| `Alloc { dst, size }`                 | `%p = alloca T` (stack) / `call @malloc` (escapes to the heap) | Escape analysis determines the allocation location                                                 |
| `Free(ptr)`                           | `call @free(%ptr)` (heap) / — (stack, automatically reclaimed) |                                                                                                    |
| `AllocArray { dst, size, elem_size }` | `%p = alloca [N x T]` (stack) / `call @malloc` (heap)          |                                                                                                    |

**Struct/Array Access Instructions**:

| IR Instruction                            | LLVM IR                                                | Description                             |
| ----------------------------------------- | ------------------------------------------------------ | --------------------------------------- |
| `LoadField { dst, src, field }`           | `%ptr = getelementptr T, T* %src, 0, field` + `load`   |                                         |
| `StoreField { dst, field, src }`          | `%ptr = getelementptr T, T* %dst, 0, field` + `store`  |                                         |
| `LoadIndex { dst, src, index }`           | `%ptr = getelementptr T, T* %src, 0, %index` + `load`  |                                         |
| `StoreIndex { dst, index, src }`          | `%ptr = getelementptr T, T* %dst, 0, %index` + `store` |                                         |
| `CreateStruct { dst, type_name, fields }` | `insertvalue` chain                                    | Construct an LLVM struct in field order |

**Type Conversion Instructions**:

| IR Instruction                   | LLVM IR                                                                                                     | Description                                                                  |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `Cast { dst, src, target_type }` | `bitcast` / `trunc` / `zext` / `sext` / `fptrunc` / `fpext` / `sitofp` / `fptosi` / `inttoptr` / `ptrtoint` | Select the appropriate cast instruction based on the source and target types |
| `TypeTest(val, type)`            | —                                                                                                           | Compile-time type test; generates an `icmp eq` type-tag comparison           |

**Ownership and Borrowing Instructions**:

| IR Instruction                 | LLVM IR                                              | Description                                                                          |
| ------------------------------ | ---------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `Borrow { dst, src, mutable }` | —                                                    | **Zero-sized token that disappears completely after compilation and emits no IR**    |
| `Release(val)`                 | —                                                    | **Zero-sized token that disappears completely after compilation**                    |
| `Move { dst, src }`            | —                                                    | Ownership transfer; becomes a register copy after normalization                      |
| `Drop(val)`                    | `call void @T.drop(T* %val)`                         | Calls the type's destructor (see §7)                                                 |
| `ShareRef { dst, src }`        | `call %T* @Arc_new(%src)` / `call %T* @Rc_new(%src)` | The compiler automatically selects Arc/Rc based on whether the value crosses threads |
| `ArcNew { dst, src }`          | `call %T* @Arc_new(%src)`                            | Atomic reference count = 1                                                           |
| `ArcClone { dst, src }`        | `call %T* @Arc_clone(%src)`                          | Atomically increments the reference count                                            |
| `ArcDrop(val)`                 | `call void @Arc_drop(%val)`                          | Atomically decrements the count and conditionally releases                           |

**Concurrency Instructions**:

| IR Instruction                     | LLVM IR                                 | Description                                                                       |
| ---------------------------------- | --------------------------------------- | --------------------------------------------------------------------------------- |
| `Spawn { closures, plan, result }` | Expanded into a scheduler call sequence | See §5; runtime `task_spawn` + `task_wait_all`                                    |
| `Yield`                            | —                                       | Spawn blocks wait synchronously on the AOT path, so yield is unnecessary; ignored |

**unsafe Blocks and Raw Pointer Instructions**:

| IR Instruction            | LLVM IR                                                       | Description                          |
| ------------------------- | ------------------------------------------------------------- | ------------------------------------ |
| `UnsafeBlockStart`        | —                                                             | **Compile-time marker; emits no IR** |
| `UnsafeBlockEnd`          | —                                                             | **Compile-time marker; emits no IR** |
| `PtrFromRef { dst, src }` | `%p = ptrtoint T* %src to i64` (or directly copy the pointer) |                                      |
| `PtrDeref { dst, src }`   | `%v = load T, T* %src`                                        |                                      |
| `PtrStore { dst, src }`   | `store T %src, T* %dst`                                       |                                      |
| `PtrLoad { dst, src }`    | `%v = load T, T* %src`                                        |                                      |

**String Instructions**:

| IR Instruction                      | LLVM IR                                     | Description                                        |
| ----------------------------------- | ------------------------------------------- | -------------------------------------------------- |
| `StringLength { dst, src }`         | `%len = extractvalue { i8*, i64 } %src, 1`  | String is `{ ptr, len }`; the length is in field 1 |
| `StringConcat { dst, lhs, rhs }`    | `call String @yx_string_concat(%lhs, %rhs)` | Runtime helper function                            |
| `StringGetChar { dst, src, index }` | `getelementptr` + `load i32`                | Includes bounds checking                           |
| `StringFromInt { dst, src }`        | `call String @yx_string_from_int(%src)`     | Runtime helper function                            |
| `StringFromFloat { dst, src }`      | `call String @yx_string_from_f64(%src)`     | Runtime helper function                            |

**Closure Instructions**:

| IR Instruction                           | LLVM IR                                                                                                | Description                                   |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------- |
| `MakeClosure { dst, func: String, env }` | Allocate a closure struct + populate the function pointer (looked up by function name) and environment | `{ fn_ptr, env_fields... }`                   |
| `LoadUpvalue { dst, upvalue_idx }`       | `%v = extractvalue %env, upvalue_idx`                                                                  | Read an upvalue from the closure environment  |
| `StoreUpvalue { src, upvalue_idx }`      | `%env = insertvalue %env, %src, upvalue_idx`                                                           | Write an upvalue into the closure environment |
| `CloseUpvalue(val)`                      | Copy the stack upvalue to the heap                                                                     |                                               |

**Other Instructions**:

| IR Instruction                  | LLVM IR                                       | Description                        |
| ------------------------------- | --------------------------------------------- | ---------------------------------- |
| `HeapAlloc { dst, type_id }`    | `call i8* @malloc(i64 size)` + type-tag write | Heap allocation + type information |
| `NewDict { dst, keys, values }` | `call Dict @yx_dict_new(%keys, %values)`      | Runtime helper function            |

> **Note**: `Push`/`Pop`/`Dup`/`Swap` are eliminated during the normalization phase in §4.0 and do
> not appear in the translation table. `Borrow`/`Release` are zero-sized compile-time tokens and
> generate no machine code.

### 5. spawn Block Code Generation

Aligned with [RFC-024](024-concurrency-model.md), compiling a spawn block consists of the following
steps.

#### 5.1 Semantic Recap

```yaoxiang
(r1, r2) = spawn {
    t1 = fetch("url1"),   // direct child expression → task 1
    t2 = fetch("url2"),   // direct child expression → task 2
    return (t1, t2)       // wait synchronously and assemble the result
}
```

**Rules** (RFC-024 §2.1):

- The **direct child expressions** of a spawn block (top-level comma-separated statements) create
  parallel tasks.
- Expressions nested inside `{}` are not direct child expressions and do not become independent
  tasks.
- The entire spawn block blocks synchronously, waiting for all tasks to complete before returning.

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

; create task 1: fetch("url1")
%task1_fn = @spawn_closure_1
call @runtime_task_spawn(%tasks[0], %task1_fn, ...)

; create task 2: fetch("url2")
%task2_fn = @spawn_closure_2
call @runtime_task_spawn(%tasks[1], %task2_fn, ...)

; wait synchronously for all tasks
call @runtime_task_wait_all(%tasks, %task_count)

; assemble the return value
%r1 = call @runtime_task_result(%tasks[0])
%r2 = call @runtime_task_result(%tasks[1])
ret { %r1, %r2 }
```

#### 5.4 Dependent Tasks

```yaoxiang
result = spawn {
    data = fetch("url"),       // task 1: no dependencies
    processed = parse(data),   // task 2: depends on task 1's data
    return processed
}
```

The compiler detects that `parse(data)` references `data` produced by task 1 and marks the
dependency while generating scheduling code:

```llvm
; create task 2 with a dependency on task 1
call @runtime_task_spawn_with_dep(%tasks[1], %task2_fn, %tasks[0])
;                                                              ↑
;                                                 dependency task 0 (fetch) has completed
```

#### 5.5 Automatic Serialization for Resource Types

The resource types defined by [RFC-024 §2.5](024-concurrency-model.md) (`FilePath`, `HttpUrl`,
`DBUrl`, `Console`, and user-defined resource types) are automatically serialized within spawn
blocks:

```yaoxiang
(a, b) = spawn {
    r1 = db.exec("SELECT ..."),   // uses SqliteDb (a resource type)
    r2 = db.exec("INSERT ...")    // same instance → automatically serialized
}
```

The compiler detects that the same resource instance is used by two tasks and generates a serial
dependency:

```llvm
; task 2 depends on task 1 (automatically serialized due to the same resource)
call @runtime_task_spawn_with_dep(%tasks[1], %task2_fn, %tasks[0])
```

#### 5.6 spawn for Data Parallelism

```yaoxiang
results = spawn for item in items {
    process(item)
}
```

The compiler expands this into N independent tasks (N = the length of `items`), subject to the
maximum concurrency limit.

### 6. FFI Code Generation

> ⚠️ **Dependency Note**: The FFI code-generation **architecture** defined in this section
> (`native("x")` → `declare external @x` → marshalling wrapper function → call) is stable and does
> not change with RFC-026 syntax revisions. The specific parameter-marshalling rules table (§6.2)
> and opaque type layout (§6.3) refer to RFC-026's definitions—if RFC-026's `native()` syntax or
> marshalling rules change, only the corresponding mapping tables in this document need to be
> updated; the architecture layer is unaffected. RFC-026's current status is **Under Review**, and
> it resides in the same `review/` directory as this document.
>
> **Acceptance Prerequisite**: Before this RFC is accepted, the portions of RFC-026 related to §6 of
> this document (`native()` declaration syntax, parameter-marshalling rules, opaque type `{ i8* }`
> layout, and `.drop` binding conventions) should be frozen or accepted together with RFC-026.
> Otherwise, the mapping tables in §6.2/§6.3/§7 may become obsolete before implementation begins.

Aligned with [RFC-026](026-ffi-core-mechanism.md), this section defines the LLVM IR generation
strategy for FFI calls.

#### 6.1 native() Function Declarations

```yaoxiang
sqlite3_open: (filename: String) -> SqliteDb = native("sqlite3_open")
```

Compiled into LLVM IR:

```llvm
; declare an external C function
declare i8* @sqlite3_open(i8*)

; YaoXiang wrapper function (handles marshalling)
define { i8* } @__yx_sqlite3_open({ i8*, i64 } %filename) {
    ; marshalling: YaoXiang String → C string
    %c_str = extractvalue { i8*, i64 } %filename, 0
    ; call the C function
    %raw = call i8* @sqlite3_open(i8* %c_str)
    ; unmarshalling: C pointer → opaque type
    %result = insertvalue { i8* } undef, i8* %raw, 0
    ret { i8* } %result
}
```

**Key Points**:

- `native("sqlite3_open")` → `declare external @sqlite3_open`
- The compiler automatically generates a marshalling wrapper function.
- The wrapper function's signature uses YaoXiang types and converts them internally to C types.

#### 6.2 Parameter Marshalling

| Direction                                  | Conversion                                |
| ------------------------------------------ | ----------------------------------------- |
| YaoXiang `String` → C `char*`              | Extract the `.ptr` field and pass it      |
| YaoXiang `Int32` → C `int`                 | Pass directly (`i32`)                     |
| YaoXiang `*Void` → C `void*`               | Pass directly (`i8*`)                     |
| YaoXiang `T` (transparent) → C `struct T*` | Pass the address                          |
| YaoXiang `T` (opaque) → C `struct T*`      | Extract and pass the pointer in `{ i8* }` |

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

LLVM layout: `{ i8* }`—a struct containing a C pointer.

**Layout Optimization**: When an opaque type has only one `handle: *Void` field, it can be optimized
to use `i8*` directly, omitting the outer struct. The optimized ABI is exactly equivalent to a C
pointer, with zero marshalling overhead. This optimization is enabled by default and is transparent
to users.

#### 6.4 LLVM Representation of Nullable `?T` Return Values

The FFI nullable return value defined by [RFC-026](026-ffi-core-mechanism.md) §7.6:

```yaoxiang
sqlite3_open: (filename: String) -> ?SqliteDb = native("sqlite3_open")
```

Generic LLVM representation: `{ i1, { i8* } }`—a has-value flag plus data.

**Optimization for FFI null pointers**: If the `T` in `?T` is an opaque type (internally a pointer),
the compiler uses a **null pointer = None** optimization:

```llvm
; optimized LLVM representation: use a nullable pointer directly
define i8* @__yx_sqlite3_open(...) {
    %raw = call i8* @sqlite3_open(...)
    ; null → None, non-null → Some(wrapped as an opaque type)
    ret i8* %raw
}
```

Caller:

```llvm
%raw = call i8* @__yx_sqlite3_open(...)
%is_null = icmp eq i8* %raw, null
br i1 %is_null, label %none_branch, label %some_branch
```

This optimization makes FFI calls returning `?SqliteDb` incur **zero additional overhead**—it is
exactly equivalent to a C null check.

#### 6.5 yx-bindgen Integration

The binding files automatically generated by [yx-bindgen](026-ffi-core-mechanism.md) §6 are
processed as ordinary YaoXiang source code during compilation. The compiler does not need to know
that the code came from bindgen—`native()` declarations and `unsafe {}` type definitions are handled
in exactly the same way.

### 7. Destructor Code Generation

Aligned with the RAII semantics in [RFC-009](009-ownership-model.md) and the `.drop` conventions in
[RFC-026](026-ffi-core-mechanism.md) §7.

#### 7.1 .drop Binding Recognition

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
    // ← scope end
}

编译器插入的 cleanup（逆序）：
    call @sqlite3_finalize(%stmt)    // stmt.drop()
    call @sqlite3_close(%db)          // db.drop()
```

**Insertion Points**:

- Normal scope exit (`}`)
- Early return (before `return`)
- `?` error-propagation path (before `?`)
- End of a spawn block (destructors for variables inside the task)

#### 7.3 Move and Destruction

```yaoxiang
db = SqliteDb.open("test.db")
db2 = db                // Move: ownership is transferred to db2
// db is now invalid; no drop is inserted for db here
// ← scope end: insert a drop only for db2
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

- **Machine code**: The LLVM-compiled object file (`.o`), containing the results of all function
  translations.
- **spawn Metadata**: The task function pointers, dependency relationships, and resource-conflict
  serialization pairs for each spawn block.
- **FFI Symbol Table**: References to external C symbols (symbol name + whether the reference is
  weak).
- **Entry Point Table**: The list of entry functions in the executable.
- **Type Information**: Reflection metadata written to the `.reflect` section and mmaped by the
  runtime as needed.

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

**Key Design**: Spawn-block task identification and dependency analysis are completed at compile
time. At runtime, the system only performs “create a task → dispatch it to the thread pool → wait
for completion”—the data structures are fixed, and behavior is predictable.

> **Difference from RFC-008's Size Estimate**: RFC-008 §4 estimates the scheduler at approximately
> 200–500KB and includes only the core task-scheduling logic. This document's 500KB–1MB estimate
> additionally includes the memory allocator (jemalloc/mimalloc), event loop (libuv/io_uring), and
> reflection metadata section. The actual size depends on the platform and feature selection; the
> implementation phase will provide exact figures.

**Relationship Between the Three Runtime Tiers and LLVM** (aligned with RFC-008 §1):

| Runtime      | LLVM AOT Behavior                                                                                              |
| ------------ | -------------------------------------------------------------------------------------------------------------- |
| **Embedded** | No spawn support; directly generates sequential machine code                                                   |
| **Standard** | Supports spawn blocks; DAG within spawn blocks + single-threaded scheduling (`num_workers=1`)                  |
| **Full**     | Supports spawn blocks; DAG within spawn blocks + multithreaded scheduling (`num_workers>1`), with WorkStealing |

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
│   │   ├── spawn/                     # spawn module (concurrency analysis shared by the VM and LLVM backends)
│   │   │   ├── mod.rs                 # spawn module entry point
│   │   │   ├── placement.rs           # Validity checks for spawn occurrence locations
│   │   │   └── analysis.rs            # [! Planned] Task identification, dependency analysis, and resource-conflict detection
│   │   └── typecheck/
│   │       └── ...
│
├── middle/
│   ├── core/
│   │   ├── ir.rs                      # IR definitions (shared by the VM and LLVM backends)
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
│   │   ├── spawn.rs                   # [! Planned] spawn block expansion
│   │   ├── ffi.rs                     # [! Planned] FFI call code generation
│   │   └── drop.rs                    # [! Planned] Destructor insertion
│   └── runtime/                       # Compiled runtime (statically linked into the exe)
│       ├── engine.rs                  # Task scheduling engine
│       ├── facade.rs                  # Public interface
│       └── task.rs                    # Task representation
│
└── util/
    └── diagnostic/                    # Error diagnostics (shared)
```

> **Key Change**: Spawn-block analysis (task identification, dependency analysis, and
> resource-conflict detection) will be implemented in `frontend/core/spawn/` (shared by the
> frontend). The existing `frontend/core/typecheck/passes/spawn_placement.rs` (spawn
> occurrence-location checks) will be migrated to `frontend/core/spawn/placement.rs`; see RFC-024.
> The LLVM backend only consumes the analysis results and generates the corresponding scheduling
> code.
>
> **Current Status**: The current `buffer.rs`, `emitter.rs`, `bytecode.rs`, `flow.rs`, and
> `operand.rs` under `middle/passes/codegen/` serve the VM backend's bytecode generation
> (`CodegenContext::generate()` → `BytecodeFile`). The LLVM backend will be implemented under
> `backends/llvm/`, at the same level as the interpreter backend and runtime. Both consume the same
> `ModuleIR` input and produce different target formats (bytecode versus native code).

### Platform ABI Support

| Platform       | Target Triple              | Output Format | Default Calling Convention (FFI) |
| -------------- | -------------------------- | ------------- | -------------------------------- |
| Linux x86_64   | `x86_64-unknown-linux-gnu` | ELF           | System V AMD64                   |
| macOS x86_64   | `x86_64-apple-darwin`      | Mach-O        | System V AMD64                   |
| macOS ARM64    | `aarch64-apple-darwin`     | Mach-O        | ARM64 AAPCS                      |
| Windows x86_64 | `x86_64-pc-windows-msvc`   | COFF          | Microsoft x64                    |

FFI calls use the platform's C calling convention by default. Users can override it with options
such as `native("symbol", cc = "stdcall")` (aligned with the future extensions in
[RFC-026](026-ffi-core-mechanism.md)).

### Floating-Point Semantic Consistency (VM ↔ LLVM)

The core promise of the dual-backend architecture is that the VM (development and debugging) and
LLVM (production release) behave identically. Floating-point operations have several potential
sources of inconsistency between the two execution modes:

| Scenario         | Risk                                                                         | Strategy                                                                                                    |
| ---------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| NaN propagation  | The VM and LLVM may handle the NaN sign bit and payload differently          | The compiler normalizes the NaN representation at the IR level; NaN comparisons consistently use `fcmp uno` |
| Rounding mode    | LLVM defaults to round-to-nearest-even, while the VM depends on the host CPU | Non-default rounding modes are not exposed; the VM and LLVM both use RTNE                                   |
| Division by zero | IEEE 754 defines ±Inf, but some platforms may trap                           | Debug mode checks for division by zero and reports a diagnostic; release mode follows IEEE 754              |
| `-0.0` vs `+0.0` | Comparison operations may not be equivalent                                  | Consistently apply the IEEE 754 rule: `+0.0 == -0.0`                                                        |
| Denormal numbers | Some platforms flush them to zero                                            | LLVM does not enable the `denormal-fp-math` attribute and preserves the full IEEE 754 semantics             |

> **Testing Strategy**: Implement a cross-backend floating-point consistency test suite—execute
> identical YaoXiang source code on the VM and LLVM backends and compare outputs value by value.
> This suite is a mandatory CI gate.

---

## Trade-offs

### Advantages

1. **Performance**: AOT compilation is 10–100× faster than interpreted execution.
2. **Shared frontend**: The VM and LLVM share the same frontend and behave identically.
3. **Zero scheduling overhead**: Ordinary code directly generates sequential machine code, with no
   DAG overhead outside spawn blocks.
4. **Static linking**: There are no external runtime dependencies; a single executable is sufficient
   for deployment.
5. **Zero GC**: RAII provides deterministic destruction with no pauses.
6. **Zero-overhead FFI**: With the `?T` null-pointer optimization and opaque-type layout
   optimization, FFI call costs are equivalent to those of C.
7. **Compile-time analysis**: Spawn-block task identification and dependency analysis are completed
   at compile time; the runtime only executes them.

### Disadvantages

1. **LLVM integration complexity**: Deep knowledge of the inkwell API and LLVM IR is required.
2. **Compilation time**: AOT compilation is slower than interpretation (a one-time cost).
3. **Debugging experience**: Debugging native code requires DWARF/PDB symbol support (the compiler
   must generate debug information).
4. **Incremental compilation**: Incremental compilation of large projects requires additional
   design.
5. **Floating-point semantic consistency**: The VM and LLVM may differ in boundary behavior such as
   NaN propagation, rounding mode, and division by zero. Normalization strategies are required to
   ensure identical behavior across both backends (see §10).

### Consistency with Related RFCs

| RFC                                   | Consistency                                                                |
| ------------------------------------- | -------------------------------------------------------------------------- |
| RFC-024 spawn block concurrency model | ✅ spawn block direct child expressions → task dispatch                    |
| RFC-008 runtime architecture          | ✅ Dual backend + scheduler static library + module directory structure    |
| RFC-009 ownership model v9            | ✅ `&T`/`&mut T` tokens (zero-sized), `ref T` (fat pointer), `?T` (Option) |
| RFC-026 core FFI mechanism            | ✅ `native()` → declare + marshalling, `.drop` → RAII cleanup              |

---

## Alternatives

| Alternative                            | Description                 | Why Not Selected                                                               |
| -------------------------------------- | --------------------------- | ------------------------------------------------------------------------------ |
| Interpreter only                       | No AOT required             | Insufficient performance                                                       |
| Pure static compilation (no runtime)   | No scheduler linking        | spawn blocks require runtime task scheduling                                   |
| Cranelift backend                      | Faster compilation speed    | Runtime performance is inferior to LLVM; retained as a possible future backend |
| Link against the external LLVM runtime | Use LLVM's built-in runtime | Introduces an unnecessary dependency                                           |

---

## Implementation Strategy

### Phase Breakdown

#### Phase 1: Basic Framework

- [ ] Add the inkwell dependency
- [ ] Implement LLVM context initialization (`context.rs`)
- [ ] Implement basic type mapping (`types.rs`)

#### Phase 2: Function Translation

- [ ] Implement function declaration translation (`func.rs`)
- [ ] Implement basic instruction translation (arithmetic, control flow, and calls)
      (`translator.rs`)
- [ ] Implement value mapping (`values.rs`)

#### Phase 3: Ownership Type Translation

- [ ] Implement `&T`/`&mut T` tokens (zero-sized and absent after compilation)
- [ ] Implement `ref T` (fat pointer `{ i64*, T* }`)
- [ ] Implement `?T` (`{ i1, T }` tagged union)
- [ ] Implement `List(T)` (`{ T*, i64, i64 }`)
- [ ] Implement Move-semantics tracking (used to determine where destructors are inserted)

#### Phase 4: spawn Block Code Generation

- [ ] Consume the analysis results from `spawn_placement.rs`
- [ ] Generate task functions from direct child expressions
- [ ] Generate dependency-task scheduling code
- [ ] Serialize resource conflicts
- [ ] Expand spawn for

#### Phase 5: FFI Code Generation

- [ ] Implement `native()` → `declare external` (`ffi.rs`)
- [ ] Implement parameter marshalling / return-value unmarshalling
- [ ] Implement opaque type layout (including the single-field optimization)
- [ ] Implement the `?T` null-pointer optimization (FFI-specific)

#### Phase 6: Destructor Code Generation

- [ ] Recognize `.drop` bindings
- [ ] Insert cleanup at scope exit (in reverse order) (`drop.rs`)
- [ ] Insert cleanup on early-return paths
- [ ] Insert cleanup on `?` error-propagation paths

#### Phase 7: Runtime Library Linking

- [ ] Implement runtime functions such as `runtime_task_spawn` / `runtime_task_wait_all`
- [ ] Link the runtime static library
- [ ] Add end-to-end integration tests

### Dependencies

- RFC-024 (spawn block concurrency) → input for Phase 4
- RFC-009 v9 (ownership) → input for Phases 3 and 6
- RFC-008 (runtime architecture) → input for Phase 7
- RFC-026 (FFI mechanism) → input for Phase 5

---

## Related Work

### Lazy Task Creation (1990)[^1]

| Attribute       | Description                                                                  |
| --------------- | ---------------------------------------------------------------------------- |
| Institution     | MIT                                                                          |
| Authors         | James R. Larus, Robert H. Halstead Jr.                                       |
| Core            | Lazily creates child tasks as needed                                         |
| Reference Value | The theoretical foundation for on-demand task scheduling within spawn blocks |

**Core Idea**: Instead of creating tasks immediately, defer their creation until the parent task
needs a child task's value. This addresses the performance overhead of fine-grained parallel
tasks[^1]. YaoXiang's spawn-block scheduling draws on this idea—tasks are identified at compile
time, but are dispatched to the thread pool on demand at runtime.

### Lazy Scheduling (2014)[^2]

| Attribute       | Description                                                    |
| --------------- | -------------------------------------------------------------- |
| Institution     | University of Maryland                                         |
| Authors         | Tzannes, Caragea                                               |
| Core            | Runtime-adaptive scheduling with no additional state           |
| Reference Value | A reference for the Full Runtime WorkStealing scheduler design |

### SISAL Language[^3]

| Attribute       | Description                                                                         |
| --------------- | ----------------------------------------------------------------------------------- |
| Institution     | Lawrence Livermore National Laboratory (LLNL)                                       |
| Core            | Single-assignment language, dataflow graph, implicit parallelism                    |
| Reference Value | A demonstration of the feasibility of the Dataflow model in industrial applications |

**Key Distinction**: SISAL's parallelism is **implicit**—the language uses single-assignment
semantics, and the compiler automatically analyzes the whole program's data-dependency graph to
determine parallelism. YaoXiang's parallelism is **explicit**—users mark parallel regions with
`spawn {}` blocks, and the compiler analyzes dependencies only within spawn blocks. This avoids the
complexity of whole-program analysis while retaining user control over parallel behavior.

### Mul-T Parallel Scheme[^4]

| Attribute       | Description                                               |
| --------------- | --------------------------------------------------------- |
| Institution     | MIT                                                       |
| Core            | Future construction and Lazy Task Creation implementation |
| Reference Value | A concrete implementation reference                       |

### Comparative Summary

| Technology             | Lazy Creation | Parallelism Marker           | Analysis Scope          | Ownership                    |
| ---------------------- | ------------- | ---------------------------- | ----------------------- | ---------------------------- |
| Lazy Task Creation[^1] | ✅            | Implicit                     | Whole program           | N/A                          |
| Lazy Scheduling[^2]    | ✅            | Implicit                     | Whole program           | N/A                          |
| SISAL[^3]              | ✅            | Implicit (single assignment) | Whole program           | N/A                          |
| Mul-T[^4]              | ✅            | Explicit (future)            | Call site               | N/A                          |
| **YaoXiang**           | ✅            | **Explicit (spawn blocks)**  | **Within spawn blocks** | **✅ (Move + tokens + ref)** |

**YaoXiang's Innovation**: It elevates the parallelism marker from “each function call” (future) to
a “structured block” (spawn). Users write ordinary code and place a spawn block wherever parallelism
is needed. Analysis is constrained to the spawn block, resulting in efficient compilation and
predictable behavior.

---

## Appendix

### Appendix A: Comparison with Rust async

| Feature              | Rust async                               | YaoXiang LLVM AOT                                                    |
| -------------------- | ---------------------------------------- | -------------------------------------------------------------------- |
| Compilation artifact | State machine + machine code             | Machine code + spawn task metadata                                   |
| Runtime              | tokio                                    | Statically linked scheduler (approximately 500KB–1MB)                |
| Concurrency marker   | `async`/`await` keywords                 | `spawn { }` blocks                                                   |
| Task creation        | State machines generated at compile time | Direct child expressions identified at compile time → task functions |
| Function coloring    | async contagion                          | **No function coloring**                                             |
| Synchronous wait     | `.await`                                 | Spawn blocks automatically block synchronously                       |
| Memory management    | GC (runtime)                             | **RAII (deterministic)**                                             |
| Sharing mechanism    | `Arc::new()` + manual Weak               | **`ref` keyword (the compiler automatically selects Rc/Arc)**        |

### Appendix B: Design Decision Record

| Decision                    | Resolution                                                                                                                                                                                                                                                                                                                                                            | Date       |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Adopt LLVM AOT              | Direct code generation without excessive abstraction                                                                                                                                                                                                                                                                                                                  | 2026-02-15 |
| Align the concurrency model | Align with RFC-024's spawn-block direct child expression model                                                                                                                                                                                                                                                                                                        | 2026-06-10 |
| DAG analysis scope          | Within spawn blocks only; do not cross spawn-block boundaries (aligned with RFC-024)                                                                                                                                                                                                                                                                                  | 2026-06-05 |
| Align the ownership model   | Align with RFC-009 v9: `&T`/`&mut T` tokens + the `ref` keyword                                                                                                                                                                                                                                                                                                       | 2026-06-10 |
| Dual-backend model          | VM (development) + LLVM (production), aligned with RFC-008                                                                                                                                                                                                                                                                                                            | 2026-05-11 |
| Build artifact entry point  | The final `yx build` behavior defaults to producing a native executable; `--emit exe` explicitly selects the native artifact, and `--emit bytecode` explicitly generates `.42`. First add `--emit` while retaining the old default, then switch the default in one step after the release threshold is met; do not use `--backend llvm` as a long-term user interface | 2026-11-17 |
| Scheduler form              | Statically linked into the executable, approximately 500KB–1MB depending on platform and features, with no GC                                                                                                                                                                                                                                                         | 2026-05-11 |
| FFI code generation         | Integrate RFC-026: `native()` declare + marshalling                                                                                                                                                                                                                                                                                                                   | 2026-06-10 |
| Destructors                 | `.drop` → RAII cleanup insertion, aligned with RFC-026 §7                                                                                                                                                                                                                                                                                                             | 2026-06-10 |
| Side-effect handling        | Remove `@IO`/`@Pure` inference and use RFC-024 resource types                                                                                                                                                                                                                                                                                                         | 2026-06-10 |
| Reflection metadata         | Compile into the executable's `.reflect` section and mmap it on demand                                                                                                                                                                                                                                                                                                | 2026-05-11 |
| Paper citations             | Retain Lazy Task Creation and other references while clarifying YaoXiang's differences                                                                                                                                                                                                                                                                                | 2026-02-16 |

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
- [RFC-008: Decoupling the Runtime Concurrency Model from the Scheduler](008-runtime-concurrency-model.md)
- [RFC-009: Ownership Model Design](009-ownership-model.md)
- [RFC-026: Core FFI Mechanism](026-ffi-core-mechanism.md)

---

## Lifecycle and Disposition

| Status           | Location                    | Description                                    |
| ---------------- | --------------------------- | ---------------------------------------------- |
| **Draft**        | `docs/design/rfc/`          | Author's draft, awaiting submission for review |
| **Under Review** | `docs/design/rfc/review/`   | Open to community discussion and feedback      |
| **Accepted**     | `docs/design/rfc/accepted/` | Becomes an official design document            |
| **Rejected**     | `docs/design/rfc/`          | Retained in the RFC directory                  |

> Current status: **Accepted** — Aligned with RFC-024's spawn-block concurrency model, RFC-009 v9's
> ownership model, and RFC-026's FFI mechanism.

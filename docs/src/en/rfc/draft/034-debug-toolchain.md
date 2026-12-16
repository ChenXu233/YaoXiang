---
title: 'RFC-034: Unified Debugging Toolchain'
status: 'Draft'
author: 'Chenxu'
created: '2026-07-06'
updated: '2026-09-18'
issue: '#164'
---

# RFC-034: Unified Debugging Toolchain

## Abstract

Introduce a unified debugging toolchain for YaoXiang. The core design is **one source, three
consumers**: the compiler frontend embeds source locations, variable names, and type information
into YaoXiang IR as first-class citizens, while the interpreter, JIT, and LLVM backends each consume
the same metadata. Users start a DAP (Debug Adapter Protocol) server with `yaoxiang run --debug`; VS
Code connects over stdio, providing a unified experience for breakpoints, stepping, variable
inspection, call stacks, expression evaluation, and concurrent debugging—regardless of the
underlying execution engine.

## Motivation

### Why Is This Feature Needed?

The tools currently available for troubleshooting errors in YaoXiang programs are extremely
primitive:

```yaoxiang
io.println("DEBUG: x = " + x.to_string())
io.println("DEBUG: entered branch A")
```

Three fatal problems:

1. **Compiler bootstrap is blocked**: Write a YaoXiang compiler in YaoXiang, but the people writing
   the compiler cannot debug the code they have written. The lack of interactive debugging during
   bootstrap is a dead end.
2. **Three engines, no debugging**: The interpreter, JIT, and LLVM each run independently. When
   something goes wrong, users can only check whether `ALL TESTS PASSED` appears on stdout. An
   assertion failed? There is no way to know which line it failed on or what the variable values
   were.
3. **Concurrency is a black box**: `spawn` creates multiple tasks. Which task crashed? Who moved the
   variable? Everything is guesswork.

### Design Goals

- **Unified experience**: A breakpoint hit by the interpreter is also hit by the JIT, and LLVM has
  consistent source mapping. Users do not perceive differences between the underlying engines.
- **One source**: Debug metadata flows with the IR, with no duplicate definitions or two sets of
  mappings to maintain.
- **Zero intrusion**: `yaoxiang run --debug` is a single argument; compilation and execution
  behavior remain exactly unchanged when it is omitted.
- **DAP standard**: Connect directly to the VS Code ecosystem instead of reinventing an editor
  protocol.

## Proposal

### Core Design

Architecture overview:

```
┌──────────────────────────────────────────────────────┐
│                    VS Code / 编辑器                    │
│              DAP Client (launch.json)                 │
└────────────────────────┬─────────────────────────────┘
                         │ stdio
┌────────────────────────▼─────────────────────────────┐
│                 DAP 服务器 (yx-core)                   │
│  ┌─────────┐  ┌──────────┐  ┌───────────────────┐    │
│  │ 会话管理 │  │ 断点管理  │  │ 表达式求值引擎     │    │
│  └─────────┘  └──────────┘  └───────────────────┘    │
└────────────────────────┬─────────────────────────────┘
                         │ 查询/控制
┌────────────────────────▼─────────────────────────────┐
│                  运行时调试接口 (trait)                 │
│  pause / resume / step / get_frames / eval / ...    │
└────┬──────────────────┬──────────────────┬──────────┘
     │                  │                  │
┌────▼────┐    ┌───────▼───────┐    ┌─────▼──────┐
│ 解释器   │    │ JIT (RFC-028)│    │ LLVM AOT   │
│ 直接消费  │    │ 生成轻量     │    │ IR元数据    │
│ IR元数据  │    │ 调试表       │    │ → DWARF   │
└─────────┘    └───────────────┘    └────────────┘
```

**Key design decisions**:

1. **The DAP server is decoupled from the runtime through a trait**. The server does not care
   whether the underlying engine is the interpreter or the JIT—it issues commands solely through the
   `DebugEngine` trait. Each engine independently implements the same trait.
2. **`yaoxiang run --debug` forces the use of the interpreter**. Debugging requires controllability,
   not performance. LLVM mode only generates DWARF for postmortem analysis (core dump / crash
   report) and does not support interactive debugging.
3. **Reuse the entry-point discovery logic from `yaoxiang run`**. No new subcommand is introduced;
   the mental model is simply "run my program in debug mode."

### IR Debug Metadata

Attach metadata to the existing YaoXiang IR without introducing a new kind of IR. All metadata is
generated in one place in the **compiler frontend**, and backend consumption is read-only:

| Metadata         | Attachment Point                   | Description                                      |
| ---------------- | ---------------------------------- | ------------------------------------------------ |
| `SourceLocation` | Every IR node                      | Source file:line:column                          |
| `VarName`        | Variable declaration/binding nodes | Variable name in the source code                 |
| `TypeAnnotation` | Variable/expression nodes          | Inferred type, including compile-time predicates |
| `ScopeBoundary`  | Block/function entry and exit      | Lifetime of a variable scope                     |
| `SpanInfo`       | spawn nodes                        | Task boundary within a spawn block               |

### Startup Flow

```
yaoxiang run --debug file.yx
    │
    ├── Phase 1: 编译（带调试元数据）
    │   ├── 解析 → AST
    │   ├── 类型检查 + 编译期谓词验证
    │   └── 降级到 IR（附加调试元数据）
    │
    ├── Phase 2: 使用解释器引擎
    │   └── --debug 模式下无论是否 --release，都使用解释器
    │
    ├── Phase 3: 启动 DAP 服务器
    │   ├── 初始化 stdio 传输通道
    │   ├── 等待 VS Code attach
    │   ├── attach 成功后暂停在程序入口
    │   └── 转入交互调试循环
    │
    └── Phase 4: 程序结束 / 调试会话结束 → 退出
```

### Differences Between Modes

| Mode                     | Debugging Approach                                                                     |
| ------------------------ | -------------------------------------------------------------------------------------- |
| `yaoxiang run --debug`   | Forces the interpreter; full-featured interactive DAP debugging                        |
| `yaoxiang run --release` | Generates DWARF for postmortem analysis (core dump / crash report); does not start DAP |
| `yaoxiang run` (normal)  | No debug metadata or debugging support                                                 |

## Detailed Design

### 1. Breakpoints

```
断点类型：
├── 源码行断点    → 编译前端生成位置元数据，后端查询匹配
├── 函数入口断点  → 函数调用时触发（第二阶段）
├── 条件断点      → 表达式求值为 true 时触发
└── 数据断点      → 变量被修改时触发（第二阶段）
```

**Core logic for source-line breakpoints**:

```
VS Code 发送: "在 file.yx:42 设置断点"
    │
DAP 服务器:
    ├── 查询 IR 中所有 SourceLocation == (file.yx, 42) 的节点
    ├── 转发给运行时: "在这些 IR 地址暂停"
    └── 运行时返回: 断点 ID

程序运行到 IR 节点 → 运行时检查: 这个节点在断点列表里吗？
    ├── 普通断点 → 暂停，通知 DAP 服务器
    └── 条件断点 → 求值条件表达式 → true 才暂停
```

**Implementation across the three engines**:

|                                   | Interpreter                             | JIT                                              | LLVM                                        |
| --------------------------------- | --------------------------------------- | ------------------------------------------------ | ------------------------------------------- |
| Breakpoint insertion              | Check IR node IDs in the execution loop | Insert `int3` into machine code                  | Use LLVM DWARF + hardware breakpoints       |
| Conditional breakpoint evaluation | Interpret the expression directly       | Temporarily JIT-compile the condition expression | DWARF expression stack + evaluation         |
| Performance overhead              | One additional table lookup per IR node | Overhead only at breakpoints                     | Almost zero overhead (hardware breakpoints) |

### 2. Stepping

```
Step Over    → 执行当前行，跳过函数调用内部，停在下一行
Step Into    → 进入当前行的函数调用内部
Step Out     → 执行到当前函数返回
Continue     → 恢复执行直到下一个断点或程序结束
```

**Implementation logic**: A step operation is essentially a **temporary breakpoint**. It shares the
same mechanism with user-defined breakpoints; these are not two separate systems, but two uses of
one system.

```
Step Over:
    当前源码行号 = query_line(frame)
    → 设置临时断点在下一行
    → 如果当前行是函数调用: 在调用点之后设临时断点
    → Continue → 命中临时断点 → 删除 → 暂停

Step Into:
    当前调用目标的第一行可执行位置
    → 找到函数体第一个 IR 节点的源码位置
    → 设置临时断点 → Continue → 命中 → 暂停

Step Out:
    当前栈帧的返回地址
    → 找到 caller 的下一行
    → 设置临时断点 → Continue → 命中 → 暂停
```

**Four edge cases for temporary breakpoints**:

1. **Concurrency ownership**: A temporary breakpoint is bound to the current task ID, and hits from
   other tasks are ignored.
2. **Step Over a spawn block**: Step Over outside a spawn block runs the entire spawn block and
   jumps past it. To debug inside the spawn block, use Step Into.
3. **Temporary breakpoint not hit**: Set a watchdog timeout (30 seconds without hitting any
   breakpoint) → force a pause → notify VS Code. Also listen for the program-exit event → clean up
   immediately.
4. **Multiple IR nodes on the same line**: The temporary breakpoint for Step Over is marked
   `ignore_current_line`; if the source line number equals the current line number when it is hit →
   ignore it and continue.

### 3. Variable Inspection and Scopes

```
VS Code 请求: "当前帧的变量列表"
    │
DAP 服务器:
    ├── 查询当前暂停点的 IR 节点
    ├── 遍历当前 ScopeBoundary 内的变量绑定
    │   └── 每个绑定返回: (名称, 类型, 运行时值引用)
    └── 组装 VariablesResponse → VS Code
```

**Scope hierarchy**:

```
┌─ Globals ───────────────────────────┐
│  模块级绑定: 常量、类型别名、全局   │
├─ Locals ────────────────────────────┤
│  当前函数内可见的局部变量           │
│  ├── 参数 (函数参数)                │
│  └── 局部绑定 (let / 赋值)          │
├─ Captured ──────────────────────────┤
│  spawn 块 / 闭包捕获的外部变量      │
│  显示所有权状态: 已 move / ref 共享  │
└─────────────────────────────────────┘
```

**Engine differences**:

| Engine      | Obtaining Variable Values                                                                                                           |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Interpreter | Directly read the VM stack frames and heap. Every value has an explicit in-memory representation                                    |
| JIT         | Values in registers and on the stack → a "variable → register/stack slot" mapping table recorded during JIT compilation is required |
| LLVM        | DWARF `.debug_info` section → `DW_AT_location` → natively supported by LLDB                                                         |

**Special type display**: Types refined by compile-time predicates display information that is
valuable during debugging:

```
x: Positive(x)  →  显示 "Int (x > 0 = True)"
y: Sorted(y)    →  显示 "Array(Int) (排序保证)"
result: T       →  显示运行时的具体类型
```

### 4. Call Stack

```
DAP 请求: StackTrace
    │
返回:
┌──────────────────────────────────┐
│ #0  process_item()  file.yx:42  │  ← 当前暂停点
│     locals: item = "hello"       │
│     spawn 任务 ID: task-3        │
├──────────────────────────────────┤
│ #1  main()          file.yx:67  │  ← caller
│     locals: data = ["hello", ...]│
├──────────────────────────────────┤
│ #2  <entry>         file.yx:1   │  ← 根
└──────────────────────────────────┘
```

Each frame records the function signature, call location (source file + line number), local
variables (lazily evaluated), and spawn context (task ID).

The interpreter and JIT each maintain a linked list of frames. Retrieving frames is not free—but
debug mode does not aim for zero overhead.

### 5. Expression Evaluation (Watch / REPL)

Users can enter any YaoXiang expression at a breakpoint:

```
Watch: x + y         → 返回计算结果
Watch: items[2].name → 访问复杂结构
Watch: f(x)          → 调用函数（有副作用风险）
```

**Evaluation strategy**:

```
用户输入表达式
    │
├── 编译器前端解析表达式
├── 在当前帧上下文中做类型检查
├── 变量值从当前帧获取（只读引用）
├── 表达式作为独立微程序执行
│   └── 不允许修改外部变量
│   └── 不允许 spawn
│   └── 不允许 IO（或可选开启）
└── 返回结果值 → 原始帧状态完全不变
```

**The interpreter is inherently a sandbox**: Expression evaluation does not create a new sandbox—the
interpreter itself is the sandbox. Expression evaluation merely pushes a temporary frame, then
destroys it when finished. It shares the same VM as normal execution, but does not commit any side
effects.

**Function-call evaluation**: Allowed by default, but the user is warned that "this expression may
have side effects" and must confirm before execution.

**Engine differences**:

| Engine      | Expression Evaluation                                                                                       |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| Interpreter | Reuse the existing eval code path and inject the current frame environment                                  |
| JIT         | Temporarily compile the expression → link it to the current frame → execute it → discard the temporary code |
| LLVM        | Not supported—LLVM mode does not support interactive debugging                                              |

### 6. Concurrent Debugging

**Task-model visibility**:

The DAP `threads` concept maps to YaoXiang `spawn` tasks. Each task has its own linked list of stack
frames and execution state.

```
┌─ Threads ───────────────────────────┐
│  ● task-1  main()     file.yx:10   │ ← 当前聚焦
│  ▶ task-2  fetch()    file.yx:34   │ ← 运行中
│  ⏸ task-3  process()  file.yx:56   │ ← 断点暂停
│  ◼ task-4  write()    已结束         │
└─────────────────────────────────────┘
```

**Breakpoints in concurrent contexts**:

| Pause Mode           | Behavior                                                           | Use Cases                             |
| -------------------- | ------------------------------------------------------------------ | ------------------------------------- |
| `stop-all` (default) | One task hits the breakpoint → all tasks pause                     | Debugging data races and global state |
| `stop-this-only`     | Only the task that hit the breakpoint pauses; other tasks continue | Debugging independent task logic      |

**Stepping semantics for spawn blocks**:

```
spawn {          // Step Over → run the entire spawn block
    task_a()     // Step Into → enter task_a
    task_b()     // Runs in parallel; not affected by stepping individually
}
```

### 7. DAP Protocol Mapping

#### Phase One: Core Requests

| DAP Request         | YaoXiang Semantics                                                                     |
| ------------------- | -------------------------------------------------------------------------------------- |
| `initialize`        | Capability negotiation: support for breakpoints, stepping, variables, and stack frames |
| `launch` / `attach` | Launch/attach to a YaoXiang program (`--debug` uses attach mode)                       |
| `setBreakpoints`    | Set source-line breakpoints                                                            |
| `configurationDone` | Breakpoints are ready; begin execution                                                 |
| `threads`           | Return the list of all active spawn tasks                                              |
| `stackTrace`        | Return the stack frame list for the specified task                                     |
| `scopes`            | Return the variable scopes for the current frame                                       |
| `variables`         | Return the variable list for the specified scope                                       |
| `continue`          | Resume execution                                                                       |
| `next`              | Step Over                                                                              |
| `stepIn`            | Step Into                                                                              |
| `stepOut`           | Step Out                                                                               |
| `pause`             | Interrupt all tasks                                                                    |
| `evaluate`          | Evaluate an expression in the current frame                                            |
| `disconnect`        | End the debug session                                                                  |

#### Phase Two: Enhanced Requests

| DAP Request               | YaoXiang Semantics                                       |
| ------------------------- | -------------------------------------------------------- |
| `setFunctionBreakpoints`  | Function-name breakpoints                                |
| `setExceptionBreakpoints` | Pause on an error or panic                               |
| `dataBreakpointInfo`      | Data breakpoints (triggered when a variable is modified) |

## Implementation Strategy

### Phase Zero: Infrastructure (Prerequisite for All Phases)

**Goal**: The compiler frontend attaches debug metadata to the IR.

| Component      | Changes                                                                       |
| -------------- | ----------------------------------------------------------------------------- |
| IR definitions | Add metadata fields such as `SourceLocation`, `VarName`, and `TypeAnnotation` |
| Parser         | Record the source location of every AST node                                  |
| TypeChecker    | Attach type information to IR nodes                                           |
| Testing        | Verify that the IR dump contains location and variable information            |

**The runtime is not involved.**

**Implementation progress (2026-09-17)**:

| Deliverable       | Status   | Implementation Form                                                                                                                                                                                                                                                                                           |
| ----------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source locations  | Complete | All 76 `Instruction` variants carry a `span` field; the `span()` method deliberately has no catch-all arm, so a newly added variant that omits `span` causes a compilation failure. Location coverage is 40/41 instructions                                                                                   |
| Variable names    | Complete | `LocalSlot { name, ty, scope_depth }` is attached to `FunctionBody::Code::locals`; `register_local` generates the name in place at write time. Debug section v2 in `.42` carries the names, and v1 artifacts remain backward-compatible when read.                                                            |
| Global slot names | Complete | Debug section v3 in `.42` carries a "slot number → top-level binding name" table. Top-level bindings use `Operand::Global` and are not present in any function's local-name table; without this table, only numeric values can be reported, not variable names. v1/v2 artifacts are read with an empty table. |
| Type information  | Partial  | Slots already contain `ty`; standalone `TypeAnnotation` metadata has not been implemented.                                                                                                                                                                                                                    |
| dump visibility   | Complete | `dump` outputs `; <file>:<line>:<col>` for each instruction and lists `locals: 名字@槽位`                                                                                                                                                                                                                     |

The data format delivered by the table above integrates directly with Phase One: DAP breakpoint
resolution consumes `debug_map`, while the variables panel consumes `local_names` (names) and
`locals` (types).

### Phase One: Interpreter DAP MVP

**Goal**: `yaoxiang run --debug file.yx` can set breakpoints, step through execution, and inspect
variables.

| Component                         | Changes                                                                                                                                     |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| DAP server (new yx-core module)   | stdio transport layer, core request handling, and breakpoint manager (source line → IR node mapping)                                        |
| Runtime debugging trait (yx-core) | `DebugEngine` trait definition (pause, resume, step, get_frames, eval, get_variables)                                                       |
| Interpreter                       | Breakpoint checks in the execution loop, pause/resume mechanism, frame linked-list maintenance, and `InterpreterDebugEngine` implementation |
| CLI                               | `yaoxiang run --debug` argument                                                                                                             |

**Acceptance criteria**: For any `.yx` file under `tests/yaoxiang/`, a breakpoint can be set in VS
Code, Step Over can be performed, and variable values can be inspected.

### Phase Two: Advanced Debugging Capabilities

**Goal**: Expression evaluation, function breakpoints, concurrent debugging, and exception
breakpoints.

| Component                      | Changes                                                                                                            |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Expression evaluation engine   | Microprogram compilation (reusing parser + typechecker), temporary frame pushed onto the VM, side-effect isolation |
| Concurrent debugging           | Mapping spawn task lists, binding breakpoints to task IDs, stop-all / stop-this-only pause policies                |
| Function/exception breakpoints | Mapping `setFunctionBreakpoints` and `setExceptionBreakpoints`                                                     |
| VS Code extension              | Provide a default `launch.json` template                                                                           |

### Phase Three: JIT Debugging & LLVM DWARF

**Goal**: Enable the JIT engine to reuse DAP, and have LLVM emit DWARF for crash backtraces.

| Component | Changes                                                                                                                                                                   |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| JIT       | Implement the `DebugEngine` trait, generate a variable → register mapping table at compile time, maintain runtime frame linked lists, and temporarily compile expressions |
| LLVM      | IR debug metadata → LLVM `DILocation` / `DISubprogram` → DWARF (no interactive DAP)                                                                                       |

### Dependencies

```
阶段零（IR 元数据）
    ↓
阶段一（解释器 DAP MVP）  ← 从这里开始就能用了
    ↓
阶段二（高级能力）
    ↓
阶段三（JIT + LLVM DWARF）
```

### Risks

| Risk                                          | Mitigation                                                                                                            |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Complexity of the interpreter pause mechanism | Use a simple channel/signal instead of a complex state machine; pausing simply prevents fetching the next instruction |
| Type safety of expression evaluation          | Reuse the existing typechecker, read-only references, and do not commit side effects                                  |
| DAP protocol details                          | Refer to the debugpy / delve implementations; the protocol is mature                                                  |
| stop-all livelock during concurrent debugging | Timeout mechanism + forced pause                                                                                      |

## Trade-offs

### Advantages

- **One source**: Debug metadata is generated only once and shared by all three engines. There is no
  situation where "the interpreter's debug information is correct but LLVM's is wrong."
- **Zero intrusion**: `--debug` is a single argument, and behavior is completely unchanged when it
  is omitted.
- **DAP standard**: Integrate directly with the VS Code ecosystem without requiring a custom editor
  protocol or debugger UI.
- **Interpreter first**: Debugging naturally suits an interpreter—flexible, controllable, and with
  simple expression evaluation. Not supporting interactive debugging in LLVM mode is the most
  pragmatic choice.

### Disadvantages

- **Poor performance in debug mode**: The interpreter is much slower than the JIT or LLVM. But
  debugging does not need performance—nobody expects debug mode to run production workloads.
- **Limited LLVM debugging**: AOT compilation cannot support interactive debugging and can only be
  inspected with GDB/LLDB + DWARF. But this is the trade-off: interactive debugging is not expected
  to behave identically in LLVM mode in the first place.
- **Complex concurrent pausing**: Implementing stop-all semantics in the interpreter requires
  traversing all active tasks.

### Alternatives

| Alternative                                              | Why It Was Not Chosen                                                                                                                              |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Implement DAP separately in each of the three engines    | Three times the work and three sets of bugs. This violates "good taste."                                                                           |
| Use only DWARF without a custom DAP                      | The interpreter and JIT have no DWARF concept, and LLDB cannot enter the internals of the VM.                                                      |
| Build a command-line debugger modeled after Python's pdb | The VS Code experience is vastly superior to that of a command-line debugger.                                                                      |
| Put DAP in the LSP process                               | Their lifecycles are completely different—LSP follows the project, whereas DAP follows the debug session. Process isolation is a hard requirement. |

## Open Questions

- [ ] Should the expression syntax for conditional breakpoints be exactly the same as normal
      YaoXiang? (Recommendation: exactly the same, reusing the parser)
- [ ] Step Into behavior within a `spawn` block: When a user presses Step Into to enter a spawn
      block, which of the multiple parallel tasks should be shown? (Recommendation: pause on the
      first task that has been created.)
- [ ] VS Code extension: Should the debugging configuration be placed under the existing
      `vscode-extension/` directory or in a separate repository?

## References

- [RFC-024: Concurrency Model Based on spawn Blocks](../accepted/024-concurrency-model.md)
- [RFC-027: Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md)
- [RFC-028: JIT Compiler — Multi-Level Execution Engine Within the VM (Rejected)](../rejected/028-jit-compiler.md)
- [RFC-030: assert Assertion Mechanism](../accepted/030-assert-mechanism.md)
- [DAP Protocol Specification](https://microsoft.github.io/debug-adapter-protocol/)
- [debugpy — Python DAP Implementation Reference](https://github.com/microsoft/debugpy)
- [Delve — Go Debugger Reference](https://github.com/go-delve/delve)

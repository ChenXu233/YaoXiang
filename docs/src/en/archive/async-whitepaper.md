> **⚠️ Note: This document is outdated and is provided for reference only.**
>
> The content described in this document no longer applies. Please refer to the latest
> documentation.

# **"Spawn: A Seamless Asynchronous Concurrency Model Based on Lazy Evaluation" Technical Whitepaper**

## 🏛️ 1. Core Definition: The Spawn Model

The **spawn model** takes its inspiration from “All things arise together; I observe their return”
in the _Book of Changes_, Fu Hexagram. It is a concurrency paradigm for programming languages that
allows developers to describe logic using synchronous, sequential thinking, while the language
runtime automatically and efficiently executes its computation units concurrently, as if all things
were arising together, and ultimately coordinates them collectively.

### Core Design Philosophy: Default Laziness + `spawn` Type Marker

| Design Principle                          | Description                                                                                                                        |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| **Default Lazy Evaluation**               | All functions are lazy by default (similar to Haskell) and return `Lazy[T]`                                                        |
| **Core Count Configuration**              | A script header declaration of `// @cores: N` automatically enables parallelization                                                |
| **`spawn` Type Marker**                   | `-> T spawn` marks a function as strictly eligible for asynchronous and concurrent execution; all others are concurrent by default |
| **Hybrid Evaluation Mode**                | `@eager` (decorator, forces eager evaluation), `@auto` (decorator, maintains parallelism)                                          |
| **Automatic Eager Evaluation for `Void`** | Functions returning `Void` are evaluated eagerly automatically (side effects must execute)                                         |

### Three Core Principles

| Core Principle            | Explanation                                                                                                 |
| ------------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Synchronous Syntax**    | WYSIWYG sequential code with an execution flow that is exactly as written                                   |
| **Concurrency by Nature** | The runtime automatically extracts parallelism and discovers concurrency opportunities in data dependencies |
| **Unified Coordination**  | Results converge automatically when needed, ensuring logical correctness                                    |

**It achieves this goal through two fundamental shifts:**

1. **Transforming "control flow" into "data flow"**: A program is treated as a pure functional,
   lazy-evaluation data-flow graph
2. **Transforming "async contagion" into "dependency resolution"**: Asynchrony is no longer an
   effect of a function signature, but becomes a wait operation automatically performed by the
   runtime at data dependency points

---

## 2. Terminology: A Unified Concept Map

Around "spawn," we have built a clear and self-consistent terminology system that connects all
aspects of the design:

| Official Term         | Corresponding Syntax/Concept | Explanation                                                                                                                                    |
| --------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| **spawn function**    | `-> T spawn`                 | A return-type marker indicating that this is a computation unit strictly eligible to participate in concurrent spawn execution                 |
| **spawn block**       | `spawn { a(), b() }`         | An explicitly declared concurrency domain; tasks within the block execute concurrently in spawn fashion                                        |
| **spawn loop**        | `spawn for x in xs { ... }`  | A data-parallel paradigm in which the loop body executes in spawn fashion across all data elements                                             |
| **spawn value**       | `Async[T]` proxy type        | A "future value" currently being spawned; it is automatically awaited when used until its work completes                                       |
| **spawn graph**       | Lazy computation graph (DAG) | The stage where spawning occurs, describing dependencies and parallel relationships among all computation units                                |
| **spawn scheduler**   | Runtime task scheduler       | An intelligent hub that coordinates "all things" so that they spawn at the correct time                                                        |
| **Error Graph**       | Error Graph                  | A visualization of error-propagation paths in concurrent environments, similar to a call stack but showing error flow within the DAG           |
| **Resource Conflict** | Resource Conflict            | A conflict arising when multiple tasks access the same writable resource simultaneously; detected at compile time and automatically serialized |

> **Technical discussion example:** "Here, we use a spawn block to concurrently call two spawn
> functions, automatically obtaining their spawn values."

---

## 3. Three-Layer Concurrency Architecture: Progressive Transparency

### 3.1 Architecture Overview

The spawn model provides **three progressively deeper layers of concurrency abstraction**, allowing
developers at different skill levels to find an appropriate usage model:

| Layer  | Pattern                 | Syntax Marker  | Execution Model                   | Controllability | Use Cases                                            |
| ------ | ----------------------- | -------------- | --------------------------------- | --------------- | ---------------------------------------------------- |
| **L1** | `@blocking` Synchronous | `@blocking`    | Fully sequential execution        | Highest         | Debugging, beginner learning, critical code sections |
| **L2** | Explicit `spawn`        | `spawn`        | Developer-controlled concurrency  | Medium          | Intermediate users, fine-grained concurrency control |
| **L3** | Fully Transparent       | None (default) | Automatic optimal parallelization | Lowest          | Experts, automatic parallelization optimization      |

### 3.2 L1: `@blocking` Synchronous Mode

**Core characteristic**: Disables all concurrency optimization, performs fully sequential execution,
and makes debugging and understanding easier.

```yaoxiang
# L1: @blocking synchronous mode (annotation placed after the return type)
fetch_sync: (String) -> JSON @blocking = (url) => {
    HTTP.get(url).json()
}

main: () -> Void @blocking = () => {
    # Strict sequential execution, with no concurrency
    data1 = fetch_sync("https://api.example.com/data1")
    data2 = fetch_sync("https://api.example.com/data2")
    process(data1, data2)
}
```

### 3.3 L2: Explicit `spawn` Concurrency

**Core characteristic**: Developers explicitly mark concurrency-capable units, retaining
controllability while gaining the benefits of concurrency.

```yaoxiang
# L2: Explicit spawn concurrency
fetch_data: (String) -> JSON spawn = (url) => {
    HTTP.get(url).json()
}

process_users_and_posts: () -> Void spawn = () => {
    users = fetch_data("https://api.example.com/users")
    posts = fetch_data("https://api.example.com/posts")
    # users and posts execute in parallel automatically
    print(users.length.to_string())
    print(posts.length.to_string())
}

# Explicit concurrency block
compute_all: () -> (Int, Int, Int) spawn = () => {
    (a, b, c) = spawn {
        heavy_calc(1),
        heavy_calc(2),
        heavy_calc(3)
    }
    (a, b, c)
}
```

### 3.4 L3: Fully Transparent (Default)

**Core characteristic**: No markers are required; the compiler automatically analyzes dependencies
and generates an optimal parallel execution plan.

```yaoxiang
# L3: Fully transparent (default mode)
heavy_calc: (Int) -> Int = (n) => {
    fibonacci(n)
}

auto_parallel: (Int) -> Int = (n) => {
    # The system automatically analyzes: a, b, c have no dependencies and can run fully in parallel
    a = heavy_calc(1)
    b = heavy_calc(2)
    c = heavy_calc(3)
    a + b + c
}
```

### 3.5 Manual Control Annotations

| Annotation | Behavior                | Use Case                                   |
| ---------- | ----------------------- | ------------------------------------------ |
| `@eager`   | Forces eager evaluation | Computations that need an immediate result |

---

## 2. Core Concepts

### 2.1 Spawn Graph: The Stage Where All Things Spawn

Every program is transformed at compile time into a **directed acyclic computation graph (DAG)**,
which we call a **spawn graph**.

| Element      | Description                                                        |
| ------------ | ------------------------------------------------------------------ |
| **Node**     | Represents an expression computation unit                          |
| **Edge**     | Represents a data dependency (A → B means B depends on A's result) |
| **Laziness** | A node is evaluated only when its output is **genuinely needed**   |

### 2.2 Default Lazy Evaluation

All functions use a **lazy evaluation** strategy by default:

```yaoxiang
# Configure the number of parallel cores in the script header
# @cores: 4

# All functions use lazy evaluation by default (concurrent by default)
heavy_computation: (Int) -> Int = (x) => {
    # This function does not execute immediately
    # It executes only when the result is used
    fibonacci(x)
}

main: () -> Void = () => {
    # heavy_computation returns Int, whose type is Lazy[Int]
    result = heavy_computation(100)

    # Here, result is used in an addition, triggering evaluation
    # The system automatically finds the best time to execute in parallel
    total = result + heavy_computation(200)
}
```

### 2.3 Hybrid Evaluation Annotations (Decorator Style)

YaoXiang annotations are similar to Python decorators, and are used to modify the behavior of
functions or expressions:

| Annotation (Decorator) | Behavior                                                        |
| ---------------------- | --------------------------------------------------------------- |
| `@eager`               | **Decorator**: Forces eager evaluation and executes immediately |
| `@auto`                | **Decorator**: Maintains parallelism (default, may be omitted)  |

**Automatic eager evaluation rule for `Void`:** Functions returning `Void` are evaluated eagerly
automatically (without any annotation), because side effects must execute.

```yaoxiang
# @eager decorator: forces eager evaluation
heavy_computation: (Int) -> Int = (x) => {
    fibonacci(x)
}

# Functions returning Void are evaluated eagerly automatically (side-effect functions)
log: (String) -> Void = (message) => {
    print(message)
}

main: () -> Void = () => {
    # log executes eagerly automatically because it returns Void
    log("Processing started")

    # Use @eager to force eager evaluation
    @eager heavy_computation(100)
}
```

### 2.4 Spawn Value: The `Async[T]` Lazy Proxy Type

Any function whose return type is marked as `-> T spawn` immediately returns a value of type
`Async[T]`, which we call a **spawn value**.

```yaoxiang
# Spawn function: return type is marked as -> JSON spawn
# Indicates that this is a computation unit strictly eligible for spawn execution
fetch: (String) -> JSON spawn = (url) => {
    HTTP.get(url).json()
}

main: () -> Void = () => {
    # fetch returns the spawn value Async[JSON]
    # No additional syntax is needed when using it
    data = fetch("https://api.example.com")  # Async[JSON]

    # Here, data is automatically awaited and unwrapped as JSON
    print(data.name)  # As natural as synchronous code
}
```

#### Core Characteristics of Spawn Values

| Characteristic          | Description                                                                                                                            |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **Syntax Transparency** | `Async[T]` is a subtype of `T` in the type system and can be used anywhere `T` is expected                                             |
| **On-Demand Awaiting**  | When a concrete `T` value is required, such as for field access or arithmetic operations, the runtime automatically suspends and waits |
| **Error Propagation**   | Internally represented as `Result<T, E>`; errors propagate naturally along the data flow                                               |

### 2.7 Spawn Constructs: From "Modifier" to "Type Marker"

The `spawn` keyword is the only bridge connecting synchronous thinking with asynchronous
implementation, and has three layers of semantics:

| Syntax Form         | Official Term  | Semantics                                                                                                           | Runtime Behavior                                                                                                                                              |
| :------------------ | :------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`-> T spawn`**    | spawn function | A return-type marker indicating that this is a computation unit strictly eligible to participate in spawn execution | Its invocation returns `Async[T]`, marking the creation of a spawn graph node                                                                                 |
| **`spawn { ... }`** | spawn block    | An explicitly declared concurrency domain                                                                           | The runtime **aggressively** executes each expression in the block as an independent concurrent task and implicitly waits for all results when the block ends |
| **`spawn for`**     | spawn loop     | A data-parallel loop                                                                                                | Transforms the loop body into multiple parallel tasks, automatically performing data sharding, scheduling, and result collection                              |

---

## 3. How It Works: From Code to Execution

### 3.1 Compile Time: Building the Spawn Graph

```yaoxiang
# Spawn function definition: return type is marked as spawn
fetch: (String) -> String spawn = (url) => { ... }
parse: (String) -> Model spawn = (data) => { ... }

process: () -> Report = () => {
    # The compiler creates a spawn graph node here
    data_a = fetch("url1")  # Node A: Async[String]
    data_b = fetch("url2")  # Node B: Async[String]

    # Spawn block: explicit concurrency domain
    (model_a, model_b) = spawn {
        parse(data_a),  # Node C: depends on A
        parse(data_b)   # Node D: depends on B
    }

    # Final convergence node
    generate_report(model_a, model_b)  # Node E
}
```

**Compiler operations:**

1. Parse the source code and build the global spawn graph
2. Create a computation node for every expression
3. Analyze data dependencies and establish edge relationships
4. Mark subgraphs within `spawn { }` and `spawn for` blocks as **"Parallel Evaluation"**

### 4.2 Runtime: The Spawn Scheduler

An intelligent **spawn scheduler** that supports work stealing is responsible for executing the
spawn graph:

```rust
// Core logic of the spawn scheduler
impl FlowScheduler {
    fn execute_node(&self, node_id: NodeId) {
        let node = self.get_node(node_id);

        match &node.kind {
            NodeKind::AsyncCompute => {
                // Spawn function: submit to the coroutine pool
                self.submit_async(node_id);
            }
            NodeKind::ParallelBlock => {
                // Spawn block: aggressively execute all direct child nodes in parallel
                self.submit_parallel(node_id);
            }
            NodeKind::DataParallel { iterator, body } => {
                // Spawn loop: automatic sharding
                self.submit_data_parallel(node_id, iterator, body);
            }
            _ => { /* Execute synchronously */ }
        }
    }
}
```

#### Execution Flow

```
1. 为求值 [E]，需要 [C] 和 [D]
2. [C] 依赖 [A]，[D] 依赖 [B]
3. 并作调度器发现 [A] 与 [B] 无依赖 → 立即并行执行
4. [A]、[B] 完成后，由于并作块标记 → 立即并行执行 [C] 和 [D]
5. [C]、[D] 完成后，执行 [E]
```

**Key mechanisms:**

| Mechanism              | Description                                                                             |
| ---------------------- | --------------------------------------------------------------------------------------- |
| **Lazy Triggering**    | Execution starts from the request for the final result and traces dependencies backward |
| **Automatic Awaiting** | When it encounters `Async[T]`, it automatically suspends and executes other ready tasks |
| **Work Stealing**      | Threads steal tasks from other threads' queues, improving CPU utilization               |

---

## 4. Key Mechanisms in Detail

### 4.1 Side Effects and Evaluation Guarantees

Pure lazy evaluation may cause side effects, such as logging and writes, to never execute. The spawn
model uses **automatic inference based on the return type**:

| Rule           | Condition                                 | Behavior                                                        |
| -------------- | ----------------------------------------- | --------------------------------------------------------------- |
| **Rule One**   | A function returns `Void`                 | **Evaluated eagerly automatically** (side effects must execute) |
| **Rule Two**   | An expression uses the `@eager` decorator | **Forced eager evaluation**, regardless of return type          |
| **Rule Three** | A function returns a non-`Void` type      | **Lazy evaluation** by default                                  |

```yaoxiang
# Functions returning Void execute eagerly automatically (side effects)
log: (String) -> Void = (message) => {
    print(message)
}

# @eager decorator: forces eager evaluation
cache_compute: (Int) -> Int = (x) => {
    # Even when returning Int, it is forced to execute immediately
    expensive_calculation(x)
}

main: () -> Void = () => {
    # log executes eagerly automatically (returns Void)
    log("Processing started")

    # @eager forces eager evaluation
    @eager
    cache_compute(100)

    # Regular functions execute lazily (return Int)
    result = heavy_computation(200)  # Does not execute at this point
    print(result)  # Executes only here
}
```

### 4.2 Error Handling

#### Result Type Definition

```yaoxiang
# Standard Result type (unified constructor syntax)
type Result[T, E] = ok(T) | err(E)

# Custom error type
type ParseError = invalid_format | unexpected_eof | position(Int)

parse_config: (String) -> Result[Config, ParseError] = (content) => {
    if content.is_empty() {
        err(invalid_format)
    } else {
        ok(parse(content))
    }
}
```

#### Error Propagation Syntax

A Rust-style `?` operator is used to implement transparent error propagation:

```yaoxiang
# Rust-style ? operator
process() -> Result[Data, Error] = {
    data = fetch_data()?      # Automatically awaits and checks for errors
    processed = transform(data)?
    save(processed)?          # Errors propagate upward automatically
}

# Pattern matching for error handling
handle_result: (Result[Int, Error]) -> String = (result) => {
    match result {
        ok(value) => "Success: " + value.to_string()
        err(e) => match e {
            network_error => "Network failed"
            parse_error => "Parse failed"
            _ => "Unknown error"
        }
    }
}
```

#### Error Graph Visualization

The error graph resembles a call stack, but shows the error-propagation path within the DAG:

```
┌─────────────────────────────────────────────────────────────┐
│ Error: Division by zero                                     │
├─────────────────────────────────────────────────────────────┤
│ Error Graph:                                                │
│                                                             │
│   main()                                                   │
│     │                                                       │
│     ├──► calculate()                                        │
│     │         │                                             │
│     │         └──► divide(100, 0)  ✗ [Division by zero]     │
│     │                                                       │
│     └──► fallback()  ✓                                      │
│                                                             │
│ 因果链: main → calculate → divide                           │
│ 捕获位置: calculate (第42行)                                │
└─────────────────────────────────────────────────────────────┘
```

#### Error Handling Best Practices

```yaoxiang
# Combine multiple operations that may fail
batch_process: ([String]) -> Result[[String], Error] = (items) => {
    results = items.map(item => {
        process_item(item)?
    })
    ok(results)
}

# with? syntactic sugar (future feature)
validate_user: (User) -> Result[ValidatedUser, ValidationError] = (user) => {
    name = user.name.with?(validate_name)?
    email = user.email.with?(validate_email)?
    ok(ValidatedUser(name, email))
}
```

### 4.3 Pure Functions and `@blocking` Synchronous Guarantees

**Core insight: pure functions never block!**

Because:

- Pure functions perform no I/O and involve only CPU computation
- No matter how long the computation takes, it does not block the scheduler and only consumes CPU
  time

**Execution strategy:**

| Function Type                       | Execution Strategy                             | Blocks?             |
| ----------------------------------- | ---------------------------------------------- | ------------------- |
| Pure function (no I/O)              | Synchronous execution                          | No (CPU usage only) |
| Async function (returns `Async[T]`) | Asynchronous execution                         | No                  |
| `@blocking` annotated function      | Synchronous execution with internal scheduling | No                  |

**`@blocking` annotation: synchronous execution guarantee**

The `@blocking` annotation guarantees that a function executes synchronously:

- The result is ready when the function returns
- Any asynchronous calls inside are scheduled and completed internally
- It is suitable for scenarios that require synchronous semantics but may internally contain
  asynchronous operations

```yaoxiang
# @blocking: execute synchronously; return only after internal async scheduling completes
heavy_compute: (List[Int]) -> Int = (data) => {
    # There may be asynchronous operations inside, but they complete before returning
    processed = data.map(x => async_transform(x))
    processed.sum()
}

# Regular async function: returns Async[T]
fetch_user: (Int) -> Async[User] = (id) => {
    database.query("SELECT * FROM users WHERE id = ?", id)
}

# Pure function: automatically synchronous (no I/O)
factorial: (Int) -> Int = (n) => {
    if n <= 1 then 1 else n * factorial(n - 1)
}

main: () -> Void = () => {
    # @blocking function: synchronous execution
    result = heavy_compute([1, 2, 3, 4, 5])  # Returns the result immediately
    print(result)  # 15

    # Async function: returns Async[User]
    user = fetch_user(123)  # Async[User]
    print(user.name)  # Automatically awaits and unwraps
}
```

**Runtime strategy:**

```rust
fn execute_function(node: &DAGNode) {
    match node.execution_mode {
        ExecutionMode::Pure => {
            // Pure function: execute synchronously
            node.execute();
        }
        ExecutionMode::Async => {
            // Async function: submit to the async scheduler
            async_runtime.submit(node);
        }
        ExecutionMode::Blocking => {
            // @blocking function: execute synchronously and schedule async operations internally
            execute_blocking(node);
        }
    }
}

fn execute_blocking(node: &DAGNode) {
    // Execute the function body
    let result = node.execute_body();

    // Collect all internal async operations
    let internal_async_ops = collect_async_ops(node);

    // Wait for all internal async operations to complete
    if !internal_async_ops.is_empty() {
        async_runtime.wait_all(internal_async_ops);
    }

    // Return the result
    result
}
```

**Design advantages:**

- **Simplicity**: No complex effect system is required
- **Flexibility**: `@blocking` is optional and is used when synchronous semantics are needed
- **Efficiency**: Pure functions execute synchronously automatically
- **Safety**: The main scheduler never blocks

### 4.4 Resource Conflict Detection

Resource access patterns are analyzed at compile time, and conflicting operations are automatically
serialized:

```
资源冲突规则矩阵：
╔═══════════╦══════════╦══════════╗
║   访问    ║   读     ║    写    ║
╠═══════════╬══════════╬══════════╣
║   读      ║  可并行  ║  串行化  ║
║   写      ║  串行化  ║  串行化  ║
╚═══════════╩══════════╩══════════╝
```

**Compile-time analysis example:**

```rust
// Analyze resource access at compile time
struct ResourceAccess {
    reads: Set<ResourceId>,   // Resources read
    writes: Set<ResourceId>,  // Resources written
}

// Example
file1 = open("a.txt")  // Resource 1: read
file2 = open("b.txt")  // Resource 2: read
// A read of file1 and a read of file2 → can run in parallel

file3 = open("c.txt")  // Resource 3: write
// A read of file1 and a write to file3 → serialized
// A read of file2 and a write to file3 → serialized
```

**Code example:**

```yaoxiang
# The compiler automatically detects conflicting operations and serializes them
process_files: () -> Void = () => {
    file_a = open("a.txt")  # Resource 1: read
    file_b = open("b.txt")  # Resource 2: read
    # Both file_a and file_b are read-only → can run in parallel

    file_c = open("c.txt")  # Resource 3: write
    # A read of file_a and a write to file_c → serialized
    # A read of file_b and a write to file_c → serialized
}

# Multiple write operations are automatically serialized
write_logs: () -> Void = () => {
    log1 = open_log("log1.txt")  # Resource 1: write
    log2 = open_log("log2.txt")  # Resource 2: write
    # log1 and log2 are different resources → can run in parallel
}
```

### 4.5 Parallel Race Control: Type-System Guarantees for Atomicity

**Core idea: Use the type system to mark data accessed concurrently, allowing the compiler to verify
synchronization correctness.**

**Type marker system:**

| Type        | Semantics               | Concurrency Safety          | Description                                                       |
| ----------- | ----------------------- | --------------------------- | ----------------------------------------------------------------- |
| `T`         | Immutable data          | ✅ Safe                     | Default type; multiple tasks can read without races               |
| `Ref[T]`    | Mutable reference       | ⚠️ Synchronization required | Marked as concurrently modifiable; the compiler checks lock usage |
| `Atomic[T]` | Atomic type             | ✅ Safe                     | Low-level atomic operations with lock-free concurrency            |
| `Mutex[T]`  | Mutex wrapper           | ✅ Safe                     | Automatically locks and unlocks, with compile-time guarantees     |
| `RwLock[T]` | Read-write lock wrapper | ✅ Safe                     | Optimized for read-heavy, write-light scenarios                   |

**Type-safety guarantees:**

```yaoxiang
# Immutable by default—naturally race-free
data: List[Int] = [1, 2, 3, 4, 5]
spawn for x in data { process(x) }  # ✅ Safe: read-only with no races

# Mutable reference—synchronization required
counter: Ref[Int] = Ref.new(0)

# Incorrect example: accessing a Ref without a lock (compile error)
spawn for i in 1..10 {
    # ❌ Compile error: Ref must be accessed through a synchronization primitive
    counter.value = counter.value + i
}

# Correct example: use with syntactic sugar to acquire the lock automatically
spawn for i in 1..10 {
    # ✅ The with block automatically acquires and releases the lock
    with counter.lock() {
        counter.value = counter.value + i
    }
}

# Atomic type—lock-free concurrency
atomic_counter: Atomic[Int] = Atomic.new(0)
spawn for i in 1..10 {
    # ✅ Atomic operation, safe without locks
    atomic_counter.fetch_add(i)
}
```

**`Mutex[T]` type—compile-time lock guarantees:**

```yaoxiang
# Create data wrapped in a mutex
shared_state: Mutex[Map[String, Int]] = Mutex.new(Map.empty())

# Use with syntactic sugar (similar to Go's defer)
main: () -> Void = () => {
    spawn for i in 1..100 {
        # with automatically acquires the lock and releases it when the block ends
        with shared_state.lock() {
            # Critical section: protected by the Mutex
            current = shared_state.get("count").or(0)
            shared_state.set("count", current + 1)
        }
    }

    # Wait for all tasks to complete
    print(shared_state.get("count"))  # 100
}
```

**Type inference and lock checking:**

```rust
// The compiler checks at compile time
fn compile_check_locks(func: &Function) {
    for node in func.nodes {
        match node {
            NodeKind::ReadRef(ref_var) => {
                // Check whether it is within the lock's protected scope
                if !is_inside_lock_guard(ref_var) {
                    compile_error!("Ref 访问必须在 lock() 保护范围内");
                }
            }
            NodeKind::WriteRef(ref_var, _) => {
                // Double-check: lock + sole writer
                if !is_inside_lock_guard(ref_var) {
                    compile_error!("Ref 修改必须在 lock() 保护范围内");
                }
                if has_multiple_writers(func, ref_var) {
                    compile_error!("Mutex[T] 只能有一个写入者，需用 RwLock[T]");
                }
            }
            _ => {}
        }
    }
}
```

**Design advantages:**

| Advantage                 | Description                                                                    |
| ------------------------- | ------------------------------------------------------------------------------ |
| **Compile-Time Checking** | Missing locks are caught at compile time rather than causing runtime deadlocks |
| **Zero Runtime Overhead** | `Mutex` wrappers incur no overhead when there are no conflicts                 |
| **Concise Syntax**        | The `with lock() { ... }` syntactic sugar automatically manages the lifecycle  |
| **Type Safety**           | Misusing `Ref` instead of `Atomic` produces a type-level error                 |

---

## 5. Summary of Advantages

| Advantage                        | Description                                                                                                                                                                                          |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Zero Contagion**               | Async code and synchronous code have no differences in syntax or type signatures, completely eliminating "async/await" contagion                                                                     |
| **High-Performance Parallelism** | Combining the lazy spawn graph with explicit `spawn` markers allows the runtime to discover parallelism automatically while giving programmers an explicit tool for extreme performance optimization |
| **Simple Mental Model**          | Developers only need to focus on data flow and business logic, without understanding complex concurrency primitives and callbacks                                                                    |
| **Easy Refactoring**             | Switching between sequential and concurrent logic is extremely inexpensive, requiring only adding or removing a `spawn {}` wrapper                                                                   |
| **Intuitive Terminology**        | "spawn function," "spawn block," and "spawn value" make technical discussions extremely intuitive                                                                                                    |

---

## 6. Implementation Considerations

### 6.1 Compiler

- [ ] Implement data-flow analysis and construct the spawn graph
- [ ] Implement parsing and type inference for `spawn` return-type markers
- [ ] Desugar `spawn {}` and `spawn for` into runtime concurrency primitives
- [ ] Support annotations (`@eager`, `@blocking`)
- [ ] Implement automatic eager evaluation for `Void` return types
- [ ] Implement resource conflict detection
- [ ] Implement `Send`/`Sync` type constraint checks

### 6.2 Runtime

- [ ] Implement a spawn scheduler that supports work stealing
- [ ] Implement task scheduling that is aware of computation-graph dependencies
- [ ] Implement automatic unwrapping for the `Async[T]` type
- [ ] Implement automatic eager execution of `Void` functions
- [ ] Implement error-graph generation and propagation
- [ ] Implement resource-access serialization

### 6.3 Debugging Tools ⚠️ REQUIRED

A **computation-graph visual debugger** is essential for understanding the behavior of complex
programs:

| Feature                                   | Description                                                           |
| ----------------------------------------- | --------------------------------------------------------------------- |
| **Node State Visualization**              | Observe the Pending/Running/Completed state of every computation node |
| **Dependency Display**                    | Show data-dependency edges between nodes                              |
| **Task Flow Tracing**                     | Observe how tasks move between threads                                |
| **Performance Bottleneck Identification** | Identify long chains and hotspot nodes                                |
| **Error Graph Visualization**             | Display error-propagation paths in concurrent environments            |

---

## 7. Code Examples

### 7.1 Basic Spawn Function

```yaoxiang
use std.net

# Spawn function definition: return type is marked as spawn
fetch_user: (Int) -> User spawn = (id) => {
    response = net.HTTP.get("/users/" + id.to_string())
    response.json()
}

fetch_posts: (Int) -> List[Post] spawn = (user_id) => {
    response = net.HTTP.get("/users/" + user_id.to_string() + "/posts")
    response.json()
}

main: () -> Void = () => {
    # Automatically executed in parallel (no dependencies)
    user = fetch_user(123)      # Async[User]
    posts = fetch_posts(123)    # Async[List[Post]]

    # Automatically awaited and unwrapped here
    print(user.name)            # As natural as synchronous code
    print(posts.length)
}
```

### 7.2 Spawn Block

```yaoxiang
fetch: (String) -> JSON spawn = (url) => { ... }
parse: (JSON) -> Model spawn = (json) => { ... }

parallel_fetch: () -> (Model, Model) = () => {
    # Spawn block: explicit concurrency domain
    (model_a, model_b) = spawn {
        parse(fetch("https://api1.com/data")),
        parse(fetch("https://api2.com/data"))
    }
    # Models a and b are both ready here
    (model_a, model_b)
}
```

### 7.3 Spawn Loop

```yaoxiang
process_item: (Item) -> Result[Processed, Error] spawn = (item) => { ... }

batch_process: (List[Item]) -> List[Result[Processed, Error]] = (items) => {
    # Spawn loop: data parallelism
    results = [spawn for item in items {
        process_item(item)
    }]
    # results is a List here, containing all processing results
    results
}
```

---

> _"All things arise together; I observe their return."_ — _Book of Changes · Fu Hexagram_
>
> The spawn model combines the declarative elegance of lazy evaluation with the demands of
> high-performance concurrency, aiming to provide systems programming with a new paradigm that is
> both safe and highly expressive.

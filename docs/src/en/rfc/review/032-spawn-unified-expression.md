---
title: 'RFC-032: Unified spawn Expression Modifier — Eliminating the spawn for Special Case'
status: 'Under Review'
author: 'Chen Xu'
created: '2026-06-16'
updated: '2026-10-14'
issue: '#98'
---

# RFC-032: Unified `spawn` Expression Modifier

> **This document defines the syntax and AST/IR refactoring of `spawn`.** Runtime behavioral
> semantics (task decomposition granularity, ownership, scope, error propagation, resource types,
> and nesting) are described in
> [RFC-024: Concurrency Model Based on spawn](../accepted/024-concurrency-model.md).
>
> The two RFCs jointly define `spawn`—RFC-024 answers "what to do", while RFC-032 answers "how to
> represent it".

> **Core insight:** `spawn` should not modify only `{}` blocks. It can modify **any expression**.
> `spawn for` is not special syntax—it is simply the natural combination of `spawn` and a `for`
> expression.

## Summary

Extend `spawn` from `spawn { }` (which modifies only blocks) to `spawn <expr>` (which modifies any
expression). `Expr::SpawnFor` is removed from the AST and naturally replaced by
`Expr::Spawn { body: Expr::For { .. } }`. This RFC only performs AST/IR/Parser cleanup and does not
involve any type system changes.

> **The computation structure type (`MonoType` extension) is deferred to a standalone RFC.** After
> this RFC removes the `SpawnFor` special case, integrating `spawn` into the proof pipeline requires
> type-system-aware computation structures—a general mechanism that is not limited to spawn and
> therefore merits an independent design.

## Motivation

### Why is this change needed?

The current `spawn for x in items { body }` is a standalone keyword combination, with
`Expr::SpawnFor` dedicated to representing it in the AST. This breaks the orthogonality of the
language:

1. **Syntactic inconsistency:** `spawn` can modify only `{}` blocks, with `spawn for` as a
   hard-coded exception
2. **Missing orthogonality:** combinations such as `spawn while` and `spawn if` cannot be expressed
   naturally

### Current problems

```rust
// Two spawn variants in the AST
Spawn { body: Box<Block>, span: Span },         // spawn { ... }
SpawnFor { var, var_mut, iterable, body, span },  // spawn for x in items { ... }
```

## Proposal

### Core design

`spawn <expr>`: `spawn` modifies any expression. The shape of the expression determines how the DAG
decomposes tasks.

### User mental model

`spawn` = "run this expression concurrently." The shape of the expression determines how it is
split:

| Expression shape                | Concurrency behavior                                  |
| ------------------------------- | ----------------------------------------------------- |
| `spawn { a, b, c }`             | `a`, `b`, and `c` run independently in parallel       |
| `spawn for x in items { f(x) }` | N iterations run independently in parallel            |
| `spawn while cond { step() }`   | Each iteration is an independent task                 |
| `spawn if c { a } else { b }`   | The selected branch as a whole forms the spawn domain |
| `spawn call(x)`                 | The call itself is one task                           |
| `spawn 42`                      | A single task                                         |

The compiler performs DAG analysis to determine dependencies, and the runtime schedules according to
the GMP model—independent tasks are placed into a work queue, where workers pick them up. The
overall operation blocks synchronously until all tasks complete.

**Difference from Go:** Go's `go` is "fire and forget", whereas YaoXiang's `spawn` is "split it up
and execute it in parallel, then wait until everything is finished before continuing".

### Control-flow orthogonality

| Combination                     | Semantics                                                      | Difference                                                         |
| ------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------ |
| `spawn for x in items { body }` | Data parallelism: each iteration = one independent task        | Dependencies across iterations are analyzed by the DAG             |
| `for x in items spawn { body }` | Each iteration creates a spawn domain                          | No cross-iteration analysis                                        |
| `spawn while cond { body }`     | Conditional parallelism: each iteration = one independent task | Inter-iteration dependencies are guaranteed by the condition       |
| `while cond spawn { body }`     | Each iteration creates a spawn domain                          | Semantics differ from the above, but no special handling is needed |
| `spawn if c { a } else { b }`   | The entire if-else is one spawn domain                         | The branch is selected at execution time                           |
| `if c spawn { a } else { b }`   | Only one branch spawns                                         | `spawn` is nested within the if expression                         |

### Eliminated complexity

- ❌ `Expr::SpawnFor` is removed from the AST
- ❌ `SpawnForAnalysis` is removed from DAG analysis
- ❌ `spawn for` is no longer specially handled in the Parser as a combination keyword
- ❌ The standalone ir_gen lowering path `generate_spawn_for_expr_ir` is removed (and merged into
  the unified `Spawn` translation path)

## Detailed design

### 1. AST layer

**Before:**

```rust
Spawn { body: Box<Block>, span: Span },         // spawn { ... }
SpawnFor { var, var_mut, iterable, body, span },  // spawn for x in items { ... }
```

**After:**

```rust
Spawn { body: Box<Expr>, span: Span },           // spawn <any expression>
```

`Expr::SpawnFor` is removed. The AST representation of `spawn for x in items { body }` is:

```rust
Expr::Spawn {
    body: Box::new(Expr::For {
        var: "x",
        iterable: items,
        body: body_block,
        ..
    })
}
```

**IF special case:**

| Form                             | AST structure                                       |
| -------------------------------- | --------------------------------------------------- |
| `spawn if cond { a } else { b }` | `Spawn { body: Expr::If { ... } }`                  |
| `if cond spawn { a } else { b }` | `Expr::If { then: Spawn { body: {a} }, else: {b} }` |

The two have different semantics, but both are natural compositions and require no special rules.

### 2. Parser layer

`spawn` has the lowest binding precedence (the same as `return`) and consumes the entire following
expression:

```
spawn a + b        →  spawn (a + b)         ≠  (spawn a) + b
spawn f(x).y       →  spawn (f(x).y)
```

Parser change: in `pratt/nud.rs`, `spawn` no longer requires `{`; instead, it invokes general
expression parsing:

```
token spawn → parse_expr(min_precedence) → Expr::Spawn { body: expr }
```

`spawn for` is no longer handled as a combination keyword—`for` is handled by the general expression
parser to produce `Expr::For`, and `spawn` is responsible only for wrapping it.

### 3. DAG analysis layer

The two current entry points are merged into one:

```rust
/// Unified entry point: dispatch based on the kind of body expression
fn analyze_spawn_expr(body: &Expr, ...) -> SpawnAnalysis {
    match body {
        Expr::Block(block)       => analyze_block_tasks(block, ...),
        Expr::For { .. }         => analyze_iter_tasks(IterKind::For, body, ...),
        Expr::While { .. }       => analyze_iter_tasks(IterKind::While, body, ...),
        Expr::If { .. }          => analyze_if_task(body, ...),
        _                        => single_task(body, ...),
    }
}
```

**Unified result structure:**

```rust
struct SpawnAnalysis {
    source: TaskSource,
    plan: ExecutionPlan,
}

enum TaskSource {
    /// spawn { a, b, c } — N direct child expressions known at compile time
    Explicit(Vec<TaskInfo>),
    /// spawn for/while — N tasks produced by runtime iteration
    Iterate {
        kind: IterKind,
        iter_var: String,
        iterable: Option<Expr>,      // present for, absent for while
        condition: Option<Expr>,     // present for while, absent for for
        body: Block,
        reads: HashSet<String>,
        writes: HashSet<String>,
        resource_vars: HashSet<String>,
    },
}

enum IterKind { For, While }
```

The `SpawnForAnalysis` struct is removed.

| Body kind            | How it is decomposed into tasks              |
| -------------------- | -------------------------------------------- |
| `Expr::Block`        | Direct child expressions → task list         |
| `Expr::For`          | Each iteration → one task (data parallelism) |
| `Expr::While`        | Each iteration → one task                    |
| `Expr::If`           | Selected branch as a whole → one task        |
| `Expr::Call` / other | The expression itself → one task             |

After DAG analysis is complete, the runtime schedules according to the GMP model—independent tasks
are placed into a work queue, where workers pick them up.

### 4. IR / Codegen layer

**Fact correction (2026-10-14):** The IR instruction layer (`middle/core/ir.rs`) never had a
`SpawnFor` variant; it has only `Instruction::Spawn`(:330) and `Instruction::SpawnFromList`(:340),
and **both remain unchanged**. The dual paths exist in the ir_gen translation layer:
`Expr::SpawnFor` → `generate_spawn_for_expr_ir`(:8605) and `Expr::Spawn` →
`generate_spawn_expr_ir`(:8624). This RFC merges the two translation paths and dispatches uniformly
based on `SpawnAnalysis.source` to generate the `Instruction::Spawn` series.

HIR → IR translation generates runtime calls based on `SpawnAnalysis.source`:

- `TaskSource::Explicit(tasks)` → a task list known at compile time
- `TaskSource::Iterate { .. }` → runtime expansion (compiler-driven, similar to par_iter but with
  zero cost)

### 5. Placement layer

The two current branches are merged into one:

```rust
// Before
Expr::Spawn { body, .. } => self.check_block(body),
Expr::SpawnFor { body, iterable, .. } => {
    self.check_expr(iterable);
    self.check_block(body);
}

// After
Expr::Spawn { body, .. } => self.check_expr(body),   // body is an Expr; recursion is sufficient
```

### 6. Backward compatibility

The semantics of existing `spawn for` code remain unchanged. The Parser automatically parses
`spawn for x in items { body }` as `Expr::Spawn { body: Expr::For }`. The internal representation
changes, but user-visible behavior remains unchanged.

The new syntax naturally supports:

```yx
spawn while has_next() {
    item = next()
    process(item)
}

spawn if use_cache {
    load_from_cache(key)
} else {
    fetch(key)
}
```

**Single-task spawn warning:** When modifying a single expression, such as `spawn call(x)` or
`spawn 42`, DAG analysis produces a compiler warning: "Applying spawn to a single expression has no
concurrency effect". The syntax is valid, but it reminds users to verify their intent.

## Trade-offs

### Advantages

1. **Syntactic orthogonality:** `spawn` + any control flow = a natural concurrent composition
2. **Elimination of special cases:** `Expr::SpawnFor` and its related special-case code are removed
3. **Extensibility:** New control-flow structures automatically compose with `spawn`, with no need
   to modify the spawn logic

### Disadvantages

1. **Breaking change:** The internal AST representation changes, requiring all 13 source files that
   consume `Expr::SpawnFor` to be updated (the list is given under “Impact Scope”); IR snapshots
   must be regenerated in the same commit
2. **Proof pipeline adaptation:** After `SpawnFor` is removed, the proof pipeline dispatches through
   the AST (`match body { Expr::For => ..., Expr::While => ... }`)—this adaptation is handled within
   the scope of this RFC through the unified DAG entry point

## Alternatives

| Solution                                                                                    | Why it was not selected                                                                                                     |
| ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Keep `spawn for` as standalone syntax                                                       | Breaks orthogonality and becomes the language's only special keyword combination                                            |
| Let `spawn` modify only `{}` and use the standard library's `par_iter` for data parallelism | Pushes a core language capability down into the library, losing compiler-level DAG analysis and resource conflict detection |

## Computation structure types (deferred to a standalone RFC)

After this RFC removes `SpawnFor`, integrating `spawn` into the proof pipeline presents an
architectural challenge: the proof pipeline operates at the type layer and must know the computation
structure inside spawn (For/While/Block/If/Call) to select the correct proof strategy. The current
proof pipeline dispatches through the AST, but the long-term direction is to encode computation
structures as `MonoType` variants (`Block`/`ForExpr`/`WhileExpr`/`IfExpr`/`Call`/`Spawn`), allowing
the pipeline to operate entirely at the type layer.

This is a weakened, practical version of
[RFC-019: Typed Homoiconicity](../deprecated/019-typed-homoiconicity.md)—compiler-provided
computation structures enter the type system, but user-defined syntax is not exposed. The
theoretical foundation is ECMTT (Contextual Modal Types for Algebraic Effects and Handlers, ICFP
2021): `Spawn<T>` corresponds to the modal operator `□`, and the proof pipeline corresponds to the
handler.

This mechanism is not limited to spawn—future effects (pure computation, IO, and fallible
operations) can all enter the type system through the same pattern. spawn is the first consumer, not
the only consumer.

> **A standalone RFC will define:** the complete semantics of the six MonoType variants, the
> type-checker adaptation strategy, a unified interface for proof-pipeline dispatch by type, and the
> integration plan with RFC-027.

## Implementation strategy

### Phase breakdown

1. **AST + Parser:** `Spawn { body: Box<Expr> }`; remove `SpawnFor`
2. **Unified DAG analysis:** Merge the entry points and unify the `TaskSource` enum. Single-task
   spawn (`spawn call(x)`, `spawn 42`) produces a compiler warning
3. **IR / Codegen adaptation:** Remove `Ir::SpawnFor` and unify the handling path
4. **Placement simplification:** Remove the `SpawnFor` branch
5. **Test validation:** All existing `spawn for` tests pass

### Impact scope

| File/directory                                     | Change                                                                                               |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `frontend/core/parser/ast.rs`                      | Change the `Spawn` body to `Box<Expr>` and remove `SpawnFor` (79/:1070)                              |
| `frontend/core/parser/pratt/nud.rs`                | Remove `parse_spawn_for` (154); change `spawn` to general expression parsing                         |
| `frontend/core/parser/pratt/mod.rs`                | Remove the `SpawnFor` branch from the span helper (52)                                               |
| `frontend/core/spawn/analysis.rs`                  | Unify the entry point; remove `SpawnForAnalysis` (46) and merge `TaskSource`                         |
| `frontend/core/spawn/placement.rs`                 | Remove the `SpawnFor` branch (218)                                                                   |
| `frontend/core/typecheck/checker.rs`               | Change the `For \| SpawnFor` combined arm to a single `For` (4812)                                   |
| `frontend/core/typecheck/passes/dead_code.rs`      | Remove the `SpawnFor` branch (325)                                                                   |
| `frontend/core/typecheck/inference/expressions.rs` | Remove the `SpawnFor` branch (3950)                                                                  |
| `frontend/core/typecheck/inference/existential.rs` | Remove the `SpawnFor` branch from the span helper (60)                                               |
| `frontend/core/typecheck/layers/ownership.rs`      | Remove the `SpawnFor` branch (1271, :2291)                                                           |
| `frontend/core/typecheck/layers/termination.rs`    | Change the `For \| SpawnFor` combined arm to a single `For` (1994)                                   |
| `middle/core/ir_gen.rs`                            | Merge `generate_spawn_for_expr_ir` (8605); remove branches at :4638/:5418                            |
| `middle/core/ir.rs`                                | **Unchanged**—the instruction layer never had `SpawnFor`; retain `Spawn`(:330)/`SpawnFromList`(:340) |
| `formatter/handlers/expr.rs`                       | Remove the `SpawnFor` formatting branch (186); `spawn for` is composed from `Spawn`+`For`            |
| `tests/yaoxiang/04-concurrency/spawn_for.yx`       | Semantics remain unchanged; validation passes                                                        |
| IR snapshots `src/middle/core/tests/snapshots/`    | Related expression IR shapes change; **regenerate in the same commit** (AGENTS.md red line)          |

### Dependencies

- RFC-024 (spawn block concurrency model)—this RFC is its orthogonality extension
- RFC-010 (unified type syntax)—the foundation for syntactic unification

## Design decision record

| Decision                       | Decision                                                                         | Reason                                                                                                                    | Date       |
| ------------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Scope of the spawn modifier    | Any expression                                                                   | Eliminates the `spawn for` special case                                                                                   | 2026-06-16 |
| `spawn while` support          | Supported                                                                        | Orthogonal syntax with low implementation cost. The proof pipeline may reject use cases with cross-iteration dependencies | 2026-06-16 |
| `spawn if` semantics           | Modifies the entire if-else                                                      | Distinguishes it from `if spawn { }`                                                                                      | 2026-06-16 |
| Spawn binding precedence       | Lowest (the same as return)                                                      | Consumes the entire following expression                                                                                  | 2026-06-16 |
| DAG treatment of for internals | Do not expand child expressions inside for                                       | The direct-child-expression rule remains unchanged; the for expression as a whole is a single task source                 | 2026-06-16 |
| Single-task spawn warning      | `spawn call(x)` / `spawn 42` produce a compiler warning                          | No concurrency effect; reminds users to verify their intent                                                               | 2026-08-19 |
| Computation structure types    | Deferred to a standalone RFC                                                     | A general mechanism that is not limited to spawn. ECMTT provides the theoretical foundation                               | 2026-08-19 |
| IR-layer fact correction       | The instruction layer has no `SpawnFor`; the ir_gen translation paths are merged | `ir.rs` contains only `Spawn`/`SpawnFromList`; the original statement was incorrect                                       | 2026-10-14 |

---

## References

- [RFC-024: Concurrency Model Based on spawn Blocks](../accepted/024-concurrency-model.md)
- [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md)
- [ECMTT: Contextual Modal Types for Algebraic Effects and Handlers (ICFP 2021)](https://arxiv.org/abs/2103.02976)
  — The theoretical foundation for computation structure types
- [Concurrency Model Specification](../../reference/language-spec/concurrency.md)

---

## Lifecycle and disposition

| Status           | Location                  | Description               |
| ---------------- | ------------------------- | ------------------------- |
| **Under Review** | `docs/design/rfc/review/` | Open community discussion |

---
title: 'RFC-009a: Token Lifetime Analysis—A Hoare-Proof-Pipeline-Based Approach'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-13'
updated: '2026-12-18 (borrow provenance, task scope, and fail-closed wiring)'
group: 'rfc-009'

issue: '#129, #640'

impl: 'partial'
---

# RFC-009a: Token Lifetime Analysis—A Hoare-Proof-Pipeline-Based Approach

> **Parent RFC**: [RFC-009: Ownership Model Design](009-ownership-model.md)
>
> **Dependencies**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)
>
> **Prerequisites**: RFC-027 has been accepted. All mechanisms in this RFC (proof pipeline, SMT
> fallback, path-condition collection) depend on the implementation of RFC-027.
>
> **Implementation status**: The joint revision in #640 has been accepted, but C1's provenance, task
> scoping, and proof wiring have not yet begun.
>
> This RFC expands RFC-009's borrow provenance, liveness, and conflict proofs and integrates
> TaskScope settlement from RFC-024.

## Abstract

**Token liveness is a Hoare logic proposition, not a second analysis independent of type checking.**

`{all conflicting_tokens dead} op {WriteToken safely acquired}` — the same `{P} op {Q}` form shares
RFC-027's proof pipeline with type checking and predicate verification. There is no new analysis
framework. One pipeline, many propositions.

The borrow-liveness DAG records token creation, derivation, consumption, and control-flow
reachability relations. Reverse BFS computes subsequent consumers over this DAG; it does not perform
task scheduling or generate scheduling dependencies.

---

## Motivation

### Linear Tracking and Token Lifetimes

Ownership checking needs to distinguish two questions:

1. **Linear tracking** (unavailable after a Move) — `{v not moved} use(v) {type matches}`. The type
   checker already does this.
2. **Token-lifetime interactions** (child token alive → parent token suspended → child token dies →
   parent token revives) — `{all conflicting_tokens dead} write(data) {safe}`. This requires
   **liveness analysis**, not linear tracking.

### The Actual State of the Current Code

| Component                                  | Status                                                                                   |
| ------------------------------------------ | ---------------------------------------------------------------------------------------- |
| `BorrowChecker`                            | Linearly scans the IR and passively responds to explicit `Borrow`/`Release` instructions |
| `ControlFlowAnalyzer::analyze_instruction` | Empty implementation (`control_flow.rs:145-153`)                                         |
| `liveness_analysis`                        | Exists but is used only for Drop insertion and is not connected to token conflicts       |
| Release insertion                          | Hard-coded after Call instructions—purely lexical scope (`ir_gen.rs:2734-2736`)          |

**User-visible consequence**:

```yaoxiang
data = vec![1, 2, 3]
view = &data              # Create a ReadToken
x = view.total_count      # Last use of view
data.push(4)              # ❌ Release(view) has not run; the ReadToken is still "alive"
```

### A Unified Proof Pipeline

**Borrow checking is not an independent system—it is one kind of Hoare proposition.** The brand tree
and DAG generate propositions and candidate structural evidence, while RFC-027's proof kernel makes
the final determination.

---

## Core Design

### Everything Is Hoare

```
类型检查：  { x: Int }        x + 1        { result: Int }
借用检查：  { view 已死 }     data.push(4)  { WriteToken 获取成功 }
谓词验证：  { y > 0 }         divide(x, y)  { result: Int }
回边切断：  { i == n }        下一轮循环     { cond == false }
```

The same formal form `{P} op {Q}`. The compiler generates a precondition proposition P for every
operation and sends it to the proof pipeline for verification.

**Borrow checking and user predicates share the same pipeline.** The only differences are who
generates the proposition and what happens when it cannot be proved.

### Two Kinds of Predicates, One Pipeline

|                        | User predicates                    | System predicates (borrowing)                                       |
| ---------------------- | ---------------------------------- | ------------------------------------------------------------------- |
| Proposition generation | Programmer (type annotations)      | Compiler (brand tree + ownership rules)                             |
| Proof provision        | Compiler + programmer              | **Fully automated by the compiler**                                 |
| Cannot be proved       | Write a proof function or refactor | Refactor the code (the escape hatch exists but is rarely needed)    |
| Visibility             | Visible in the signature           | Provenance and paths enter the signature; brand IDs are not exposed |
| Learning cost          | Learn it only if desired           | Zero                                                                |

**System-predicate proofs do not expose proof functions to programmers—the compiler is fully
automatic.** When a proposition cannot be proved, the user refactors the code.

**Three-valued outcomes through the same validation entry point.** `Proved` allows the operation,
`Disproved` provides a kernel-confirmed counterexample, and `Unproven` provides the unresolved
proposition, reason, and location; the latter two reject compilation. User predicates may supply
explicit proofs, while system borrow predicates require refactoring the provenance or access
relationships. This difference determines who is responsible for the evidence; it does not create a
way to bypass checking.

DAG structural analysis and the SMT producer provide only candidate proofs or counterexamples. Every
result is determined by RFC-027's `Kernel::check`; the solver's `unsat`, `sat`, timeout, or
unavailable states cannot directly become compilation conclusions.

This differs from Rust's `'a`: `'a` is a required course, while proof functions are an elective
course—and most users will never encounter the elective course's door.

### Borrow Propositions: Automatically Generated by the Compiler

The user writes `data.push(4)`. The compiler automatically generates the proposition:

```
WriteToken(data, node) 可获取
  = forall t in conflicting_tokens(data): t 在 node 处已死
  = forall t in brand_tree.children(data): forward_reachable(node) ∩ consumers(t) == ∅
```

**Three rules, with no special cases:**

1. The **brand tree** answers “who conflicts with whom”: prefix matching, O(depth), with depth ≤ 3.
2. The **consumer list**, collected automatically while constructing the DAG, answers “which node
   finally consumes the token?”
3. **Forward reachability** answers “can the consumer still be reached?”: structural cuts plus
   logical cuts.

### Owners, Return Provenance, and Field Access Paths

Each borrow token simultaneously records its root owner, direct provenance, field access path, and
scope. The root owner keeps the data alive; the direct provenance identifies the local binding or
parameter from which the token was derived; the field access path determines the extent of the
access covered by the token.

Returned borrows and borrows stored in struct fields must record their source parameters and field
access paths in the exported signature. Source code still uses `&T` and `&mut T`, and programmers
are not required to write named lifetimes; brand IDs exist only inside the compiler. Cross-module
calls read only the exported signature, replacing the formal parameter's provenance with the actual
owner at the call site without inspecting the implementation body.

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}
```

The first result in this signature records the source `self` and the field path `self.x`; the second
records the source `self` and the root path. The caller uses this information to establish
owner-liveness, provenance-freezing, and path-mutual-exclusion facts. Returning a borrow of a local
owner, insufficient owner liveness, or a missing provenance relationship produces proof obligations;
a constructible counterexample yields `Disproved`, while insufficient evidence yields `Unproven`.
Neither is allowed through.

Field paths overlap according to prefix relationships: a root path covers all its descendant paths,
while sibling field paths do not overlap. A write immediately invalidates old access assumptions on
affected paths. When path non-overlap or continued source liveness cannot be proved, the compiler
returns `Unproven` rather than treating the case as conflict-free.

### Forward Reachability: Walking Backward from Consumers

For every consumer C of token T:

```
从 C 出发，反向 BFS DAG。
边被切断，如果：
  1. 它是 break（结构切断）
  2. 路径条件 ⇒ !loop_cond 经 RFC-027 内核验证为 Proved（逻辑切断）

沿所有未切断的边反向传播（包括回边，回边将活性传播到前一轮迭代）。
标记所有能到达的节点 → unsafe。
```

Query: the write operation is at node W → W ∉ unsafe → safe.

**There is no need to invent a “conservative branch rule.” There is no need for “conservative loop
liveness.” One reverse BFS and two cutting rules.**

### Proof Strategy: Fast Path First, SMT Fallback

```
每个需要令牌的写操作
  │
  ├→ 快速通道：DAG 结构分析
  │     │
  │     ├→ 品牌树前缀匹配 → 找出冲突令牌（O(depth)）
  │     ├→ 反向 BFS，break 切断回边
  │     └→ 生成结构证明或反例候选 → Kernel::check
  │
  └→ 慢速通道：SMT 逻辑切断（仅当快速通道遇到可穿越回边时）
        │
        ├→ 写节点有路径条件 → producer 生成候选证书 → Kernel::check
        │     ├→ Proved → 逻辑切断 → 降级回快速通道继续
        │     └→ Disproved / Unproven → 不切断，保留未解或冲突事实
        │
        └→ 写节点无路径条件 → 回边直接穿越
```

**Fast-path coverage**: linear code, if/else, loop + break, and while loops without path conditions.
**Slow-path coverage**: while-loop bodies where path conditions imply that the loop will exit. **Not
covered**: runtime conditions that cannot be proved statically → the back edge is traversed →
`Unproven` or a kernel-confirmable conflict `Disproved` → compilation error (the user refactors).

SMT is not the primary mechanism—it is an untrusted candidate-certificate producer. Borrow system
predicates use structural analysis first, and SMT only covers the corners that structural analysis
cannot reach; user predicates and borrow predicates share the same kernel.

**SMT is a precision layer, not a trust root.** Intervals, reverse BFS, and break cuts generate
candidate structural evidence, which the proof kernel verifies. SMT logical cuts only add
loop-boundary forms that may be allowed through; without a kernel-checked certificate, there is no
`Proved`.

When SMT is unavailable, times out, is unimplemented, or produces an incomplete certificate, the
producer returns `Unproven` and the compiler rejects the corresponding obligation. When structural
analysis can confirm a conflict, it returns `Disproved`; when it can only confirm insufficient
information, it retains `Unproven`. The two kinds of failure must not be conflated into the same
diagnostic.

---

## Use-Case Analysis

### Linear Code

```yaoxiang
data = vec![1, 2, 3]        # Node 1
view = &data                # Node 2: consume data, produce ReadToken(#1)
x = view.total_count        # Node 3: consume view (= #1's last consumer)
data.push(4)                # Node 4: requires WriteToken(data)
```

Reverse BFS starts at `view.total_count` (node 3) → node 3 is #1's last consumer → node 4 > node 3 →
node 4 is not in unsafe → ✅

### if/else: No Special Rules

```yaoxiang
view = &data
if cond {
    use(view)               # then branch consumes view
} else {
    do_something_else()     # does not touch view
}
data.push(4)                # view's last consumer is inside the if → no consumers after the if → ✅
```

An if/else is one composite node in the DAG. Internal consumption is attributed to that node. Branch
states are not merged, and there is no conservative voting. **Whether a later consumer exists is an
integer comparison.**

> **Clarification**: “Do not merge branch states” applies only to **borrow liveness** (reverse BFS
> over brand consumers). **Move state** (variable ownership) is a separate analysis: per-CFG-node
> forward dataflow (NLL/Polonius style), with a **conservative meet** at branch merges (Moved in
> either branch → Moved at the merge); statically unreachable branches (`if false`) do not
> participate. The two are layered: borrow liveness asks “is there a later consumer,” while move
> analysis asks “might the variable already have been moved?”

### if/else with a Return Value That Escapes

```yaoxiang
view = &data
result = if cond {
    view                     # view escapes into result
} else {
    something_else
}
use(result)                  # indirect consumption of view
data.push(4)                 # view still has a consumer (use(result))
                             # → push is unsafe → ❌ correct error
```

view escapes through the return value → `use(result)` is a consumer of view → walking backward from
`push` can reach `use(result)` → unsafe.

### Loops: break Cuts the Back Edge

```yaoxiang
view = &data
loop {
    use(view)                # consumer
    if is_last {
        data.push(4)         # write operation
        break                # ← structural cut
    }
}
```

Reverse BFS starts at `use(view)` → back edge → move forward to `data.push(4)` → encounter `break` →
**cut** → `data.push(4)` is not in unsafe → ✅

Without a break:

```yaoxiang
view = &data
loop {
    use(view)
    data.push(4)             # no break cut → back edge is traversable → next iteration's use(view) is reachable
                             # → push is unsafe → ❌ correct error
}
```

### while: SMT Logical Cut

```yaoxiang
view = &data
mut i: UpTo(n) = 0
while i < n {
    use(view)                # consumer
    i += 1
    if i == n {
        data.push(4)         # path condition: i == n
    }
}
```

Reverse BFS starts at `use(view)` → back edge → move to `data.push(4)` → inspect path condition
`i == n` → the SMT producer generates a candidate certificate for `i == n ⇒ !(i < n)` →
`Kernel::check` returns Proved → **logical cut** → `data.push(4)` is not in unsafe → ✅

Note that the target of the determination is the path condition of the **write node itself**
(`i == n` belongs to the `data.push(4)` inside the `if` branch), not the path condition of the
back-edge node.

---

## Essence: A Brand ID Is `'a`

Do not say “we do not need `'a`.” Say “`#42` is `'42`.”

| Rust                                       | YaoXiang                           | Equivalence                                       |
| ------------------------------------------ | ---------------------------------- | ------------------------------------------------- |
| `'a`                                       | `#42`                              | Compile-time lifetime identifier                  |
| `'a: 'b` outlives constraint               | `#42` is a prefix of `#42.field_x` | String-prefix comparison = partial-order relation |
| NLL liveness propagation (CFG fixed point) | Reverse BFS (DAG)                  | Both compute reachability                         |
| Polonius facts                             | SMT logical cutting                | Both reason about path conditions                 |
| Constraint-system fixed-point solving      | Brand-tree prefix matching + BFS   | Different encodings of the same problem           |

**We have not invented a new analysis. We have merely moved `'a` from the type-signature layer down
to the proof layer.** A brand ID does exactly what `'a` does—mark the identity of a borrowing, track
derivation relationships, and determine conflicts. There is only one difference: `'a` appears in
type signatures written by users; `#42` exists inside the compiler.

There is nothing embarrassing about this. Curry-Howard says that types are propositions and programs
are proofs. `'a` is not part of the proposition—it is part of the proof strategy. Rust writes the
proof strategy into the proposition signature. We put it back where it belongs.

### What the Language-Design Constraints Eliminate

| Complexity Source                               | Avoided? | Reason                                                                     |
| ----------------------------------------------- | -------- | -------------------------------------------------------------------------- |
| Variable shadowing                              | ✅       | The language forbids it—one name always refers to the same thing           |
| Borrowing across `for` iterations               | ✅       | Every iteration creates a new binding—iterations are naturally isolated    |
| `'a` lifetime annotations                       | ✅       | Brand path = `#42.field_x`, inferred by the compiler                       |
| Named lifetimes + constraint propagation        | ✅       | Brand-path prefix comparisons replace explicit constraint sets             |
| Borrow-graph constraint solving (Polonius)      | ✅       | Brand-tree prefix matching + DAG consumer queries                          |
| Borrow-liveness propagation through loop bodies | ❌       | Requires the same handling as Rust—use reverse BFS + logical cuts          |
| Conditional-branch conservatism                 | ❌       | The producer + kernel cover what can be proved; the remainder fails closed |

### Why a DAG Is Feasible

Three language-design constraints in YaoXiang make DAG analysis feasible:

- **No variable shadowing**—one name always refers to the same thing, so there is no need to track
  across rebinding
- **A new binding for each `for` iteration**—iterations are naturally isolated, with no
  cross-iteration borrowing
- **Structured concurrency**—TaskScope provides explicit borrow-liveness boundaries, and close
  provides a unified settlement point

These constraints eliminate the main sources of complexity in Rust CFG fixed-point iteration. A DAG
is not “more advanced” than a CFG—it is that a simpler language design permits a simpler analysis.

The DAG here is the **borrow-liveness DAG**: nodes represent proof events such as creation, use,
write, Release, and TaskScope close, while edges represent control-flow and derived-consumption
relationships. Task scheduling in RFC-024 uses dynamic dependencies formed by Future readiness,
result reads, joins, and explicit synchronization. The borrow-liveness DAG does not provide
execution order to the scheduler and does not share authoritative facts with the scheduling DAG.

---

## Detailed Design

### System Predicate Inventory

The compiler automatically generates the following propositions and sends them to RFC-027's proof
pipeline:

| System Predicate  | Trigger                        | Proposition Form                              |
| ----------------- | ------------------------------ | --------------------------------------------- |
| `borrow_conflict` | Requires WriteToken(v)         | `forall t ∈ conflicting(v): dead_at(t, node)` |
| `use_after_move`  | Uses variable v                | `¬moved(v)`                                   |
| `use_after_drop`  | Uses variable v                | `¬dropped(v)`                                 |
| `double_drop`     | Drop(v)                        | `¬dropped(v)`                                 |
| `mut_violation`   | Writes to immutable variable v | `is_mut(v)`                                   |

The existing `BorrowChecker`, `MoveChecker`, `DropChecker`, and `MutChecker` **become proposition
generators**—they do not disappear; they change roles. They generate propositions, and the pipeline
verifies them.

### Brand Tree

RFC-009's borrow provenance and permission mechanisms are formalized as a brand tree.

**Token semantics—freezing takes precedence over copying**:

The essential difference between `&T` and `&mut T` is not “can it be copied,” but “is concurrent
writing allowed”:

```
ReadToken(T)： 授予只读权限，同时冻结源数据 T——任何 WriteToken(T) 在此期间
              不可获取。冻结是 ReadToken 的首要语义。Dup（可复制）是冻结的推论：
              因为数据已被冻结（无突变可能），多份只读视图天然安全。

WriteToken(T)：授予独占读写权限。因为存在写，任何其他令牌（读或写）都不可共存。
              不实现 Dup（线性类型）是独占的推论。
```

**Causal relationship**:

```
ReadToken 存在 → 源数据冻结 → 多份只读安全 → Dup
                      ↓
              WriteToken 被拒绝（borrow_conflict 系统谓词强制）
```

Not:

```
ReadToken 有 Dup → 可以有多个 → 顺便检查冲突  ← 因果倒置
```

```
BrandTree:
  nodes: Map<BrandId, BrandNode>

BrandNode:
  id: BrandId               # "#42"、"#42.field_x"
  kind: ReadToken | WriteToken
  owner: Operand            # Root owner responsible for keeping the data alive
  source_var: Operand       # Direct source binding or parameter
  access_path: FieldPath    # Field access path from the root owner
  task_scope: Option<NodeId> # Close node of the TaskScope to which the borrow belongs
  parent: Option<BrandId>   # Parent node in the derivation relationship
  children: Set<BrandId>    # Derived child tokens
  consumers: Set<NodeId>    # DAG nodes that consume this token
  ref_count: usize          # Safe-copy count while the ReadToken's freeze is in effect
```

**Conflict determination**—the enforcement mechanism provided by freezing:

```rust
fn conflicts(a: &BrandNode, b: &BrandNode) -> bool {
    // Conflict condition: same source + at least one side is a write + brand paths overlap
    // This means:
    //   1. ReadToken vs ReadToken → no conflict (both are read-only, with no mutation)
    //   2. WriteToken vs ReadToken → conflict (the write breaks the read's freeze guarantee)
    //   3. WriteToken vs WriteToken → conflict (two writes cannot coexist)
    a.owner() == b.owner()
        && (a.is_write() || b.is_write())
        && (a.access_path.is_prefix_of(b.access_path)
            || b.access_path.is_prefix_of(a.access_path))
}
```

O(depth) string-prefix comparison, with depth ≤ 3. This is constant-time complexity. No conflict is
generated when the root owners differ or the field paths can be proved non-overlapping. When owner
identity, write permission, or the path relationship cannot be determined, the corresponding
obligation returns `Unproven`.

### Reverse-BFS Liveness Analysis

This algorithm introduces a “token creation time” dimension. Token liveness is the **interval**
`[created_at, last_use]`, not a reverse-reachable set; a write operation conflicts with a token only
within the token's liveness interval. This covers the legal “write first, borrow later” order (§2.4
semantics: a parameter token is released when the call ends) and avoids false positives.

```
算法：check_borrow(token, node, dag, brand_tree)

输入：
  token: 需要检查的 WriteToken
  node:  写操作所在的 DAG 节点

输出：Proved | Disproved | Unproven

算法：
  # Fast path: reverse BFS
  unsafe = empty_set
  queue = brand_tree.consumers(token)

  while queue not empty:
    cur = queue.pop()
    unsafe.add(cur)

    for each pred in dag.predecessors(cur):
      # Structural cut: do not cross break
      if pred 是 break 边:
        continue

      # Back edge → check whether SMT fallback is needed
      if pred 是回边:
        path_cond = 写节点 node 的路径条件   # The target is the write node's own condition
        loop_cond = 循环条件
        # First check whether it can be cut structurally (the corresponding break already cut the path → it will not be reached)
        # Then inspect the path condition
        if path_cond 非空:
          result = smt_fallback(path_cond, loop_cond)   # ← Slow path
          if result == Proved:
            continue                    # Logical cut
        # No path condition or the cut proposition was not Proved → traverse the back edge
        # fall through

      if pred ∉ unsafe:
        queue.push(pred)

  # Determination (write first, borrow later)
  # node < created_at(token) → the token did not exist when the write occurred → Safe
  if node ∈ unsafe and created_at(token) ≤ node:
    candidate = 冲突反例候选
    proposition = 写操作与活跃令牌冲突
  else:
    candidate = 无冲突结构证明候选
    proposition = 写操作不与活跃令牌冲突
  return Kernel::check(Γ, candidate, proposition, signature)


smt_fallback(path_cond, loop_cond):
  # Called only on a back edge with a path condition
  # The SMT producer provides only a candidate proof; the kernel gives the three-valued conclusion
  candidate = smt_producer(path_cond ⇒ !loop_cond)
  return Kernel::check(Γ, candidate, path_cond ⇒ !loop_cond, signature)
  # Proved → logical cut
  # Disproved / Unproven → do not cut; traverse the back edge
  # unknown / timeout / budget exhausted / missing certificate step → Unproven
  # unsat does not map directly to Proved, and sat does not map directly to Disproved.
```

The final conclusion follows RFC-027's fail-closed contract:

| Result      | Borrow-Checking Behavior                                                                                                 |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| `Proved`    | Accept the corresponding borrow, write, or Release obligation                                                            |
| `Disproved` | Reject compilation and provide the kernel-confirmed counterexample, conflict path, and source location                   |
| `Unproven`  | Reject compilation and provide the unresolved proposition, reason, and source location; do not treat it as conflict-free |

Normal code generation consumes only `Proved`. `Disproved`, `Unproven`, an unavailable producer, and
an exhausted budget never produce a safe pass; runtime checks or automatic serialization do not
substitute for a borrow proof.

BrandNode gains a field:

```
BrandNode:
  ...
  created_at: NodeId         # Token creation node (left endpoint of the borrow interval)
```

O(N), where the number of SMT calls = the number of back edges × the proportion of back edges with
path conditions. SMT calls are extremely rare in actual code—they are triggered only by path
conditions inside `while` loop bodies that contain refined type variables.

### Path-Condition Collection

This is provided by the existing mechanism in RFC-027 §3.2-3.3:

- **if guard**: `if y > 0` → the true branch pushes `y > 0`
- **match pattern**: `if let Some(v) = opt` → the branch pushes `opt == Some(v)`
- **Assignment**: `i += 1`; the compiler maintains variable value-range information
- **while cond**: the loop body pushes `cond == true`

Each DAG node carries a set of path conditions. When reverse BFS traverses a back edge, it takes the
write node's path condition, has the producer construct a candidate certificate, and has the kernel
determine whether it excludes the next iteration's entry condition.

Path-condition propagation rules:

1. **A path condition is attached to the write node itself**: a write W in a branch carries that
   branch's condition (`if i == n { W }` → path_cond(W) = `i == n`). When reverse BFS traverses a
   back edge, the proof pipeline determines `path_cond(W) ⇒ !loop_cond` (a path that can reach W
   must exit the loop → the next consumer is unreachable → cut), not the path condition of the
   back-edge node.
2. **Conservative clearing at joins**: an if/else join point does not carry branch-local path
   conditions (the disjunction of the two branch conditions is usually undecidable, so it is cleared
   directly). A write after the join point has an empty path_cond → the back edge is traversed.
3. **Semantic path conditions**: path_cond is a ConstExpr (the semantics defined in RFC-027 §3.2),
   not source text; smt_cut translates it into an SMT constraint, and the resulting candidate
   certificate must still be checked by the kernel.
4. **No path condition → traverse the back edge directly** (unsafe), without invoking SMT.

### Interface with RFC-027

Borrow system predicates and user predicates share the same proof pipeline; they differ only in
their **primary proof strategy**:

| Query Type      | Proposition Source                      | Primary Strategy                        | Fallback                    |
| --------------- | --------------------------------------- | --------------------------------------- | --------------------------- |
| Type equality   | Type checker                            | Structural equivalence                  | —                           |
| User predicate  | Programmer's type annotation            | SMT                                     | Programmer proof function   |
| Borrow conflict | Automatically generated by the compiler | **DAG structural analysis (fast path)** | SMT producer + kernel check |

The SMT solver's role in borrow checking is that of an **untrusted producer**. It is invoked only
when a while-loop back edge requires a logical cut, and its candidate results do not bypass
`Kernel::check`. Linear code and structurally cuttable branches produce evidence on the fast path;
the O(N) reverse BFS consumes no SMT search budget.

### Relationship to Existing Code

| Existing Component              | Treatment                                                                 |
| ------------------------------- | ------------------------------------------------------------------------- |
| `BorrowChecker`                 | Becomes `BorrowPredicateEmitter`—generates Hoare propositions for borrows |
| `MoveChecker`                   | Becomes `MovePredicateEmitter`—generates the `¬moved(v)` proposition      |
| `DropChecker`                   | Likewise—generates Drop-related propositions                              |
| `MutChecker`                    | Likewise—generates the `is_mut(v)` proposition                            |
| `ControlFlowAnalyzer`           | No longer needed—the unified pipeline handles it                          |
| `liveness_analysis`             | Retained—Drop insertion still requires variable-liveness information      |
| `ir_gen.rs` Release hard-coding | Removed—Release placement is driven by DAG consumer analysis              |

### NLL and Iteration Boundaries

Token liveness is the **interval** `[created_at, last_use]`, not a reverse-reachable set.
`created_at` = the token's creation node; `last_use` = the maximum consumer node in consumer
analysis. The necessary and sufficient condition for write operation W and token T to conflict is:
`conflicts(T, W) ∧ created_at(T) ≤ node(W) ∧ node(W) 可前向到达 last_use(T)` (determined by reverse
BFS). The legal “write first, borrow later” order is directly excluded by `created_at(T) ≤ node(W)`
and requires no special rule.

**The token death point = the last-use point (NLL), not the end of the lexical scope.**

This follows naturally from consumer analysis: a consumer's location defines the token's last use.
`use(v)` is a consumer of `v` → `v` dies immediately after `use(v)`. No additional `{}` or `drop()`
is needed to end the token's lifetime early.

**The loop iteration boundary is the death line for token copies.** Three rules:

```
规则 1：循环内声明的变量在每次迭代结束时自动死亡。
        for 的每次迭代是新绑定（语言设计保证），loop 同理。

规则 2：品牌树 ref_count 在循环头只计入循环外创建的副本。
        循环内 Dup 产生的新副本，ref_count 在迭代边界清零。

规则 3：反向 BFS 穿越回边时，不携带当前迭代的活性信息。
        只携带循环头处的 ref_count（即：循环外的副本）。
```

Example:

```yaoxiang
loop {
    view: &Point = &data              # A new read-only token is created each iteration
    use(view)                         # consumer: last use of view
    data.push(4)                      # ✅ Writing after the last use is safe; the back edge does not carry this iteration's view
    # Iteration boundary: view dies; the token is recreated in the next iteration.
}
```

This design requires no additional “conservative loop liveness” rule. Reverse BFS starts at the
consumer, and because the consumer is inside the loop body → liveness is limited to the current
iteration → the back edge is not traversed. This is fully consistent with the loop example in
§Use-Case Analysis of RFC-009a.

### TaskScope Liveness Boundary and close

When a subtask captures `&T` or `&mut T`, the borrow-liveness DAG connects the task-submission
point, consumers inside the task body, and the TaskScope's close node. Scope borrows must not cross
that close node; values returned or stored in a longer-lived location must separately prove their
provenance and ownership.

- The root owner's liveness covers the entire TaskScope and extends at least until close completes;
- An `&T` capture extends the read-only freeze on the source path until close, allowing multiple
  compatible read-only borrows to coexist;
- An `&mut T` capture requires the write field paths of the subtasks to be non-overlapping, and the
  parent task does not acquire conflicting capabilities before close;
- Joining or reading a single Future settles only the corresponding task and does not prematurely
  restore a parent path still borrowed by other subtasks;
- When provenance, ownership, or path mutual exclusion cannot be proved, return `Unproven`; when a
  verifiable conflict exists, return `Disproved`. The compiler does not rewrite the code into shared
  values or automatically serialize it.

TaskScope close first completes the join of **all submitted subtasks**, then settles subtask
borrows, the captured environment, and scope resources. Only after all subtasks have finished does
the compiler reclaim the scope-borrow facts and restore the parent path's read, write, or move
capabilities. Error results propagate according to RFC-024's submission-order rules, but error
selection does not skip the join of any subtask.

Nested TaskScopes reuse the same owner, provenance, and field-path facts. After the inner close
completes the join of all inner subtasks, it restores the outer task's capabilities, and the outer
close subsequently performs the same settlement. An early inner exit does not bypass subtasks that
remain incomplete in the outer scope.

The borrow-liveness DAG expresses only the proof events described above and their reachability. When
tasks run is determined by RFC-024's Futures, joins, and runtime dependencies; close is a semantic
boundary that must be completed, not a basis for generating scheduling edges from variable names.

### Settlement on Normal Exit, `return`, `?`, and Nested Exits

`?` is an early return—an additional exit path beyond the scope's normal exit. The token must be
released along this path, and an incorrect release order is UB.

**Release instructions are generated by scope analysis, not hard-coded after Call.**

The compiler maintains a list of exit points for each scope:

- `}` (normal end of the scope)
- `?` (error propagation, early return)
- An explicit `return`
- Exits from nested blocks and nested TaskScopes

At every exit point, Release instructions for all live tokens in that scope are inserted in reverse
declaration order (LIFO), and Drops are settled according to each token's type. Parent-child
relationships in the brand tree automatically handle cascading release of derived tokens. When a
TaskScope is present, the exit path first completes all joins for the corresponding close, then
restores the parent capabilities and continues outer settlement; normal completion, `return`, `?`,
and nested exits all share this rule.

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)    # Return child token &Float + parent token &Point
}

use_case: (p: Point) -> Result<(), Error> = {
    (x_ref, p_ref) = p.get_x()
    validate(x_ref)?             # If ? propagates:
    # The brand tree knows x_ref is derived from p_ref (#42.field_x is a prefix of #42)
    # Release order: x_ref (child) → p_ref (parent) → LIFO automatically satisfied
    p.modify()                     # WriteToken—all ReadTokens have been released
    Ok(())
}
```

Implementation location: remain in `ir_gen.rs`, but become scope-driven—no new compiler pass is
introduced.

| Operation                  | Design Estimate | Trigger Condition                                            |
| -------------------------- | --------------- | ------------------------------------------------------------ |
| Conflict determination     | O(1)            | Whenever a token is needed                                   |
| DAG consumer query         | O(1)            | Whenever a token is needed                                   |
| Reverse BFS (fast path)    | O(N)            | Whenever a token is needed; N = number of nodes in the block |
| SMT logical cut (fallback) | ~1ms            | While-loop back edge + write node has a path condition       |

> The complexities above are **design estimates and have not been measured**; “~1ms” is an
> order-of-magnitude expectation rather than a measurement. After implementation, calibrate them
> using observability data.

The SMT fallback is triggered only when a while-loop back edge requires a logical cut and the write
node has a path condition. Without a path condition, the back-edge fact is retained directly and SMT
is not invoked.

Relationship to RFC-027 user predicates: both share the producer, kernel, and budget cap (RFC-027
§8). Borrow system predicates prioritize structural analysis and request an SMT candidate
certificate only for logical cuts; every candidate is checked by the kernel.

Linear code has no back edges and therefore performs only an O(N) reverse BFS. Producer searches
triggered by loops and path conditions are constrained by the RFC-027 budget. One BFS result can be
cached and reused for multiple queries involving the same token.

### Error-Message Design

**Core principle: error messages contain only symbols that the user wrote.**

Rust's borrow-related errors fall into two categories:

**Variable-level errors**: E0597 (does not live long enough), E0502 (mutable and immutable borrow
simultaneously), E0499 (multiple mutable borrows). Rust is already the benchmark—variable name plus
line number, with no `'a`. YaoXiang achieves equal precision. All the information resides in the
brand tree: token creation point, consumer location, and request point.

**Signature-level errors**: E0623 (lifetime mismatch), E0106 (missing lifetime specifier), E0477
(does not satisfy required lifetime). These revolve around `'a`. YaoXiang **does not have such
errors**—there is no `'a` in its signatures. This is not “they cannot be reported”; it is that
things the user never wrote do not need to be reported.

Example of a conflict within a function:

```
错误：`data` 被冻结，不能获取可变权限
 --> src/main.yx:5:9
2 |     view = &data
  |            ----- `data` 被冻结（只读令牌创建在此处）
4 |         use(view)
  |             ---- `view` 在此处仍在使用，冻结未解除
5 |         data.push(4)
  |         ^^^^ 此处需要可变权限
```

(This matches the precision of Rust E0499—variable name plus line number, with no brand ID.)

Example of cross-function escape:

```
错误：`num`（第 4 行）持有的数据来源之一是 `default_str`（第 3 行），
但 `default_str` 在第 6 行失效，`num` 在第 5 行仍在被使用。

考虑：把 `default_str` 的所有者移到覆盖全部使用点的外层作用域，或改用具有公开 Dup/Drop 与活性契约的标准库共享句柄类型。
```

(This matches the precision of Rust E0597. The brand summary knows that `num` has two source
paths—this information already exists in the compiler and can be used in the error wording.)

---

## Wiring to the Parent RFC

RFC-009 defines Move, borrowing permissions, provenance, and resource contracts; this RFC defines
the brand tree, borrow-liveness DAG, reverse BFS, and exit settlement. RFC-024 defines TaskScope's
tasks, results, and error protocol; this RFC uses close only as a borrow-liveness boundary. RFC-027
defines the unified proof kernel and three-valued outcomes; this RFC introduces no separate trusted
decision entry point.

---

## Trade-offs

### Advantages

1. **No named lifetimes in type signatures**: `#42` is `'42`'s internal encoding. Return provenance
   and field paths are exposed as part of the call contract, while brand IDs remain hidden from
   programmers.

2. **Conceptual unity**: borrow checking and user predicates share one proof pipeline—`{P} op {Q}`,
   with the pipeline verifying P. This is consistent with Curry-Howard.

3. **Zero new analysis frameworks**: no new analysis framework is introduced. Users do not perceive
   the existence of a “borrow checker”—just as users do not perceive implementation details of the
   “type checker.”

4. **Error messages contain only symbols that the user wrote**: an entire category of errors
   disappears (E0623, E0106, E0477—all revolve around `'a`). Variable-level errors achieve the same
   precision as Rust.

5. **Structure first and fail closed**: reverse BFS + break cuts + kernel-checked SMT logical cuts.
   Forms that cannot be proved return `Unproven` and are never silently allowed through.

### Disadvantages

1. **Not a new invention**: a brand ID does exactly what `'a` does—the compiler's constraint-solving
   complexity has not disappeared; it has merely changed its encoding from “variable name +
   constraint set” to “brand path + prefix matching.” The only difference for end users is that `'a`
   is not written in signatures.

2. **Entirely new implementation**: the brand tree exists only conceptually in the code and must be
   implemented from scratch. BorrowChecker and ControlFlowAnalyzer are replaced.

3. **Producer capability boundaries**: some while-loop path conditions require the SMT producer to
   provide a candidate certificate. When the producer is unavailable or the evidence is incomplete,
   the result is `Unproven`, and even a valid program may require refactoring.

4. **A few patterns require refactoring**: cross-branch borrows that the compiler cannot prove
   automatically require users to refactor their code. Unlike Rust's `'a` fallback, where an
   annotation can make the program pass, YaoXiang's fallback—a proof function—is not part of the
   MVP.

---

## Alternatives

| Alternative                                    | Why It Was Not Selected                                                                                                                                                     |
| ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Implement full Rust NLL                        | YaoXiang's design constraints (no shadowing, a new binding for each `for` iteration) already eliminate the main sources of NLL complexity; a CFG fixed point is unnecessary |
| Keep the current behavior (hard-coded Release) | Insufficient—users would have to manage token scopes manually                                                                                                               |
| Analyze only spawn blocks                      | Insufficient—token use in non-spawn code accounts for the majority                                                                                                          |
| Replace borrow checking with a GC              | Violates the language-design principle—YaoXiang has no GC                                                                                                                   |

---

## Implementation Phases

| Phase     | Content                                                                                       | Dependencies              |
| --------- | --------------------------------------------------------------------------------------------- | ------------------------- |
| Phase 1   | Brand-tree data structure implementation                                                      | —                         |
| Phase 2   | System-predicate generators (Borrow/Move/Drop/Mut → propositions)                             | Phase 1                   |
| Phase 3   | Reverse-BFS liveness analysis + pipeline integration (layer 1)                                | Phase 2                   |
| Phase 4   | Path-condition collection + SMT logical cutting (layer 2)                                     | Phase 3 + RFC-027 Phase 2 |
| Phase 5   | Change Release instructions to be driven by DAG consumers                                     | Phase 3                   |
| Phase 6   | Delete ControlFlowAnalyzer and refactor BorrowChecker                                         | Phase 4                   |
| C1 wiring | Owners/return provenance, field paths, TaskScope close, and three-valued fail-closed behavior | Phase 1–5 + RFC-024/027   |

---

## Open Questions

- [x] **Brand-tree `ref_count` semantics across iterations during loop expansion**—follow NLL: a
      token dies after its last use. Copies bound within a loop die at the iteration boundary, and
      reverse BFS does not carry cross-iteration liveness. See §NLL and Iteration Boundaries.
- [x] **Token release order on normal completion, `return`, `?`, and nested exits**—Release is
      driven by scope analysis (retained in ir_gen.rs). Every scope exit releases live tokens in
      LIFO order. Parent-child relationships in the brand tree automatically handle cascading
      release; TaskScope completes close first. See §Settlement on Normal Exit, `return`, `?`, and
      Nested Exits.
- [x] **When TaskScope borrows restore parent capabilities**—they are restored only after close
      completes the join of all subtasks; normal completion, `return`, `?`, and nested exits share
      this boundary.
- [ ] Proof-function syntax (long term, not part of the MVP—does not block any Phase)

---

## References

- [RFC-009: Ownership Model Design](009-ownership-model.md) — Parent RFC
- [RFC-027: Compile-Time Predicates and Unified Static Verification](027-compile-time-evaluation-types.md)
  — Proof pipeline
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — `{}` semantics
- [RFC-024: Spawn-Based Structured Concurrency Semantics](024-concurrency-model.md) — TaskScope,
  Future, and dynamic task dependencies; does not define the borrow-liveness DAG's semantics

---

## Lifecycle and Destination

| Status       | Location                    | Description                         |
| ------------ | --------------------------- | ----------------------------------- |
| **Accepted** | `docs/design/rfc/accepted/` | Becomes an official design document |

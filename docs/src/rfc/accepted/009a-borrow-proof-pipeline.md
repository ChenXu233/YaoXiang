---
title: 'RFC-009a: 令牌生命期分析——基于霍尔证明管道'
status: '已接受'
author: '晨煦'
created: '2026-06-13'
updated: '2026-12-22（对齐实现状态字段并登记 #640 接线任务）'
group: 'rfc-009'

issue: '#129, #640'

impl_status: 'partial'
issues_impl:
  - '#645'
  - '#647'
---

# RFC-009a: 令牌生命期分析——基于霍尔证明管道

> **父 RFC**: [RFC-009: 所有权模型设计](009-ownership-model.md)
>
> **依赖**: [RFC-027: 编译期谓词与统一静态验证](027-compile-time-evaluation-types.md)
>
> **前置条件**: RFC-027 已被接受。本 RFC 的所有机制（证明管道、SMT
> fallback、路径条件收集）依赖 RFC-027 的实现。
>
> **实施状态**：品牌树、令牌活性与释放管道已有部分实现。#640 联合修订要求的来源与访问路径证明归 #645、TaskScope 借用边界与 close 恢复归 #647，两者代码接线尚未启动。
>
> 本 RFC 展开 RFC-009 的借用来源、活性与冲突证明，并接入 RFC-024 的 TaskScope 结算。

## 摘要

**令牌活性是霍尔逻辑命题，不是独立于类型检查的第二套分析。**

`{conflicting_tokens 全部死亡} op {WriteToken 安全获取}` —— 同一个
`{P} op {Q}`，和类型检查、谓词验证共享 RFC-027 的证明管道。没有新分析框架。一条管道，多种命题。

借用活性 DAG 记录令牌创建、派生、消费与控制流可达关系。反向 BFS 在该 DAG 上计算后续消费者；它不承担任务调度，也不生成调度依赖。

---

## 动机

### 线性追踪与令牌生命期

所有权检查需要区分两个问题：

1. **线性追踪**（Move 后不可用）—— `{v 未被 move} use(v) {类型匹配}`。类型检查器已有。
2. **令牌生命期交互**（子令牌存活 → 父令牌暂停 → 子令牌死亡 → 父令牌复活）——
   `{conflicting_tokens 全部死亡} write(data) {安全}`。需要**活性分析**，不是线性追踪。

### 当前代码的实际情况

| 组件                                       | 状态                                                          |
| ------------------------------------------ | ------------------------------------------------------------- |
| `BorrowChecker`                            | 线性扫描 IR，被动响应显式的 `Borrow`/`Release` 指令           |
| `ControlFlowAnalyzer::analyze_instruction` | 空实现（`control_flow.rs:145-153`）                           |
| `liveness_analysis`                        | 存在但仅用于 Drop 插入，未接入令牌冲突                        |
| Release 插入                               | 硬编码在 Call 指令之后——纯词法作用域（`ir_gen.rs:2734-2736`） |

**用户可见后果**：

```yaoxiang
data = vec![1, 2, 3]
view = &data              # 创建 ReadToken
x = view.total_count      # view 的最后使用
data.push(4)              # ❌ Release(view) 尚未执行，ReadToken "活着"
```

### 统一证明管道

**借用检查不是独立系统——它是霍尔命题的一种。**
品牌树与 DAG 负责生成命题和候选结构证据，RFC-027 的证明内核对证据作出最终判定。

---

## 核心设计

### 一切皆霍尔

```
类型检查：  { x: Int }        x + 1        { result: Int }
借用检查：  { view 已死 }     data.push(4)  { WriteToken 获取成功 }
谓词验证：  { y > 0 }         divide(x, y)  { result: Int }
回边切断：  { i == n }        下一轮循环     { cond == false }
```

同一个形式 `{P} op {Q}`。编译器对每个操作生成前置命题 P，送入证明管道验证。

**借用检查和用户谓词共享同一条管道。** 区别仅在于命题由谁生成、证不出来时怎么处理。

### 两类谓词，一条管道

|          | 用户谓词           | 系统谓词（借用）                   |
| -------- | ------------------ | ---------------------------------- |
| 命题生成 | 程序员（类型标注） | 编译器（品牌树 + 所有权规则）      |
| 证明提供 | 编译器 + 程序员    | **编译器全自动**                   |
| 证不出来 | 写证明函数或重构   | 重构代码（门留着但极少需要）       |
| 可见性   | 签名可见           | 来源与路径进入签名，品牌 ID 不公开 |
| 学习成本 | 想用才学           | 零                                 |

**系统谓词的证明不给程序员开证明函数——编译器全自动。** 证不出来时用户重构代码。

**三值结果，同一验证入口。** `Proved` 放行，`Disproved` 给出经内核确认的反例，`Unproven`
给出未解命题、原因与位置；后两者都拒绝编译。用户谓词可以补显式证明，系统借用谓词要求重构来源或访问关系。该差异只决定证据责任，不开放绕过检查的通道。

DAG 结构分析与 SMT producer 只提供候选证明或反例。所有结果都经 RFC-027 的 `Kernel::check`
判定；求解器的 `unsat`、`sat`、超时或不可用状态不能直接成为编译结论。

这和 Rust `'a` 不同：`'a` 是必修课，证明函数是选修课——绝大多数用户一辈子碰不到选修课的门。

### 借用命题：编译器自动生成

用户写 `data.push(4)`。编译器自动生成命题：

```
WriteToken(data, node) 可获取
  = forall t in conflicting_tokens(data): t 在 node 处已死
  = forall t in brand_tree.children(data): forward_reachable(node) ∩ consumers(t) == ∅
```

**三条规则，零特殊情况：**

1. **品牌树**回答"谁和谁冲突"：前缀匹配，O(depth)，深度 ≤ 3
2. **消费者列表**（DAG 构建时自动收集）回答"令牌最后被谁消费"
3. **前向可达性**回答"消费者还能不能被执行到"：结构性切断 + 逻辑切断

### 所有者、返回来源与字段访问路径

每个借用令牌同时记录根所有者、直接来源、字段访问路径和作用域。根所有者承担数据保活；直接来源指出令牌从哪个局部绑定或参数派生；字段访问路径确定令牌覆盖的访问范围。

返回借用与结构体字段中的借用必须把来源参数和字段访问路径写入导出签名。源码仍使用 `&T` 与
`&mut T`，不要求程序员书写命名生命周期；品牌 ID 只存在于编译器内部。跨模块调用只读取导出签名，把形参来源替换为调用点的实际所有者，不反查实现体。

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}
```

该签名的第一项结果记录来源 `self` 与字段路径 `self.x`，第二项结果记录来源 `self`
与根路径。调用方据此处建立所有者活性、来源冻结和路径互斥事实。返回局部所有者的借用、所有者活性不足或来源关系缺失都会产生证明义务；能构造反例时返回
`Disproved`，证据不足时返回 `Unproven`，两者都不放行。

字段路径按前缀判断重叠：根路径覆盖其全部后代路径，兄弟字段路径互不重叠。写入立即使受影响路径上的旧访问假设失效；无法证明路径不重叠或来源仍存活时，编译器返回
`Unproven`，不按无冲突处理。

### 前向可达性：从消费者反向走

对令牌 T 的每个消费者 C：

```
从 C 出发，反向 BFS DAG。
边被切断，如果：
  1. 它是 break（结构切断）
  2. 路径条件 ⇒ !loop_cond 经 RFC-027 内核验证为 Proved（逻辑切断）

沿所有未切断的边反向传播（包括回边，回边将活性传播到前一轮迭代）。
标记所有能到达的节点 → unsafe。
```

查询：写操作在节点 W → W ∉ unsafe → 安全。

**不需要发明"保守分支规则"。不需要"循环保守存活"。一条反向 BFS + 两条切断规则。**

### 证明策略：快速通道优先，SMT 兜底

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

**快速通道覆盖**：线性代码、if/else、loop + break、无路径条件的 while。
**慢速通道覆盖**：while 循环体内、有路径条件暗示循环将退出时。
**不覆盖**：运行时条件无法静态证明 → 回边穿越 → `Unproven` 或可核冲突的 `Disproved`
→ 编译错误（用户重构）。

SMT 不是主力——是不可信的候选证书生产者。借用系统谓词先使用结构分析，SMT 只补结构分析够不到的边角；用户谓词与借用谓词共享同一个内核。

**SMT 是精度层，不是信任根。**
区间、反向 BFS 与 break 切断生成候选结构证据，证明内核验证这些证据。SMT 逻辑切断只增加可放行的循环边界形态；没有经内核检查的证书，就没有
`Proved`。

SMT 不可用、超时、未实现或证书不完整时，producer 返回
`Unproven`，编译器拒绝对应义务。结构分析能确认冲突时返回 `Disproved`；只能确认信息不足时保留
`Unproven`，不得把两种失败混成同一诊断。

---

## 用例分析

### 线性代码

```yaoxiang
data = vec![1, 2, 3]        # 节点 1
view = &data                # 节点 2：消费 data，生产 ReadToken(#1)
x = view.total_count        # 节点 3：消费 view（= #1 的最后一个消费者）
data.push(4)                # 节点 4：需要 WriteToken(data)
```

反向 BFS 从 `view.total_count`（节点 3）出发 → 节点 3 是 #1 的最后一个消费者 → 节点 4 > 节点 3
→ 节点 4 不在 unsafe → ✅

### if/else：无特殊规则

```yaoxiang
view = &data
if cond {
    use(view)               # then 分支消费 view
} else {
    do_something_else()     # 不碰 view
}
data.push(4)                # view 的最后消费者在 if 内 → if 之后无消费者 → ✅
```

if/else 是 DAG 的一个复合节点。内部消费归因至此节点。不合并分支状态。不保守表决。**后面有没有消费者，整数比较。**

> **澄清**："不合并分支状态"仅指**借用活性**（品牌消费者反向 BFS）。
> **move 状态**（变量所有权）是另一条分析：per-CFG-node 前向数据流
> （NLL/Polonius 风格），分支汇合时**保守 meet**（任一分支 Moved → 汇合 Moved），
> 字面量不可达分支（`if false`）不参与。两者分层：借用活性看"有没有后续消费者"，
> move 分析看"变量是否可能已被转移"。

### if/else 带返回值逃逸

```yaoxiang
view = &data
result = if cond {
    view                     # view 逃逸到 result
} else {
    something_else
}
use(result)                  # 间接消费 view
data.push(4)                 # view 仍有消费者（use(result)）
                             # → push 在 unsafe → ❌ 正确报错
```

view 通过返回值逃逸 → `use(result)` 是 view 的消费者 → 从 `push` 反向走能到达 `use(result)` →
unsafe。

### 循环：break 切断回边

```yaoxiang
view = &data
loop {
    use(view)                # consumer
    if is_last {
        data.push(4)         # 写操作
        break                # ← 结构切断
    }
}
```

反向 BFS 从 `use(view)` → 回边 → 向前走到 `data.push(4)` → 碰到 `break` → **切断** → `data.push(4)`
不在 unsafe → ✅

没有 break：

```yaoxiang
view = &data
loop {
    use(view)
    data.push(4)             # 无 break 切断 → 回边可穿越 → 下一轮 use(view) 可达
                             # → push 在 unsafe → ❌ 正确报错
}
```

### while：SMT 逻辑切断

```yaoxiang
view = &data
mut i: UpTo(n) = 0
while i < n {
    use(view)                # consumer
    i += 1
    if i == n {
        data.push(4)         # 路径条件：i == n
    }
}
```

反向 BFS 从 `use(view)` → 回边 → 走到 `data.push(4)` → 检查路径条件 `i == n` → SMT producer 为
`i == n ⇒ !(i < n)` 生成候选证书 → `Kernel::check` 返回 Proved → **逻辑切断** → `data.push(4)`
不在 unsafe → ✅

注意判定目标是**写节点自身**的路径条件（`i == n` 属于 `if` 分支内的 `data.push(4)`），
不是回边节点的路径条件。

---

## 本质：品牌 ID 就是 `'a`

不说"我们不需要 `'a`"。说"`#42` 就是 `'42`"。

| Rust                       | YaoXiang                      | 等价性                    |
| -------------------------- | ----------------------------- | ------------------------- |
| `'a`                       | `#42`                         | 编译期生命周期标识符      |
| `'a: 'b` outlives 约束     | `#42` 是 `#42.field_x` 的前缀 | 字符串前缀比较 = 偏序关系 |
| NLL 活性传播（CFG 不动点） | 反向 BFS（DAG）               | 都是可达性计算            |
| Polonius 事实              | SMT 逻辑切断                  | 都是路径条件推理          |
| 约束系统不动点求解         | 品牌树前缀匹配 + BFS          | 不同的编码，同一个问题    |

**我们没有发明新分析。我们只是把 `'a` 从类型签名层降到了证明层。** 品牌 ID 做的事和 `'a`
完全一样——标记借用的身份、追踪派生关系、判定冲突。区别只有一个：`'a` 在用户写的类型签名里；`#42`
在编译器内部。

这不丢人。Curry-Howard 说类型是命题，程序是证明。`'a`
不是命题的一部分——它是证明策略的一部分。Rust 把证明策略写进了命题签名。我们把它放回该在的地方。

### 语言设计约束消除了什么

| 复杂度来源                 | 避开了？ | 原因                                        |
| -------------------------- | -------- | ------------------------------------------- |
| 变量遮蔽                   | ✅       | 语言禁止——一个名字永远指向同一个东西        |
| for 跨迭代借用             | ✅       | 每次迭代新绑定——迭代间天然隔离              |
| `'a` 生命周期标注          | ✅       | 品牌路径 = `#42.field_x`，编译器推导        |
| 命名生命周期 + 约束传播    | ✅       | 品牌路径前缀比较替代显式约束集              |
| 借用图约束求解（Polonius） | ✅       | 品牌树前缀匹配 + DAG 消费者查询             |
| 循环体借用活性传播         | ❌       | 和 Rust 一样需要处理——用反向 BFS + 逻辑切断 |
| 条件分支保守性             | ❌       | producer + 内核覆盖可证明的，剩余失败关闭   |

### 为什么 DAG 可行

YaoXiang 的三项语言设计约束使 DAG 分析可行：

- **无变量遮蔽**——一个名字永远指向同一个东西，无需跨重绑定追踪
- **for 每次迭代新绑定**——迭代间天然隔离，不存在跨迭代借用
- **结构化并发**——TaskScope 给出明确的借用存活边界，close 给出统一结算点

这些约束消除了 Rust CFG 不动点迭代的主要复杂度来源。不是 DAG 比 CFG
"更高级"——是更简单的语言设计允许更简单的分析。

这里的 DAG 是**借用活性 DAG**：节点表示创建、使用、写入、Release、TaskScope
close 等证明事件，边表示控制流与派生消费关系。RFC-024 的任务调度使用 Future 就绪、结果读取、join 与显式同步形成的动态依赖；借用活性 DAG 不向调度器提供执行顺序，也不与调度 DAG 共用权威事实。

---

## 详细设计

### 系统谓词清单

编译器自动生成以下命题，送入 RFC-027 证明管道：

| 系统谓词          | 触发时机           | 命题形式                                      |
| ----------------- | ------------------ | --------------------------------------------- |
| `borrow_conflict` | 需要 WriteToken(v) | `forall t ∈ conflicting(v): dead_at(t, node)` |
| `use_after_move`  | 使用变量 v         | `¬moved(v)`                                   |
| `use_after_drop`  | 使用变量 v         | `¬dropped(v)`                                 |
| `double_drop`     | Drop(v)            | `¬dropped(v)`                                 |
| `mut_violation`   | 写不可变变量 v     | `is_mut(v)`                                   |

现有的 `BorrowChecker`、`MoveChecker`、`DropChecker`、`MutChecker`
**变成命题生成器**——不是消失，换身份。它们生成命题，管道验证命题。

### 品牌树

RFC-009 的借用来源与权限机制形式化为品牌树。

**令牌语义——冻结优先，非复制优先**：

`&T` 和 `&mut T` 的本质区别不是"能不能复制"，是"允不允许同时有写"：

```
ReadToken(T)： 授予只读权限，同时冻结源数据 T——任何 WriteToken(T) 在此期间
              不可获取。冻结是 ReadToken 的首要语义。Dup（可复制）是冻结的推论：
              因为数据已被冻结（无突变可能），多份只读视图天然安全。

WriteToken(T)：授予独占读写权限。因为存在写，任何其他令牌（读或写）都不可共存。
              不实现 Dup（线性类型）是独占的推论。
```

**因果关系**：

```
ReadToken 存在 → 源数据冻结 → 多份只读安全 → Dup
                      ↓
              WriteToken 被拒绝（borrow_conflict 系统谓词强制）
```

不是：

```
ReadToken 有 Dup → 可以有多个 → 顺便检查冲突  ← 因果倒置
```

```
BrandTree:
  nodes: Map<BrandId, BrandNode>

BrandNode:
  id: BrandId               # "#42"、"#42.field_x"
  kind: ReadToken | WriteToken
  owner: Operand            # 根所有者，负责数据保活
  source_var: Operand       # 直接来源绑定或参数
  access_path: FieldPath    # 从根所有者起算的字段访问路径
  task_scope: Option<NodeId> # 借用所属 TaskScope 的 close 节点
  parent: Option<BrandId>   # 派生关系的父节点
  children: Set<BrandId>    # 派生子令牌
  consumers: Set<NodeId>    # 消费该令牌的 DAG 节点
  ref_count: usize          # ReadToken 冻结期间的安全副本数
```

**冲突判断**——冻结保证的执行机制：

```rust
fn conflicts(a: &BrandNode, b: &BrandNode) -> bool {
    // 冲突条件：同源 + 至少一方是写 + 品牌路径重叠
    // 这意味着：
    //   1. ReadToken vs ReadToken → 无冲突（都是只读，无突变）
    //   2. WriteToken vs ReadToken → 冲突（写破坏了读的冻结保证）
    //   3. WriteToken vs WriteToken → 冲突（两个写不可共存）
    a.owner() == b.owner()
        && (a.is_write() || b.is_write())
        && (a.access_path.is_prefix_of(b.access_path)
            || b.access_path.is_prefix_of(a.access_path))
}
```

O(depth) 字符串前缀比较，深度 ≤ 3。常数级。
根所有者不同，或字段路径可证互不重叠时，不生成冲突；所有者同一性、写权限或路径关系无法确定时，对应义务返回
`Unproven`。

### 反向 BFS 活性分析

本算法引入「令牌创建时间」维度。令牌活性是**区间** `[created_at, last_use]`，不是反向可达集；
写操作只在令牌的活性区间内才构成冲突——这覆盖「写先、借用后」的合法顺序
（§2.4 语义：参数令牌调用结束释放），避免将其误报。

```
算法：check_borrow(token, node, dag, brand_tree)

输入：
  token: 需要检查的 WriteToken
  node:  写操作所在的 DAG 节点

输出：Proved | Disproved | Unproven

算法：
  # 快速通道：反向 BFS
  unsafe = empty_set
  queue = brand_tree.consumers(token)

  while queue not empty:
    cur = queue.pop()
    unsafe.add(cur)

    for each pred in dag.predecessors(cur):
      # 结构切断：break 不穿越
      if pred 是 break 边:
        continue

      # 回边 → 检查是否需要 SMT fallback
      if pred 是回边:
        path_cond = 写节点 node 的路径条件   # 判定目标为写节点自身条件
        loop_cond = 循环条件
        # 先看结构上能否切断（对应的 break 已切断路径 → 不会走到这）
        # 再看路径条件
        if path_cond 非空:
          result = smt_fallback(path_cond, loop_cond)   # ← 慢速通道
          if result == Proved:
            continue                    # 逻辑切断
        # 无路径条件或切断命题未获 Proved → 穿越回边
        # fall through

      if pred ∉ unsafe:
        queue.push(pred)

  # 判定（写先、借用后）
  # node < created_at(token) → 写发生时令牌尚不存在 → Safe
  if node ∈ unsafe and created_at(token) ≤ node:
    candidate = 冲突反例候选
    proposition = 写操作与活跃令牌冲突
  else:
    candidate = 无冲突结构证明候选
    proposition = 写操作不与活跃令牌冲突
  return Kernel::check(Γ, candidate, proposition, signature)


smt_fallback(path_cond, loop_cond):
  # 仅在回边 + 有路径条件时调用
  # SMT producer 只交候选证明，内核给出三值结论
  candidate = smt_producer(path_cond ⇒ !loop_cond)
  return Kernel::check(Γ, candidate, path_cond ⇒ !loop_cond, signature)
  # Proved → 逻辑切断
  # Disproved / Unproven → 不切断，回边穿越
  # unknown / 超时 / 预算耗尽 / 证书缺步 → Unproven
  # unsat 不直接映射为 Proved，sat 不直接映射为 Disproved。
```

最终结论遵循 RFC-027 的失败关闭契约：

| 结果        | 借用检查行为                                             |
| ----------- | -------------------------------------------------------- |
| `Proved`    | 接受对应借用、写入或 Release 义务                        |
| `Disproved` | 拒绝编译，给出经内核确认的反例、冲突路径与源码位置       |
| `Unproven`  | 拒绝编译，给出未解命题、原因与源码位置，不当作无冲突处理 |

正常代码生成只消费
`Proved`。`Disproved`、`Unproven`、producer 不可用与预算耗尽均不产生安全放行；运行时检查或自动串行不替代借用证明。

BrandNode 增加字段：

```
BrandNode:
  ...
  created_at: NodeId         # 令牌创建节点（borrow 区间的左端点）
```

O(N)，其中 SMT 调用次数 = 回边数 × 有路径条件的回边比例。实际代码中 SMT 调用极为罕见——仅 `while`
循环体内、有精化类型变量的路径条件时触发。

### 路径条件收集

由 RFC-027 §3.2-3.3 已有机制提供：

- **if guard**：`if y > 0` → true 分支压入 `y > 0`
- **match 模式**：`if let Some(v) = opt` → 分支内压入 `opt == Some(v)`
- **赋值**：`i += 1`，编译器维护变量值域信息
- **while cond**：循环体内压入 `cond == true`

每个 DAG 节点携带一个路径条件集合。反向 BFS 回边时，取写节点的路径条件，由 producer 构造候选证书，再由内核判断是否排除下一轮循环入口条件。

路径条件的传播规则：

1. **路径条件附着在写节点自身**：分支内写操作 W 携带其分支条件（`if i == n { W }` → path_cond(W) =
   `i == n`）。反向 BFS 穿越回边时，证明管道判定的是
   `path_cond(W) ⇒ !loop_cond`（能走到 W 的路径必然退出循环 → 下一轮
   consumer 不可达 → 切断），不是回边节点的路径条件。
2. **join 保守清空**：if/else 汇合点不携带分支内路径条件（两分支条件析取后
   通常不可判定，直接清空）。汇合点之后的写操作 path_cond 为空 → 回边穿越。
3. **路径条件语义化**：path_cond 是 ConstExpr（RFC-027 §3.2 语义），不是
   源码文本；smt_cut 将其翻译为 SMT 约束，所得候选证书仍须经内核检查。
4. **无路径条件 → 回边直接穿越**（unsafe），不调用 SMT。

### 与 RFC-027 的接口

借用系统谓词和用户谓词共享同一条证明管道——区别在于**主力证明策略**不同：

| 查询类型 | 命题来源       | 主力策略                     | Fallback                |
| -------- | -------------- | ---------------------------- | ----------------------- |
| 类型等式 | 类型检查器     | 结构等价                     | —                       |
| 用户谓词 | 程序员类型标注 | SMT                          | 程序员证明函数          |
| 借用冲突 | 编译器自动生成 | **DAG 结构分析（快速通道）** | SMT producer + 内核检查 |

SMT 求解器在借用检查中的角色是**不可信 producer**。只在 while 回边需要逻辑切断时调用；其候选结果不绕过
`Kernel::check`。线性代码与结构可切断的分支在快速通道生成证据，O(N) 反向 BFS 不消耗 SMT 搜索预算。

### 与现有代码的关系

| 现有组件                   | 处理                                               |
| -------------------------- | -------------------------------------------------- |
| `BorrowChecker`            | 变为 `BorrowPredicateEmitter`——生成借用的霍尔命题  |
| `MoveChecker`              | 变为 `MovePredicateEmitter`——生成 `¬moved(v)` 命题 |
| `DropChecker`              | 同上——生成 Drop 相关命题                           |
| `MutChecker`               | 同上——生成 `is_mut(v)` 命题                        |
| `ControlFlowAnalyzer`      | 不再需要——管道统一处理                             |
| `liveness_analysis`        | 保留——Drop 插入仍需要变量活性信息                  |
| `ir_gen.rs` Release 硬编码 | 删除——Release 位置由 DAG 消费者分析驱动            |

### NLL 与迭代边界

令牌活性是**区间** `[created_at, last_use]`，不是反向可达集。`created_at` = 令牌创建节点；
`last_use` = 消费者分析的最大消费节点。写操作 W 与令牌 T 冲突的充分必要条件：
`conflicts(T, W) ∧ created_at(T) ≤ node(W) ∧ node(W) 可前向到达 last_use(T)`（反向 BFS 判定）。
「写先、借用后」的合法顺序由 `created_at(T) ≤ node(W)` 直接排除，无需任何特殊规则。

**令牌死亡时刻 = 最后使用点（NLL），非词法作用域末尾。**

这是消费者分析的自然推论：消费者的位置定义了令牌的最后使用。`use(v)` 是 `v` 的消费者 → `v` 在
`use(v)` 之后即刻死亡。不需要额外的 `{}` 或 `drop()` 来提前结束令牌生命。

**循环迭代边界是令牌副本的死亡线。** 三条规则：

```
规则 1：循环内声明的变量在每次迭代结束时自动死亡。
        for 的每次迭代是新绑定（语言设计保证），loop 同理。

规则 2：品牌树 ref_count 在循环头只计入循环外创建的副本。
        循环内 Dup 产生的新副本，ref_count 在迭代边界清零。

规则 3：反向 BFS 穿越回边时，不携带当前迭代的活性信息。
        只携带循环头处的 ref_count（即：循环外的副本）。
```

实例：

```yaoxiang
loop {
    view: &Point = &data              # 每次迭代创建新的只读令牌
    use(view)                         # consumer：view 的最后使用
    data.push(4)                      # ✅ 最后使用之后写入，回边不携带本轮 view
    # 迭代边界：view 死亡；下一轮重新创建令牌。
}
```

此设计不需要额外的"循环保守存活"规则。反向 BFS 从消费者出发，消费者在循环体内 → 活性被限制在当前迭代内 → 回边不穿越。与 RFC-009a
§用例分析的循环示例完全一致。

### TaskScope 存活边界与 close

子任务捕获 `&T` 或 `&mut T`
时，借用活性 DAG 把任务提交点、任务体内的消费者和 TaskScope 的 close 节点连接起来。作用域借用不得越过该 close 节点；返回或存储到更长生命周期位置的值必须另行证明其来源与所有权。

- 根所有者的活性覆盖整个 TaskScope，至少延续到 close 完成；
- `&T` 捕获把来源路径的只读冻结延续到 close，多个相容只读借用可以共存；
- `&mut T` 捕获要求各子任务的写字段路径互不重叠，父任务在 close 前不取得冲突能力；
- 单个 Future 的 join 或读取只结算对应任务，不提前恢复仍由其他子任务借用的父路径；
- 来源、所有者或路径互斥无法证明时返回 `Unproven`，可核冲突返回
  `Disproved`，编译器不改写为共享值或自动串行。

TaskScope
close 先完成**全部已提交子任务**的 join，再结算子任务借用、捕获环境与作用域资源。全部子任务结束后，编译器才回收作用域借用事实并恢复父路径的读取、写入或移动能力。错误结果按 RFC-024 的提交序规则传播，但错误选择不跳过任何子任务的 join。

嵌套 TaskScope 复用同一份所有者、来源和字段路径事实。内层 close 完成全部内层子任务 join 后恢复外层任务的能力，外层 close 随后执行相同结算；内层提前退出不会绕过外层尚未完成的子任务。

借用活性 DAG 只表达上述证明事件及其可达性。任务何时运行由 RFC-024 的 Future、join 和运行时依赖决定；close 是必须完成的语义边界，不是按变量名生成调度边的依据。

### 正常、`return`、`?` 与嵌套退出结算

`?`
是提前返回——作用域的正常出口之外多了一条退出路径。令牌必须在这条路径上被释放，释放顺序错误即 UB。

**Release 指令由作用域分析生成，不是硬编码在 Call 之后。**

编译器为每个作用域维护出口点列表：

- `}`（作用域正常结束）
- `?`（错误传播，提前 return）
- 显式 `return`
- 嵌套块与嵌套 TaskScope 的退出

在每个出口点，按声明逆序（LIFO）插入该作用域内所有活跃令牌的 Release 指令，并按各自类型结算 Drop。品牌树的父子关系自动处理派生令牌的级联释放。包含 TaskScope 时，退出路径先完成对应 close 的全部 join，再恢复父能力并继续外层结算；正常结束、`return`、`?`
与嵌套退出共用这条规则。

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)    # 返回子令牌 &Float + 父令牌 &Point
}

use_case: (p: Point) -> Result<(), Error> = {
    (x_ref, p_ref) = p.get_x()
    validate(x_ref)?             # 如果 ? 传播：
    # 品牌树知道 x_ref 是 p_ref 的派生（#42.field_x 是 #42 的前缀）
    # 释放顺序：x_ref（子）→ p_ref（父）→ LIFO 自动满足
    p.modify()                     # WriteToken——所有 ReadToken 已释放
    Ok(())
}
```

实现位置：保留在 `ir_gen.rs`，改为作用域驱动——不引入新 compiler pass。

| 操作                     | 设计估算 | 触发条件                      |
| ------------------------ | -------- | ----------------------------- |
| 冲突判断                 | O(1)     | 每次需要令牌                  |
| DAG 消费者查询           | O(1)     | 每次需要令牌                  |
| 反向 BFS（快速通道）     | O(N)     | 每次需要令牌，N = 块内节点数  |
| SMT 逻辑切断（fallback） | ~1ms     | while 回边 + 写节点有路径条件 |

> 上表复杂度为**设计估算，未经实测**；「~1ms」是量级预期而非测量值，
> 实现落地后以可观测性数据校准。

SMT
fallback 仅在 while 回边需要逻辑切断、写节点具有路径条件时触发。无路径条件时直接保留回边事实，不调用 SMT。

和 RFC-027 用户谓词的关系：两者共享 producer、内核和预算上限（RFC-027
§8）。借用系统谓词优先使用结构分析，只在逻辑切断时请求 SMT 候选证书；任何候选都经内核检查。

线性代码无回边，只执行 O(N) 反向 BFS。循环与路径条件触发的 producer 搜索受 RFC-027 预算约束。一次 BFS 结果可缓存供同一令牌的多次查询复用。

### 错误信息设计

**核心原则：错误信息只出现用户写过的符号。**

Rust 和借用相关的错误分两类：

**变量级错误**：E0597（活得不够长）、E0502（可变+不可变同时借用）、E0499（多次可变借用）。Rust 已经是标杆——变量名+行号，不出现
`'a`。YaoXiang 精确度持平。信息全在品牌树里：令牌创建点、消费者位置、请求点。

**签名级错误**：E0623（lifetime mismatch）、E0106（missing lifetime
specifier）、E0477（不满足 required lifetime）。围绕 `'a` 展开。YaoXiang
**不存在这类错误**——签名里没有 `'a`。不是"报不出来"，是用户没写过的东西不用报。

函数内冲突示例：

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

（与 Rust E0499 精确度持平——变量名+行号，不出现品牌 ID。）

函数间逃逸示例：

```
错误：`num`（第 4 行）持有的数据来源之一是 `default_str`（第 3 行），
但 `default_str` 在第 6 行失效，`num` 在第 5 行仍在被使用。

考虑：把 `default_str` 的所有者移到覆盖全部使用点的外层作用域，或改用具有公开 Dup/Drop 与活性契约的标准库共享句柄类型。
```

（与 Rust E0597 精确度持平。品牌摘要知道 `num` 有两条来源路径——编译器中已有，错误措辞可用。）

---

## 与父 RFC 的接线

RFC-009 定义 Move、借用权限、来源与资源契约；本 RFC 定义品牌树、借用活性 DAG、反向 BFS 与出口结算。RFC-024 定义 TaskScope 的任务、结果与错误协议；本 RFC 只把 close 作为借用存活边界。RFC-027 定义统一证明内核与三值结果，本 RFC 不另设可信判定入口。

---

## 权衡

### 优点

1. **类型签名不含命名生命周期**：`#42` 就是
   `'42` 的内部编码。返回来源与字段路径作为调用契约公开，品牌 ID 不暴露给程序员。

2. **概念统一**：借用检查和用户谓词共享同一条证明管道——`{P} op {Q}`，管道验证 P。Curry-Howard 一致。

3. **零新分析框架**：不引入新分析框架。用户不感知"借用检查器"的存在——就像用户不感知"类型检查器"的实现细节。

4. **错误信息只含用户写过的符号**：少了一整个维度的错误类别（E0623、E0106、E0477——全部围绕
   `'a`）。变量级错误与 Rust 精确度持平。

5. **结构优先且失败关闭**：反向 BFS + break 切断 +
   经内核检查的 SMT 逻辑切断。无法证明的形态返回 `Unproven`，不静默放行。

### 缺点

1. **不是新发明**：品牌 ID 做的事和 `'a`
   完全一样——编译器内部的约束求解复杂度没有消失，只是编码方式从"变量名+约束集"变成了"品牌路径+前缀匹配"。对终端用户的差异仅在于签名里不写
   `'a`。

2. **全新实现**：品牌树在代码中仅存概念，需从头实现。BorrowChecker、ControlFlowAnalyzer 被替换。

3. **producer 能力边界**：部分 while 路径条件需要 SMT
   producer 提供候选证书。producer 不可用或证据不完整时返回 `Unproven`，合法程序也可能需要重构。

4. **极少数模式需重构**：编译器自动证明覆盖不了的跨分支借用，用户需重构代码。和 Rust `'a`
   的兜底不同：Rust 有 `'a` 当笔（标注即能过）；YaoXiang 的兜底（证明函数）不是 MVP。

---

## 替代方案

| 方案                       | 为什么不选                                                                            |
| -------------------------- | ------------------------------------------------------------------------------------- |
| 实现完整 Rust NLL          | YaoXiang 的设计约束（无遮蔽、for 新绑定）已消除 NLL 主要复杂度来源，不需要 CFG 不动点 |
| 保持当前（硬编码 Release） | 不够——用户必须手动管理令牌作用域                                                      |
| 只在 spawn 块做分析        | 不够——非 spawn 代码中的令牌使用是大多数                                               |
| GC 替代借用检查            | 违反语言设计原则——YaoXiang 无 GC                                                      |

---

## 实现阶段

| 阶段    | 内容                                                      | 依赖                      |
| ------- | --------------------------------------------------------- | ------------------------- |
| Phase 1 | 品牌树数据结构实现                                        | —                         |
| Phase 2 | 系统谓词生成器（Borrow/Move/Drop/Mut → 命题）             | Phase 1                   |
| Phase 3 | 反向 BFS 活性分析 + 管道接入（分层 1）                    | Phase 2                   |
| Phase 4 | 路径条件收集 + SMT 逻辑切断（分层 2）                     | Phase 3 + RFC-027 Phase 2 |
| Phase 5 | Release 指令改为 DAG 消费者驱动                           | Phase 3                   |
| Phase 6 | 删除 ControlFlowAnalyzer、重构 BorrowChecker              | Phase 4                   |
| C1 接线 | 所有者/返回来源、字段路径、TaskScope close 与三值失败关闭 | Phase 1–5 + RFC-024/027   |

---

## 开放问题

- [x] **品牌树在循环展开时的 `ref_count`
      跨迭代语义**——走 NLL：令牌在最后使用后死亡。循环内绑定的副本在迭代边界死亡，反向 BFS 不携带跨迭代活性。详见 §NLL 与迭代边界。
- [x] **正常、`return`、`?`
      与嵌套退出上的令牌释放顺序**——Release 由作用域分析驱动（保留在 ir_gen.rs）。每个作用域出口点按 LIFO 释放活跃令牌。品牌树父子关系自动处理级联释放；TaskScope 先完成 close。详见 §正常、`return`、`?`
      与嵌套退出结算。
- [x] **TaskScope 借用何时恢复父能力**——close 完成全部子任务 join 后才恢复；正常、`return`、`?`
      与嵌套退出共用该边界。
- [ ] 证明函数语法（远期，非 MVP——不阻塞任何 Phase）

---

## 参考文献

- [RFC-009: 所有权模型设计](009-ownership-model.md) — 父 RFC
- [RFC-027: 编译期谓词与统一静态验证](027-compile-time-evaluation-types.md) — 证明管道
- [RFC-010: 统一类型语法](010-unified-type-syntax.md) — `{}` 语义
- [RFC-024: 基于 spawn 的结构化并行语义](024-concurrency-model.md) —
  TaskScope、Future 与动态任务依赖；不承担借用活性 DAG 的语义

---

## 生命周期与归宿

| 状态       | 位置                        | 说明             |
| ---------- | --------------------------- | ---------------- |
| **已接受** | `docs/design/rfc/accepted/` | 成为正式设计文档 |

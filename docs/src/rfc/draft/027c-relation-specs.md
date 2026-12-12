---
title: 'RFC-027c: L2 关系规格（程序等价、细化与翻译验证）'
status: '草案'
author: '晨煦'
created: '2026-12-07'
updated: '2026-12-12'
issue: '#603'
group: 'rfc-027'
impl_status: 'not-started'
---

# RFC-027c: L2 关系规格（程序等价、细化与翻译验证）

> **父 RFC**：[RFC-027: 编译期谓词与统一静态验证](../accepted/027-compile-time-evaluation-types.md)
>
> **依赖**：[RFC-011c: 完整 Π/Σ 核心](./011c-dependently-typed-core.md)（证明项与程序逻辑的载体）、
> [RFC-010: 统一类型语法](../accepted/010-unified-type-syntax.md)、
> [RFC-010b: 模式匹配完备性](../accepted/010b-pattern-matching-completeness.md)、
> [RFC-027a: 终止检查的显式测度](../accepted/027a-termination-explicit-measure.md)、
> [RFC-039: 编译器架构](../accepted/039-compiler-architecture.md)。
>
> **状态**：草案。027 的规格/内核契约保持不变；L2 的语义对象与证明义务在本文定义。
>
> **评审前置**：本文与 RFC-011c 同批评审。011c 提供语言/证明项核心，027c 提供程序逻辑与关系语义。

## 1. 摘要

本文定义 **L2 关系层**：程序与程序之间的规格，包括观察等价、细化、迹等价与翻译验证。

规格表面沿用既有三条规则：

1. `Name: Type = { ... }` 或 `Name: (params) -> Type = { ... }` 命名类型/类型族；
2. 证明是返回命题类型的函数；
3. 前置 = 参数类型；后置 = 返回类型。

027c 新增的是**语义对象与证明义务**：程序被 lowering 为编译器内部的顺序核心 `Stmt`，状态
`State`、迁移关系 `Exec`、Hoare 判断 `Hoare`、关系 Hoare 判断 `RelHoare`、行为细化 `Refines` 与等价
`Equiv` 作为 prelude 类型给出。源码关键字集合保持不变；`Hoare`/`Equiv`
等名字是 prelude 类型名，基础规格只写 `Type` 家族与证明函数。

证明项由 RFC-011c 的内核检查；符号执行、SMT、proof search 属 TCB 外 producer；`unsat` 不构成
`Proved`。Hoare/关系 Hoare 规则作为归纳定义给出，内核检查推导；规则相对 `Exec`
的可靠性是元定理，列入信任面并接受对抗测试。

## 2. 动机

### 2.1 现有 RFC-027 的覆盖

RFC-027 覆盖单程序的精化断言与编译期谓词：参数/返回值上的谓词、路径条件 Γ、循环不变式、终止测度。它足以写「输入满足
`Positive`，输出满足 `NonNegative`」这类性质。

L2 要回答另一类问题：**两个程序的关系**。典型场景：

- 业务：优化实现 `total_opt` 与参考实现 `total_ref` 在所有购物车上给出相同总价；
- 数据结构：`append` 保持长度、`sort` 保持多重集；
- 物理/控制：两个积分器在相同步长下保持同一能量界，或实现与参考模型在容差内等价；
- 编译器：源程序与 IR、IR 与机器码的逐次翻译验证。

这些规格的命题体含多个函数调用，超出 RFC-027「单程序精化」的正文范围。把关系语义塞进 027 会让 027 的契约变得不可评审；设计纲要 §9.7 已裁决用子 RFC-027c 承载。

### 2.2 设计要求

1. **规格表面保持三条规则**：关系规格用 `Type` 家族 + 证明函数写；不引入
   `theorem`/`requires`/`ensures`/`invariant`/`equiv` 关键字。
2. **证明项进内核**：关系证明是 011c 的项，由同一个 dependent type checker 检查；不另造验证器。
3. **语义对象显式**：程序、状态、迁移、行为、细化、等价、翻译验证都有类型与判断；实现不靠隐式约定。
4. **自动化可替换**：符号执行、SMT、proof search 都产出候选证明/反例；内核是唯一出口。
5. **作用域可声明**：全称、有界/业务域、性质三档在规格类型里表达；有界验证附覆盖率证书。
6. **兼容**：现有 RFC-027 的 pre/post/精化是 027c 的性质/偏正确性片段；旧程序行为保持不变。

### 2.3 非目标

- 不实现编译器后端或翻译验证的具体 pass；本文只定接口与证明义务；
- 不实现并发、IO、资源协议的完整逻辑（阶段 6）；
- 不引入新关键字或第二套文件后缀；
- 不验收「规格是否符合业务意图」；规格由人确认；
- 不声称关系 Hoare 逻辑相对操作语义的可靠性已经形式化证明；本文给出规则与信任边界。

## 3. 设计目标与规则预算

### 3.1 目标

| 目标     | 判据                                                                             |
| -------- | -------------------------------------------------------------------------------- |
| 表达力   | 能写 `total_opt ≡ total_ref`、`append` 保长、`step` 动量后置、`source ≡ IR` 接口 |
| 可检查   | 关系证明是 core term；内核按 011c 规则检查                                       |
| 可自动化 | 纯函数/有界/结构归纳先落地；全称等价随后扩展                                     |
| 可信     | producer 在 TCB 外；`unsat` 不构成 `Proved`；反例经内核确认                      |
| 兼容     | 三条规则不变；027 的契约不变；旧 accepted 程序行为保持                           |
| 可诊断   | 缺不变式/缺合约/作用域覆盖不足/关系失败各给一般规则 + 最小反例 + 修法            |

### 3.2 规则预算

本文的目标是**零新语法**。新增内容限于 prelude 类型与证明义务：

1. **语法规则集合保持原样**：三条规格规则、两条约定沿用设计纲要 §5.1a。
2. **新增 prelude 类型名**：`State`、`Stmt`、`Exec`、`Hoare`、`RelHoare`、`Refines`、`Equiv`、`TransVal`。这些名字属库，源码关键字集合保持不变。
3. **删除的限制**：无。027c 不新增关键字，也不删除 027 的规则。

按规则预算门禁逐条回答：

| 问题                                | 回答                                                                                     |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| 加了哪条规则？删了哪条旧规则？      | 语法规则零新增；新增的是 prelude 语义对象与证明义务；027 的规则集合保持不变              |
| 是否现有规则的局部 desugar？        | 是：关系规格写成 `Type` 家族；证明写成函数；Hoare/关系 Hoare 是 prelude 判断，不新增表面 |
| 能否写出 3 个跨域例子？             | 能：§7 给购物车（业务）、`sum/append`（数据结构）、抛体（物理）三个；翻译验证给接口      |
| 新用户/AI 的预测成本？              | 基本规格表面保持三条规则；关系判断属库/自动化，不要求业务作者手写                        |
| 错误能否一句话说清一般规则 + 反例？ | 能：§8.6 给每类错误的形状                                                                |

**已知代价**：

- 程序 lowering 与 VC 生成是信任面；lowering 错会把证明挂到另一个程序上；
- 关系 Hoare 逻辑的自动化不完整；全称等价与迹等价的成本高；
- 有界验证需要覆盖率证书；业务域边界由人给定；
- 程序逻辑规则相对 `Exec` 的可靠性是元定理，需要审计/测试；
- 规格意图由人确认；编译器只验收「相对规格」的正确性。

## 4. 规格表面

### 4.1 三条规则与两条约定

沿用设计纲要 §5.1a：

| 类别   | 内容                                                                         |
| ------ | ---------------------------------------------------------------------------- |
| 规则 1 | `Name: Type = { ... }` 或 `Name: (params) -> Type = { ... }` 命名类型/类型族 |
| 规则 2 | 证明是返回命题类型的函数                                                     |
| 规则 3 | 前置 = 参数类型；后置 = 返回类型                                             |
| 约定 1 | 大写类型、小写函数                                                           |
| 约定 2 | 一个概念一种写法；只留 canonical                                             |

关系规格用规则 1 写命题类型，用规则 2 写证明函数。`Hoare`/`Equiv`
等名字属 prelude 类型，业务规格只写 `Type` 家族。

### 4.2 程序等价规格

业务等价写成值级命题：

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }
total_opt: (cart: Cart) -> Money = { ... }

TotalOptEquiv: (cart: Cart) -> Type = {
    amount_eq: Eq(total_opt(cart).amount, total_ref(cart).amount),
    currency_eq: Eq(total_opt(cart).currency.code, total_ref(cart).currency.code),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

- 命题体含两个业务函数调用；027c 定义它们的程序语义与关系证明义务；
- 证明函数是 011c 的项；内核检查；
- 规格没有引入 `equiv` 关键字；`==` 是值相等。

### 4.3 前置/后置规格

单程序规格沿用 RFC-027 的精化类型：

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
NonNegative: (x: Int) -> Type = { x >= 0 }

g: (x: Positive(x)) -> Int = { ... }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

- 实现体就是偏正确性证明的载体；编译器生成 Hoare 义务；
- 循环不变式用变量的精化类型写（RFC-027 §6），不引入 `invariant` 关键字；
- 终止用测度/结构递归（RFC-027a），不引入 `decreases` 关键字。

### 4.4 作用域：全称、有界、性质

三档作用域由规格类型表达，工具在诊断中报告：

| 作用域 | 规格形态                                        | 证明义务                     |
| ------ | ----------------------------------------------- | ---------------------------- |
| 全称   | 对所有输入证明关系                              | 归纳/不变式/关系 Hoare；最难 |
| 有界   | 规格类型带域谓词（如 `cart.items.length <= N`） | 域内证明 + 覆盖率证书        |
| 性质   | 只证不变量（如库存非负、总额=明细和）           | 单程序 Hoare；最便宜         |

有界验证的覆盖率证书由 producer 产出、内核检查其命题；证书缺失即 `Unproven`，不放行。

### 4.5 关系规格的三种写法

1. **值级关系**：`f(x) == g(x)` 或 `Eq(f(x), g(x))`；适合纯函数、可观察结果；
2. **行为细化**：`Refines(f, g)`（库类型）；适合允许更多行为的参考实现；
3. **翻译验证**：`TransVal(source, ir)`（库类型）；适合编译器逐 pass 验证。

业务作者通常只写第 1 种；第 2/3 种用于库作者/编译器。

## 5. 语义对象

### 5.1 分层

L2 的语义对象分三层：

| 层   | 内容                                                   | 归属                     |
| ---- | ------------------------------------------------------ | ------------------------ |
| 源级 | 函数、记录、精化类型、`Type` 家族、证明函数            | 规格表面（三条规则）     |
| 核心 | `Stmt`/`Expr`/`Program`；编译器 lowering 后的顺序核心  | 编译器内部；q=0 擦除     |
| 判断 | `Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal` | prelude 类型；Proof 空间 |

源级函数体由编译器 lowering 为
`Stmt`。L2 的证明义务针对 lowering 后的程序；源级类型/精化继续作为规格表面。lowering 与 VC 生成属编译器信任面（§8.1），内核检查 lowering 后程序上的证明项。

### 5.2 State、Outcome、Heap

```yaoxiang
VarName: Type = { name: String }
FuncName: Type = { name: String }
Loc: Type = { id: Int }
Value: Type = {
    int: (Int) -> Self,
    bool: (Bool) -> Self,
    float: (Float) -> Self,
    ref: (Loc) -> Self,
    void: () -> Self,
}
Heap: Type = { ... }          # 抽象：alloc/read/write/valid
World: Type = { ... }         # 阶段 6：IO/资源；v1 为空
State: Type = {
    locals: Map(VarName, Value),
    heap: Heap,
    world: World,
}
Outcome: Type = {
    state: State,
    result: Value,
}
```

- `State` 是数据记录；`Exec` 是状态迁移关系；`World` 在阶段 6 扩展为资源/IO 世界；
- 堆操作以 `Heap` 的抽象接口给出：`alloc`、`read`、`write`、`valid`；具体布局属实现轮；
- 运行期表示由 011c 擦除规则决定：`State`/`Outcome` 是 Data；`Exec`/`Hoare` 是 Proof，擦除；
- `World` 为空时，L2 覆盖纯函数 + 堆的顺序程序；IO/资源在阶段 6。

### 5.3 Expr、Stmt、Program

```yaoxiang
Op: Type = { add: () -> Self, sub: () -> Self, mul: () -> Self, eq: () -> Self, lt: () -> Self }
Expr: Type = {
    lit: (Value) -> Self,
    var: (VarName) -> Self,
    bin: (Op, Expr, Expr) -> Self,
    call: (FuncName, List(Expr)) -> Self,
}
Stmt: Type = {
    skip: () -> Self,
    assign: (VarName, Expr) -> Self,
    seq: (Stmt, Stmt) -> Self,
    if: (Expr, Stmt, Stmt) -> Self,
    while: (Expr, Stmt) -> Self,
    call: (VarName, FuncName, List(Expr)) -> Self,
    ret: (Expr) -> Self,
    alloc: (VarName, Expr) -> Self,
    read: (VarName, Expr) -> Self,
    write: (Expr, Expr) -> Self,
}
Function: Type = { params: List(VarName), body: Stmt }
Program: Type = { funcs: Map(FuncName, Function) }
```

- `Expr`/`Stmt`/`Program` 是编译期对象（q=0，擦除），不进入运行期布局；
- `Value`/`State`/`Outcome`/`Heap` 是运行时数据；
- 构造子形态沿用 RFC-010 的变体规则；核心语法由 prelude 提供，源码作者不直接写；
- `Stmt` 是顺序核心；并发、IO、资源为阶段 6 扩展。

- 这 11 个构造子是语义核心，不是源语言语句的全集：闭包、模式匹配、`for`、记录与元组、方法调用、泛型实例化等源级形态都要先 lowering 成它们。lowering 属 L2 信任面（§8.1）：它的范围没有规格时，「示例通过内核检查」证明的可能是另一个程序。v1 的 lowering 范围与范围外的源级形态清单（遇到即报
  `Unproven`，不做近似翻译）在 P4.1 定稿；验收示例一律从 YaoXiang 源程序经真实 lowering 得到，不手写
  `Stmt`。

### 5.4 Exec：操作语义

`Exec(p, c, s, o)` 是「程序 p 中语句 c 从状态 s 运行到结果 o」的大步关系，属 Proof 空间：

```text
Exec : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
```

规则（构造子）覆盖：

| 语句                   | 规则                                                                   |
| ---------------------- | ---------------------------------------------------------------------- |
| `skip`                 | `Exec(p, skip, s, Outcome(s, void))`                                   |
| `assign`               | 求值 `e` 得 `v`；更新 locals；kill 依赖该变量的 Γ 事实                 |
| `seq`                  | `Exec(p,c1,s,o1)` + `Exec(p,c2,o1.state,o)` ⇒ `Exec(p,seq(c1,c2),s,o)` |
| `if`                   | 守卫为真走 then，为假走 else                                           |
| `while`                | 守卫为假直接结束；为真执行体后递归                                     |
| `call`                 | 用 `p.funcs` 的函数体与实参构造新状态                                  |
| `ret`                  | 生成 `Outcome`                                                         |
| `alloc`/`read`/`write` | 堆接口；有效性与所有权义务（阶段 6 扩展）                              |

`Exec` 是归纳关系：发散的程序无有限推导，因此 v1 的 `Hoare`
默认**偏正确性**（有推导时后置成立）。总正确性另加 `Terminates`（RFC-027a 的测度/结构递归）。

### 5.5 行为、细化、等价

```text
Beh : (p: Program, entry: FuncName, s: State, o: Outcome) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
```

- `Beh(p, entry, s, o)` = 以 `entry` 的函数体与初始状态 `s` 运行到 `o`；
- `Refines(p1,e1,p2,e2)` =
  `(s: State) -> (o: Outcome) -> Beh(p1,e1,s,o) -> Beh(p2,e2,s,o)`；允许实现的行为集合落在参考实现允许的集合内；
- `Equiv` = `{ fwd: Refines(p1,e1,p2,e2), bwd: Refines(p2,e2,p1,e1) }`；双向细化；
- 对于确定性纯函数，`Equiv` 等价于同输入同输出；对于允许更多行为的参考实现，`Refines` 是单向关系；
- 发散/迹等价：v1 只对终止运行给 `Beh`；`Trace`/`TraceEq` 在阶段 6 定义（§10 Q2）。

### 5.6 TransVal：翻译验证

```text
TransVal : (src: Program, entry1: FuncName, ir: Program, entry2: FuncName) -> Type
```

`TransVal` 是 `Equiv`
在编译器 pass 上的实例：源程序与 IR 在相同输入上行为一致。翻译验证按 pass 逐次进行；每次证明由内核检查。后端移出 TCB 的前提是逐次验证成功；关系本身属规格，需人确认（§8.3）。

v1 只定义接口与证明义务；具体后端 pass、LLVM 语义与机器码模型属后续。

### 5.7 Hoare 与 RelHoare：prelude 判断

```text
Hoare : (P: (State) -> Type, c: Stmt, Q: (State) -> Type) -> Type
RelHoare : (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
```

- `Hoare` 是单程序偏正确性判断；构造子对应 §6.1 的规则；
- `RelHoare` 是两程序关系判断；构造子对应 §6.2 的规则；
- 两者是 **prelude 归纳类型**，证明项就是构造子组成的项；内核按 011c 的规则检查；
- 规则相对 `Exec` 的可靠性是元定理，列入信任面（§8.2）；内核检查的是推导，不检查元定理。

### 5.8 lowering 与 VC 生成

编译器把源级函数体 lowering 为 `Stmt`，并生成 `Hoare`/`RelHoare` 义务：

1. 源级 pre/post 精化 → 入口/出口状态谓词；
2. 循环/递归 → 不变式 + 终止义务；
3. 调用 → 合约实例；
4. 关系规格 → `RelHoare`/`Refines` 义务；
5. 义务交给 producer 搜索；成功后交内核检查；失败则 `Unproven`。

lowering/VC 生成属编译器信任面（§8.1）。VC 生成器产出的义务若与源程序不符，内核检查的证明会挂到另一个程序上；该风险由 lowering 的测试/审计承担。

## 6. 程序逻辑

### 6.1 Hoare 规则

`Hoare(P, c, Q)` 的构造子对应以下规则（偏正确性）：

| 规则             | 前提                                               | 结论                          |
| ---------------- | -------------------------------------------------- | ----------------------------- |
| skip             | `P -> Q`                                           | `Hoare(P, skip, Q)`           |
| assign           | `P -> Q[e/x]`                                      | `Hoare(P, x := e, Q)`         |
| seq              | `Hoare(P,c1,R)`、`Hoare(R,c2,Q)`                   | `Hoare(P, seq(c1,c2), Q)`     |
| if               | 两个分支各自保持                                   | `Hoare(P, if(b,c1,c2), Q)`    |
| while            | 不变式 `I`；`Hoare(I ∧ b, body, I)`；`I ∧ ¬b -> Q` | `Hoare(P, while(b,body), Q)`  |
| call             | 实参满足被调函数 pre；post 蕴含 Q                  | `Hoare(P, call(x,f,args), Q)` |
| conseq           | `P' -> P`、`Hoare(P,c,Q)`、`Q -> Q'`               | `Hoare(P', c, Q')`            |
| frame            | `Hoare(P,c,Q)`；`R` 与 `c` 的读写集不相交          | `Hoare(P ∧ R, c, Q ∧ R)`      |
| alloc/read/write | 堆接口的前置/后置（阶段 6）                        | 资源 Hoare                    |

- 赋值规则按「后置代入」生成验证条件；类型级精化与路径条件 Γ 由 elaboration 提供；
- 循环不变式来自变量的精化类型（RFC-027 §6）；终止另证（§6.6）；
- 调用规则要求被调函数的合约已登记；递归调用按测度/结构递归；
- `Hoare` 是偏正确性判断；总正确性 = `Hoare ∧ Terminates`。

### 6.2 RelHoare 规则

`RelHoare(R, c1, c2, S)` 描述两程序的关系：

| 规则      | 前提                                           | 结论                                             |
| --------- | ---------------------------------------------- | ------------------------------------------------ |
| seq       | `RelHoare(R,c1,c1',S)`、`RelHoare(S,c2,c2',T)` | `RelHoare(R, seq(c1,c2), seq(c1',c2'), T)`       |
| if        | 对应分支；守卫关系                             | `RelHoare(R, if(b,c1,c2), if(b',c1',c2'), S)`    |
| while     | 耦合不变式 `I`；两循环同步或单边               | `RelHoare(R, while(b,body), while(b',body'), S)` |
| call      | 两被调函数的合约关系                           | `RelHoare(R, call(...), call(...), S)`           |
| one-sided | 一侧为纯表达式；用求值结果细化另一侧           | 单边规则                                         |
| conseq    | 前后置加强/削弱                                | 关系后置                                         |
| frame     | 两侧共享的不相交状态                           | 关系帧                                           |

- 同步循环：两循环同迭代、耦合不变式；单边循环：一侧纯计算，另一侧循环；规则要求不变式覆盖所有迭代；
- 耦合不变式是二元状态谓词
  `(State, State) -> Type`。自动合成只是受限模板探索，不保证存在解——探索不出时由作者显式给出，否则编译错误（与宿主的测度探索同一条边界，RFC-027「6.1 设计原则」）；
- 关系 Hoare 是 027c 的内部判断；业务作者写的是 `Type` 家族命题。

### 6.3 Refines/Equiv 的证明

- 确定性纯函数：`Equiv(f,g)` 由函数外延 + 输入归纳证明；关系 Hoare 给出循环版本；
- `Equiv` 由 `RelHoare(Eq, body1, body2, Eq)` 得到；`Refines` 用单向关系；
- 允许更多行为的参考实现：`Refines` 只要求实现行为落入参考行为集合；`Equiv` 双向；
- 迹等价：`TraceEq` 阶段 6；v1 的 `Equiv` 覆盖终止运行的观察结果；
- 证明项由内核检查；关系规则是 prelude 构造子。

### 6.4 翻译验证

`TransVal(src, e1, ir, e2)` 的证明按 pass 生成：

1. 源程序与 IR 各 lowering 为 `Program`；
2. 生成 `Equiv`/`Refines` 义务；
3. producer 搜索关系证明；
4. 内核检查；
5. 通过则该 pass 的翻译验证成立；后端移出 TCB 的范围限定到已验证 pass。

v1 只定义接口与义务；后端 pass、LLVM 语义、机器码模型属后续。

### 6.5 VC 生成与内核

- VC 生成器把源级 pre/post、循环、调用、关系规格转成 `Hoare`/`RelHoare`/`Refines` 命题；
- producer（符号执行/SMT/proof search）搜索证明或反例；
- 内核检查证明项；`Proved` 的唯一出口是内核；
- `unsat` 只作提示；SMT 适配器需产出内核可检查的 proof term/lemma/证书；
- `sat` 模型需转成内核可判的反例，才成为 `Disproved`；
- 搜索失败 = `Unproven`：带未解命题、原因、位置；`Unproven` 不放行，也不渲染成「不成立」。

### 6.6 终止与总正确性

- v1 默认偏正确性；`Hoare` 只断言「有推导时后置成立」；
- 总正确性 = `Hoare ∧ Terminates`；`Terminates` 由 RFC-027a 的测度/结构递归给出；
- 循环终止：精化类型中的界（如
  `UpTo(n)`）+ 循环条件成立时测度非负、每条到达回边的路径上严格递减（RFC-027「6.1 设计原则」）；
- 递归终止：结构递归或显式测度；
- 发散/迹等价：阶段 6；v1 对发散程序只保证偏正确性，不保证等价。

### 6.7 堆、帧与资源

- 堆谓词 `heap_pts(l, v)`、`heap_valid(l)`；读写规则保证有效性与类型；
- `frame` 规则要求读写集不相交；别名/所有权由 RFC-009/009a 的 q/借用层提供；
- 资源协议（文件、锁、句柄）阶段 6；L2 的 `frame` 接口预留 `World`/资源谓词；
- 资源 Hoare 与顺序 Hoare 共用内核；不另造证明器。

### 6.8 作用域与覆盖率

- 全称：规格无域限制；证明覆盖所有输入；
- 有界：规格类型带域谓词；证明域内性质 + 覆盖率证书（枚举/归纳/抽象解释产出，内核检查）；
- 性质：只证不变量；单程序 Hoare 足够；
- 覆盖率证书是命题；缺失 = `Unproven`；证书由 producer 产出，内核检查。

### 6.9 自动化边界

- 先落地：纯函数、结构归纳、有界域、线性算术、循环不变式模板；
- 后扩展：全称关系等价、非线性算术、堆别名、并发；
- 自动化失败时，用户可写证明函数（三条规则 + prelude 引理）；不要求业务作者手写关系 Hoare；
- 规格意图由人确认；工具报告作用域、覆盖率、未解命题。

## 7. 示例

### 7.1 业务：购物车总价

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    amount_eq: Eq(total_opt(cart).amount, total_ref(cart).amount),
    currency_eq: Eq(total_opt(cart).currency.code, total_ref(cart).currency.code),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

证明轮廓：

- 对 `cart.items` 结构归纳；或对两实现的循环用 `RelHoare`；
- 耦合不变式：处理前缀相同、累计金额相同、折扣已应用；
- 算术/货币规范化交给 SMT producer；内核检查关系证明；
- 规格只写结果关系；关系 Hoare 属内部判断。

### 7.2 数据结构：循环不变式

```yaoxiang
UpTo: (n: Int, i: Int) -> Type = { 0 <= i <= n }
SumAt: (arr: Array(Int), i: Int, s: Int) -> Type = { s == sum(arr[0..i]) }
sum: (arr: Array(Int)) -> (r: SumAt(arr, arr.len, r)) = { ... }
```

- `SumAt`/`UpTo` 是变量精化类型；循环体赋值生成 `Hoare` 义务；
- 归纳步：`s + arr[i] == sum(arr[0..i+1])`；终止：`i` 严格递增且上界 `arr.len`；
- 该例是 RFC-027 §6 的 L2 片段；027c 将其纳入 `Hoare` 判断，关系版本用于两实现对比。

### 7.3 物理：抛体动量

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),
}
StepResult: (s: Projectile) -> Type = {
    next: Projectile,
    h: HorizontalMomentumConserved(s, next),
}
step: (s: Projectile) -> StepResult(s) = { ... }
```

- `step` 的后置是动量守恒命题；实现体生成 `Hoare` 义务；
- 浮点误差/容差由 P7 域库定义容差关系；v1 用 `Eq` 的精确版本，容差版本作为库关系；
- 关系版本：参考积分器与优化积分器的 `Refines`/`Equiv`。

### 7.4 翻译验证接口

```text
TransVal(src, entry1, ir, entry2)
```

- 每个 pass 生成一个 `TransVal` 义务；
- 证明通过后，该 pass 的翻译验证成立；
- 后端 pass 的实现属后续；v1 只验收接口与证明义务。

### 7.5 三域小结

| 域       | 规格                          | 证明手段                    |
| -------- | ----------------------------- | --------------------------- |
| 业务     | `TotalOptEquiv`               | 结构归纳 / 关系 Hoare + SMT |
| 数据结构 | `SumAt`/`UpTo`                | 循环不变式 + 终止测度       |
| 物理     | `HorizontalMomentumConserved` | 后置 Hoare + 代数           |
| 编译器   | `TransVal`                    | 关系 Hoare + pass 验证      |

## 8. 信任与边界

### 8.1 TCB

| 层               | 内容                                                                        | 信任理由                        | 失败后果           |
| ---------------- | --------------------------------------------------------------------------- | ------------------------------- | ------------------ |
| L0 内核          | 011c 的 dependent type checker / defeq / 宇宙 / 正性 / 消去                 | 小、纯、可审计                  | 假证明被接受       |
| L1 prelude       | `State`/`Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal` 的定义与规则 | 显式定义、审计、对抗测试        | 规则错误导致不可靠 |
| L2 lowering/VC   | 源级 → core；义务生成                                                       | 测试/审计；内核检查义务上的证明 | 源程序与义务不符   |
| L3 擦除/代码生成 | core → IR/机器码                                                            | 测试/审计                       | 运行期行为错       |

Producer（符号执行/SMT/proof search）在 TCB 外：只交候选；证书通过内核后才影响 `Proved`。

### 8.2 规则可靠性

- `Hoare`/`RelHoare` 规则相对 `Exec`
  的可靠性是元定理；v1 以对抗测试、变异测试、审计承担，未形式化证明；
- 规则作为 prelude 归纳类型定义；内核检查推导；规则实现错误属 L1 信任面；
- `Exec`/`State`/`Heap` 的语义定义属 L1；堆模型/别名规则变更需同提交更新测试与文档；
- 关系 Hoare 的可靠性依赖耦合不变式规则；单边/同步循环的规则各自测试。

- 源级 → `Stmt`
  的 lowering 相对 YaoXiang 语义的正确性属 L2 信任面：v1 以对偶测试承担（同一源程序经解释器执行的结果与
  `Exec` 的结果一致），未形式化证明；lowering 范围外的源级形态报 `Unproven`，不做近似翻译；

### 8.3 规格意图与翻译验证

- 编译器验收「相对规格」的正确性；规格是否符合业务意图由人确认；
- `TransVal` 的关系本身是规格；后端移出 TCB 的范围以每次验证成功为准；
- 关系规格的域/容差/观察边界由人给定；工具报告作用域与覆盖率；
- 规格错误/域错误属用户域诊断，不静默放行。

### 8.4 Producer 与三值

- `Proved` 的唯一出口是内核；
- `unsat` 只作提示；未登记理论的 `unsat` 不进 `Proved`；
- `sat` 模型需内核确认反例；`Disproved` 带具体反例；
- `Unproven` 带未解命题、原因、位置；`Unproven` 不等价于「命题为假」；
- 诊断码优先复用 E4018/E4023；新码按 RFC-013 在实现轮登记。

### 8.5 兼容

- RFC-027 的 pre/post/精化规格是 027c 的性质/偏正确性片段；027 的契约保持不变；
- 011c 提供证明项；027a 提供终止测度；010b 提供模式匹配完备性；039 提供阶段；
- 源码关键字集合保持不变；`Hoare`/`Equiv` 等名字属 prelude 类型名；
- 旧 accepted 程序行为保持；L2 规格是新增能力，默认不启用。

### 8.6 诊断

| 类别         | 形状                     | 修法                     |
| ------------ | ------------------------ | ------------------------ |
| 缺循环不变式 | 循环 + 变量 + 失败的后置 | 在变量精化类型里补不变式 |
| 缺合约       | 调用点 + 被调函数        | 补 pre/post 或登记公理   |
| 关系失败     | 两程序 + 反例            | 加强耦合不变式/修实现    |
| 覆盖率不足   | 作用域 + 未覆盖域        | 补证书/缩小域            |
| 终止失败     | 循环/递归 + 测度         | 补测度/结构递归          |
| `Unproven`   | 命题 + 原因 + 位置       | 补证明/换 producer       |

## 9. 实现策略

### 9.1 阶段

| 阶段 | 内容                                                                            | 产出                    |
| ---- | ------------------------------------------------------------------------------- | ----------------------- |
| P4.1 | `State`/`Outcome`/`Stmt`/`Exec` 与 lowering 接口；lowering 范围与范围外拒绝清单 | 语义对象 + 单程序 Hoare |
| P4.2 | Hoare 规则/VC/内核集成                                                          | 纯函数 + 循环不变式示例 |
| P4.3 | `RelHoare`/`Refines`/`Equiv`                                                    | `TotalOptEquiv` 端到端  |
| P4.4 | 作用域/覆盖率/诊断                                                              | 有界/性质两档           |
| P4.5 | `TransVal` 接口                                                                 | 逐 pass 义务（无后端）  |
| P6   | `World`/资源/迹                                                                 | IO 与资源 Hoare         |

设计纲要阶段 4 的目标是纯函数 + 有界/结构归纳；全称关系等价在归纳模板成熟后扩展。迹等价属阶段 6。

### 9.2 步骤

1. 定义 `State`/`Outcome`/`Stmt`/`Program` 与 `Exec`；测试小步/大步一致性；
2. 实现 `Hoare` 规则与 VC 生成；纯函数/赋值/分支/循环；
3. 实现 `RelHoare`；同步/单边循环、耦合不变式；
4. 接 011c 内核：proof term 检查、`Proved`/`Unproven`/`Disproved`；
5. 业务/数据/物理示例；翻译验证接口；
6. 诊断/作用域/覆盖率；性能与缓存后置。

### 9.3 依赖

- 011c：core 项/内核/`Defeq`/擦除；A0-A4；
- 027：`LogicSignature`/证书/`Assert`/Γ；
- 027a：终止测度；
- 010b：模式匹配完备性（循环/分支的覆盖）；
- 039：阶段/义务账本/缓存；
- 009/009a：所有权/借用的 q 与资源层（阶段 6）；
- P6：IO/资源/迹等价。

### 9.4 风险

| 风险             | 影响               | 缓解                                 |
| ---------------- | ------------------ | ------------------------------------ |
| lowering/VC 错误 | 证明挂到另一个程序 | lowering 测试/审计；义务与源程序对账 |
| 程序表示漂移     | 语义对象与 IR 脱节 | 固定 core IR 接口；版本化            |
| 关系逻辑不完整   | 全称等价难自动化   | 先纯函数/有界；关系 Hoare 模板       |
| 堆/别名          | 契约不稳           | 先顺序无别名；阶段 6 资源            |
| 发散/迹等价      | 语义缺口           | v1 偏正确性；阶段 6 补               |
| 性能             | 编译慢             | 缓存/增量后置；先正确性              |
| 规格意图         | 验收对象错         | 人确认规格；工具报告作用域           |

### 9.5 验收

- 三域示例通过内核检查；

- 示例从 YaoXiang 源程序经真实 lowering 得到，不手写 `Stmt`；lowering 范围外的源级形态报
  `Unproven`；
- `Unproven` 诊断含命题/原因/位置；
- 对抗测试：伪造证明、错误不变式、越界覆盖率、伪造反例；
- 变异测试：删一条规则必须让对应测试变红；
- 旧 accepted 程序零漂移（L2 默认关闭）；
- 文档/基线同提交。

## 10. 开放问题

| #   | 问题           | 选项                        | 建议                                 | 需裁决         |
| --- | -------------- | --------------------------- | ------------------------------------ | -------------- |
| Q1  | 程序表示       | core IR / 源 AST            | core IR；接口版本化                  | 是（范围）     |
| Q2  | 发散/迹等价    | 偏正确性 / 迹等价           | v1 偏正确性；阶段 6 迹               | 是（阶段）     |
| Q3  | 堆/资源/所有权 | 抽象堆 / 分离逻辑           | 抽象堆 + 帧；阶段 6 资源             | 是（范围）     |
| Q4  | 关系逻辑       | RelHoare / self-composition | RelHoare 为主；self-composition 备选 | 是（方法）     |
| Q5  | 有界覆盖率     | 枚举 / 归纳 / 抽象解释      | 枚举+归纳；证书进内核                | 是（方法）     |
| Q6  | 翻译验证       | 接口 / 后端 pass            | v1 接口；后端后续                    | 是（范围）     |
| Q7  | SMT proof term | 适配器 / 登记 lemma         | 登记 lemma + 适配器；027 修订定      | 是（027 范围） |
| Q8  | 规格意图       | 人确认 / 工具推断           | 人确认；工具报告作用域               | 否（流程）     |
| Q9  | 并发           | 顺序 / 并发                 | 顺序先行；并发阶段 6                 | 是（阶段）     |
| Q10 | 性能/IR 稳定   | 解释器 / IR                 | 先 IR；性能后置                      | 否（实现）     |

## 11. 替代方案

| 方案          | 做法                             | 边界                             |
| ------------- | -------------------------------- | -------------------------------- |
| 浅嵌入        | 程序即状态函数；Hoare 直接谓词   | 循环/变异/调用难表达；关系逻辑弱 |
| 只做 Hoare    | 单程序性质                       | 缺程序间等价/翻译验证；L2 不完整 |
| 外部工具      | 导出 Dafny/Why3/Coq              | 两套语言/工具链；验收对象分叉    |
| 全编译器验证  | 证明整个编译器                   | 成本高；翻译验证接口更现实       |
| 自动 VC + SMT | 信任 SMT 的 unsat                | 与 027 的信任模型冲突；拒绝      |
| 新关键字      | requires/ensures/invariant/equiv | 违反 D12；拒绝                   |

## 12. 附录

### 12.1 核心程序语法（摘要）

```text
Program ::= funcs: Map(FuncName, Function)
Function ::= { params: List(VarName), body: Stmt }
Stmt ::= skip | assign(x, e) | seq(c1, c2) | if(e, c1, c2)
       | while(e, c) | call(x, f, args) | ret(e)
       | alloc(x, e) | read(x, e) | write(e1, e2)
Expr ::= lit(v) | var(x) | bin(op, e1, e2) | call(f, args)
```

### 12.2 判断摘要

```text
Exec    : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
Hoare   : (P: State -> Type, c: Stmt, Q: State -> Type) -> Type
RelHoare: (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv   : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
TransVal: (src: Program, e1: FuncName, ir: Program, e2: FuncName) -> Type
```

### 12.3 术语

| 术语       | 含义                               |
| ---------- | ---------------------------------- |
| L2         | 程序间关系层：等价、细化、翻译验证 |
| State      | 局部变量 + 堆 + 世界               |
| Exec       | 大步操作语义；偏正确性             |
| Hoare      | 单程序偏正确性判断                 |
| RelHoare   | 两程序关系判断                     |
| Refines    | 行为集合包含（单向）               |
| Equiv      | 双向细化                           |
| TransVal   | 源/IR 的翻译验证关系               |
| 作用域     | 全称/有界/性质三档                 |
| 覆盖率证书 | 有界验证覆盖域的证明               |

### 12.4 与既有 RFC 的条款对照

| 条款                  | 027c 的处理                         |
| --------------------- | ----------------------------------- |
| RFC-027 pre/post 精化 | 保留；作为 027c 的性质/偏正确性片段 |
| RFC-027 §6 循环不变式 | 保留；纳入 Hoare 判断               |
| RFC-027 §7 终止       | 保留；总正确性加 Terminates         |
| RFC-027 §8 SMT 信任   | 保留；unsat 不构成 Proved           |
| RFC-011c 证明项/内核  | 依赖；关系证明交同一内核            |
| RFC-010b 模式匹配     | 依赖；分支/循环覆盖                 |
| RFC-039 阶段/义务     | 新增 L2 义务；阶段 4/6              |
| 规格表面三规则        | 保持不变                            |

### 12.5 示例索引

- 购物车 `TotalOptEquiv`：§4.2、§7.1；
- 循环不变式 `SumAt`/`UpTo`：§7.2；
- 抛体动量：§7.3；
- 翻译验证接口：§5.6、§7.4；
- 作用域/覆盖率：§4.4、§6.8。

## 13. 生命周期与归宿

本文是**草案**。评审通过后：

- 移入 `rfc/review/`；更新 RFC 索引与 `TRACKING.md`（脚本生成）；
- 与 011c 同批评审；依赖的 RFC-027 修订在 027 正文就地落地，不在本文复制；
- 实现完成后补实现状态/PR；SPEC 在 RFC 接受后同步；
- 未接受的条款不构成现行语言承诺。

## 14. 参考文献

- RFC-027、RFC-011c、RFC-027a、RFC-010、RFC-010b、RFC-039（本仓库）。
- C. A. R. Hoare, _An Axiomatic Basis for Computer Programming_（1969）。
- N. Benton, _Simple Relational Correctness Proofs for Static Analyses and Program
  Transformations_（POPL 2004）。
- A. Pnueli, M. Siegel, E. Singerman, _Translation Validation_（TACAS 1998）。
- K. R. M. Leino, _Dafny_；J.-C. Filliâtre, A. Paskevich, _Why3_。
- 设计纲要 `docs/src/dev/design/verification.md`（§2.2–§2.4、§5.2–§5.5、§9.7）。

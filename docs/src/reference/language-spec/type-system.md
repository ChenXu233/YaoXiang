# 类型系统规范

本文件定义 YaoXiang 编程语言的类型系统规范，包括基本类型、复合类型、泛型和 trait。

---

## 第零章：理论基础

### 0.1 Curry-Howard 同构

Curry-Howard 同构（Curry-Howard
correspondence）是 YaoXiang 类型系统的理论基础。它揭示了编程语言的类型系统与数理逻辑之间的深层对应关系：

| 逻辑学                           | 编程语言                            |
| -------------------------------- | ----------------------------------- |
| 命题 \(P\)                       | 类型 `Type`                         |
| 证明 \(p: P\)                    | 程序 `x: T = ...`                   |
| 蕴含 \(P \rightarrow Q\)         | 函数类型 `(P) -> Q`                 |
| 合取 \(P \wedge Q\)              | 积类型 `{ a: P, b: Q }`             |
| 析取 \(P \vee Q\)                | 和类型 `{ a(P) \| b(Q) }`           |
| 全称量化 \(\forall x:T. P(x)\)   | 泛型 `(T: Type) -> ...`             |
| 真 \(\top\)                      | `Void`（Unit，有默认值）            |
| 假 \(\bot\)                      | `Never`（零构造子，无任何值可居留） |
| 类型宇宙 \(Type_n : Type_{n+1}\) | 宇宙分层（防 Russell 悖论）         |
| case 分析                        | 类型级 `match`                      |

> **注意**：类型级 `match` 是分类讨论（case
> analysis），不是数学归纳法。归纳法需要类型级递归函数 + 编译器终止性检查。

### 0.2 类型即命题，程序即证明

在 YaoXiang 中，这一对应关系是设计的一等原则：

- **终止的类型级计算对应正确的构造性证明**。YaoXiang 的类型族（如 `Add` 在 `Nat`
  上的 case 分析 + 递归调用）本质上是数学归纳法的类型级编码——前提是编译器能做终止性检查。
- **类型检查就是验证证明**。当一个程序通过类型检查，相当于一个逻辑命题被构造性证明。

### 0.3 对语言设计的影响

Curry-Howard 同构在 YaoXiang 中的具体体现：

1. **宇宙分层**（RFC-010）：`Type₀ : Type₁ : Type₂ …` 避免 `Type: Type`
   导致的逻辑悖论（Girard 悖论）
2. **类型族**（RFC-011）：自然数 `Nat(Zero/Succ)`
   的类型级 case 分析 + 递归调用对应 Peano 公理——前提是编译器做终止性检查
3. **条件类型**（RFC-011）：`If: (C: Bool, T: Type, E: Type) -> Type` 对应逻辑中的 case 析取
4. **值依赖类型**（RFC-011）：`Array: (T: Type, N: Int) -> Type`
   对应"对每个整数 N 存在一个类型"的有穷量化

---

## 第一章：类型分类

### 1.1 类型表达式

```
TypeExpr    ::= PrimitiveType
              | RecordType
              | InterfaceType
              | TupleType
              | FnType
              | GenericType
              | TypeRef
              | TypeUnion
              | TypeIntersection
```

> **设计说明**：虽然 RFC-010 提出"一切皆赋值"的统一模型（`name: type = value`），但在语法层面，类型和值仍需区分。编译器实现中
> `Type` 和 `Expr` 是两个独立的 AST 枚举（`ast.rs:406` 和 `ast.rs:25`），`TypeExpr`
> 作为 BNF 占位符对应实现中的 `Type` 枚举，表示"这个位置期望类型"。

---

## 第二章：基本类型

### 2.1 原类型

**内置类型名共 15 个，本节即权威表**：`Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` /
`Int32` / `Int64` / `Float` / `Float32` / `Float64` / `Char` / `String` /
`Bytes`。实现面的单一真相源是 `MonoType::from_builtin_name`
（`src/frontend/core/types/mono.rs`），本表与它**逐名一致**——`tools/type-tables --report`
的 T2 门禁就是拿这张表、`CONST_PARAM_TYPES` 与 LSP 类型名清单三方比对。

| 类型      | 逻辑对应       | 描述                                                                  | 默认大小 |
| --------- | -------------- | --------------------------------------------------------------------- | -------- |
| `Type`    | —              | 元类型（不是值类型名，见下）                                          | 0 字节   |
| `Never`   | ⊥（假/空类型） | 零构造子，无任何值。发散/panic 返回类型。`Never <: T` 对任意 T 成立。 | 0 字节   |
| `Void`    | ⊤（真/Unit）   | 有默认 void 值，零字段积类型。`x: Void = <默认>` 合法。               | 0 字节   |
| `Bool`    | —              | 布尔值：`true` / `false`                                              | 1 字节   |
| `Int`     | —              | 有符号整数（= `Int64`）                                               | 8 字节   |
| `Int8`    | —              | 8 位有符号整数                                                        | 1 字节   |
| `Int16`   | —              | 16 位有符号整数                                                       | 2 字节   |
| `Int32`   | —              | 32 位有符号整数                                                       | 4 字节   |
| `Int64`   | —              | 64 位有符号整数                                                       | 8 字节   |
| `Float`   | —              | 浮点数（= `Float64`）                                                 | 8 字节   |
| `Float32` | —              | 32 位浮点数                                                           | 4 字节   |
| `Float64` | —              | 64 位浮点数                                                           | 8 字节   |
| `String`  | —              | UTF-8 字符串                                                          | 可变     |
| `Char`    | —              | Unicode 字符                                                          | 4 字节   |
| `Bytes`   | —              | 原始字节                                                              | 可变     |

`()` 是 `Void` 的**类型写法**（零元素元组 = 单位类型），与 `Void` 同义：标准库签名串里
写作 `() -> Void`，解析表把 `()` 与 `Void` 放在同一臂。

**拼写只有一种**。`Int` 不是 `int`、`Int64` 不是 `int64`/`i64`、`String` 不是
`string`/`str`、`Bool` 不是 `bool`、`Void` 不是 `void`、`Never` 不是 `never`、
`Float` 不是 `float`/`f64`、`Char` 不是 `char`、`Bytes` 不是
`bytes`。写非规范拼写在类型位置一律报未知类型，不会被静默收成用户类型。

> **`DateTime` 不是内置名**。`std.time` 的 `now` / `parse_time` 返回的就是
> `Int` 时间戳；std 侧签名串直接写 `Int`，裸写 `DateTime` 注解与其它未知类型名一样报错。

> **没有无符号整数类型**。`Uint`（以及 `Int128`）不是可用类型名——`MonoType` 没有
> 无符号变体。需要无符号语义时自己用 `Int` 加上下界约定。

### 2.2 Never 与 Void：⊥ 与 ⊤

`Never` 和 `Void` 是类型系统的逻辑基元——分别对应假（⊥）和真（⊤）。

**Never（⊥，假/空类型）** — 三条不可协商的性质：

1. **零构造子**：无任何字面量或表达式能产生 `Never` 类型的值。`x: Never = ...` 无右边可写。
2. **爆炸原理**：`Never <: T` 对任意类型 `T` 成立。`assert(false)` 返回
   `Never`，之后代码可通过类型检查（虽然永不执行到）。
3. **发散标记**：`f: (...) -> Never` 表示 `f` 保证不返回。编译器据此做 dead code 分析和 `match`
   分支合流。

`Never` 是内建类型名（与 `Int`/`Bool` 相同注册路径），不是关键字。

**Void（⊤，真/Unit）** — 恰好一个居留者（默认 void 值）。`Void`
是零字段积类型的幺元。`x: Void = <默认>` 合法。块的值由**尾表达式**给出（空块 `{}` 为 `Void`），详见
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md)。

### 2.3 类型身份与相等

每个**名义类型**（由类型声明产生的类型）有一个定义位置：声明所在模块 + 类型名。同名但定义在不同模块的类型是**不同身份**，不能互相赋值；别名导入（`use a.{T as U}`）不改变身份，`U`
与 `a.T` 是同一类型。

**类型相等**的判据是「身份 + 类型实参」：

- 两个名义类型相等 ⇔ 同一身份且类型实参逐位相等；
- 匿名记录、元组、函数类型按结构比较（字段名、字段类型、参数与返回类型）；
- 内建类型与类型参数没有模块归属，按名字（平路径）区分。

**显示**：诊断默认显示裸名；同一条诊断提及两个及以上同名但不同身份的类型时，这些类型改用限定名（`模块.类型名`）。

从未声明的名字不是类型身份；写在类型位置的未知名字报未知类型。

---

## 第三章：复合类型

### 3.1 记录类型

**统一语法**：`Name: Type = { field1: Type1, field2: Type2, ... }`

```
RecordType  ::= '{' FieldList? '}'
FieldList   ::= Field (',' Field)* ','?
Field       ::= Identifier ':' TypeExpr
            |  Identifier                 // 接口约束
```

```yaoxiang
// 简单记录类型
Point: Type = { x: Float, y: Float }

// 空记录类型
Empty: Type = {}

// 带泛型的记录类型
Pair: (T: Type) -> Type = { first: T, second: T }

// 实现接口的记录类型
Point: Type = {
    x: Float,
    y: Float,
    Drawable,
    Serializable
}
```

**规则**：

- 记录类型使用花括号 `{}` 定义
- 字段名后直接跟冒号和类型
- 接口名写在类型体内表示实现该接口
- 字段按**证明空间判据**分为数据字段与 evidence 字段（§8.3）：字段类型归一化后
  落在证明空间（`Proof`）的是 evidence 字段，不占构造实参位，也不占运行期数据槽；落在
  数据空间（`Data`）的一律是数据字段

> **命名空间归属**：`Type.name` 前缀（如 `Point.draw`）表示函数属于 `Point`
> 的命名空间。它不触发任何隐式绑定。要让 `p.draw()` 这种 `.` 调用语法生效，必须显式绑定：
> `Point.draw = draw[0]`。详见 RFC-004 和 RFC-010。

#### 3.1.1 字段默认值

类型字段可以指定默认值，构造时可选提供：

```yaoxiang
// 有默认值的字段 - 构造时可选
Point: Type = {
    x: Float = 0,
    y: Float = 0
}

// 使用
Point()           // -> Point(x=0, y=0)
Point(x=1)       // -> Point(x=1, y=0)
Point(x=1, y=2) // -> Point(x=1, y=2)

// 无默认值的字段 - 构造时必填
Point2: Type = {
    x: Float,
    y: Float
}

// 使用
Point2(x=1, y=2) // 正确
Point2()          // 错误
```

**规则**：

- `field: Type = expression` -> 有默认值，构造时可选
- `field: Type` -> 无默认值，构造时必填
- evidence 字段没有运行期值，因此没有默认值（§8.3）

#### 3.1.2 内置绑定

在类型定义体内可以直接绑定方法：

```yaoxiang
// 方式1：引用外部函数绑定
distance: (a: Point, b: Point) -> Float = { ... }
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance = distance[0]    // 绑定到位置0
}
// 调用：p1.distance(p2) -> distance(p1, p2)

// 方式2：匿名函数 + 位置绑定
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance: ((a: Point, b: Point) -> Float)[0] = ((a, b) => {
        dx = a.x - b.x
        dy = a.y - b.y
        return (dx * dx + dy * dy).sqrt()
    })
}
// 语法：((params) => body)[position]
// 调用：p1.distance(p2) -> distance(p1, p2)
```

### 3.2 接口类型

```
InterfaceType ::= '{' FnField (',' FnField)* ','?
FnField       ::= Identifier ':' FnType
FnType        ::= '(' ParamTypes? ')' '->' TypeExpr
```

**语法**：接口是字段全为函数类型的记录类型

```yaoxiang
// 接口定义
Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

// 空接口
EmptyInterface: Type = {}
```

**接口实现**：类型通过在定义末尾列出接口名来实现接口

```yaoxiang
// 实现接口的类型
Point: Type = {
    x: Float,
    y: Float,
    Drawable,        // 实现 Drawable 接口
    Serializable     // 实现 Serializable 接口
}
```

**接口直接赋值**：具体类型可以直接赋值给接口类型变量（结构化子类型）

```yaoxiang
// 直接赋值（编译期可确定具体类型 -> 零开销调用）
d: Drawable = Circle(1)
d.draw(screen)        // 编译后：直接调用 circle_draw，无 vtable

// 函数返回值（编译期无法确定 -> vtable 调用）
d: Drawable = get_shape()
d.draw(screen)        // 通过 vtable 查找方法

// 接口作为函数参数
process: (d: Drawable) -> Void = d.draw(screen)
```

**编译期优化策略**：

| 场景             | 推断结果       | 调用方式           |
| ---------------- | -------------- | ------------------ |
| 直接赋值具体类型 | 具体类型可确定 | 直接调用（零开销） |
| 函数返回值       | 未知           | vtable             |
| 异构集合         | 多个类型       | vtable             |

**连贯性与孤儿规则（不适用，收口说明）**：YaoXiang 的接口是结构化类型（接口 = 字段全为函数类型的记录），不是名义 trait——不存在跨 crate/模块的"谁可以为谁实现" 归属问题，Rust 式孤儿规则与连贯性检查没有适用对象（裁决记录见 RFC-011
§2.1）。结构化世界的对应保障是**重复实现拒绝**：同一方法签名在类型上重复定义编译报错（RFC-011a
§3，禁止覆盖；重载合法）。

### 3.3 元组类型

```
TupleType   ::= '(' TypeList? ')'
TypeList    ::= TypeExpr (',' TypeExpr)* ','?
```

### 3.4 构造函数

记录类型（§3.1）自动生成构造函数。**构造参数只对应数据字段**——编译期证据字段
（evidence 字段，§8.3）不占任何构造实参位。

| 字段                 | 构造参数位           | 运行期数据槽 |
| -------------------- | -------------------- | ------------ |
| 数据字段             | 占一位，按字段声明序 | 占一位       |
| evidence 字段        | 不占位               | 不占槽       |
| 函数类型字段（方法） | 不占位               | 不占槽       |

**编译期 arity = 运行期 arity = 数据字段数。** 证据不是构造实参：它来自构造点自动生成的
证明义务（§8.3.2），由编译器自行合成或按程序员补的独立证明函数验证，源级没有「证据
参数位」。多传一个实参落不到任何数据形参槽，报 E1010 / E1014 一族参数错误，不静默吞掉。

有默认值的字段在构造时可省略，无默认值的字段必填（§3.1.1）。

**构造点带证明义务**。每条 evidence 字段在构造点产生一条证明义务：把严格前序
数据字段的编译期值代入该字段的命题，得到闭命题，交证明内核按当前逻辑签名验证
（§8.3.2）。义务被判伪时编译报错并给出反例；证不出时补独立证明函数或证明库里的命名
证明（§8.3.2），不是补一个构造实参——evidence 字段在构造点没有实参位。

**同一构造的两个视图**：

- **编译期视图**：数据实参按声明序绑定；evidence 字段不占实参位，但每条都带着
  一条待验证的证明义务。
- **运行期视图**：只有数据字段进入运行期布局；evidence 字段与它的证书在运行期
  完全擦除（§8.3.6）。

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Box: Type = {
    v: Int,          // 数据字段：构造参数第 0 位，运行期数据槽 0
    w: Pos(v),       // evidence 字段：Pos 是证明空间族，Pos(v) 是命题
    z: Int,          // 数据字段：构造参数第 1 位，运行期数据槽 1
}

b = Box(3, 5)       // arity = 2（v、z）；运行期只有 v=3、z=5，w 是编译期证据
```

> **设计依据**：[RFC-027 §14.1–§14.2](../../rfc/accepted/027-compile-time-evaluation-types.md)
> （字段位置规则与构造视图）、[RFC-027 §4](../../rfc/accepted/027-compile-time-evaluation-types.md)
> （证明内核与逻辑签名）。
>
> **实现状态**：非泛型记录的 evidence 判定（证明空间 → 位置 → 类别）、构造点证明义务与
> 数据字段 arity、量词经记录模型传播到 IR 已落地；泛型记录、const
> 参数与 proof family 的实例化判定也已落地（B.2b）：构造实参只数数据字段，evidence
> 字段的证据在构造点自动合成并判定——判伪报 E4018、判不出报 E2031，值级读取报 E1114、
> 可变写法报 E1115。类型级
> `b.w`（B.3）已落地（admission 读法，D2 裁决 A）；跨模块导出（B.4）已落地（V1 只重证：逐库来源指纹比对 + 导入方重证；翻译/桥接待 §4.1 内核；`evidence_ref`/`certificate_ref`
> 两槽不物化，D1 裁 A）。

### 3.5 函数类型

```
FnType      ::= '(' ParamList? ')' '->' TypeExpr
ParamList   ::= Param (',' Param)*
Param       ::= Identifier ':' TypeExpr    // 带名参数
              | TypeExpr                   // 未命名参数（裸类型）
```

**两种参数形态，名字的归属不同**（RFC-007 简写规则的类型面）：

- **带名**（`a: Int`）：名字进入契约——可被命名实参引用（`f(a = 3)`，见
  [syntax §2.3](syntax.md#23-函数调用)），且签名已声明参数名与类型时可省略 lambda 头
  （`add: (a: Int, b: Int) -> Int = a + b`，RFC-003-ir-and-criteria §简写规则）。
- **未命名**（裸类型，如 `(Int, Int) -> Int`）：类型约束**按位置**生效，名字属于实现——
  lambda 头必须自带参数名（`mk: (Int, Int) -> Int = (x, y) => x + y`，RFC-007：lambda 头
  可省略当且仅当签名已声明参数名）；不可被命名实参引用，只能按位置调用。裸标识符按
  类型命名空间解析，解析不到已声明的类型报错——参数位不存在"既非类型也非类型参数"
  的裸标识符。

**标注的绑定语义**：标注是声明，不是注释。绑定语句按标注检查实现——参数类型按位驱动
lambda 头，函数体的出口（尾表达式与 `return`）统一对照标注的返回类型，绑定注册给调用方
的类型就是标注形态。无标注的绑定按 HM 推断（RFC-007）。`x: Int = "hello"` 与
`f: () -> Int = () => "hello"` 在同一规则下被拒绝——绑定语义不因值的书写形态
（lambda / 块 / 表达式 / 具名函数引用）分叉。

**实现头的形参是位置绑定器**（`f: (a: Int) -> Int = (b) => b + 1`）：

- **名与类型都以声明为准**：实现头第 i 位对应声明**值级签名的前 N 位**（N = 实现头形参数；
  值级签名 = 声明里剥掉编译期位——`T: Type`、类型级函数位、const 位——之后的形参序列）。
  实现头只声明「体内第 i 位叫什么」；改名不影响调用侧——`f(a = 7)` 的可用名来自声明，
  与实现头的名字无关。
- **实现头自带的标注只作对照**：与声明同位的类型不一致报 **E1011**（声明是权威源，
  作者标注不得被静默覆盖）。
- **实现头形参多于声明的运行期形参位**报 **E1112**：多出的位没有值可绑（类型位
  `T: Type`、类型级函数位、const 位都不占运行期形参位）。
- **反向（实现少写形参）不报错**（D54 前是 t1 行为矩阵的「通过」格，不得改判）：类型层面
  仍按**声明**的元数检查（`f(1)` 合法、`f(1, 2)` 报 E1010），缺席位由声明按位补进
  **类型检查作用域**；但实现头没有对应运行期槽位，落在这些位上的实参在 IR 侧被丢弃、
  不参与体内计算（`f: (a: Int) -> Int = () => 1` 的 `f(1)` 与实参无关）。
  **已登记为缺口**——若要让运行期也按声明元数接收，属 D 类行为变更，需另行裁决。
- **出口统一**：尾表达式与 `return`（箭头糖 `=> x` 与显式 `return x` 是两种 AST 形状）
  不符声明返回位时一律报 **E1012**，位置指向**注解**。

> **实现状态**：`Fn` 标注的绑定期对照已落地：形参按位驱动
> （parser 与 typecheck **同一条对齐规则**：值级签名前 N 位）/ 实现头标注对照（E1011，
> 作者标注保留、与声明不符即报）/ 出口统一（E1012）/ 注册形态取声明（命名实参可用名）。

---

## 第四章：泛型

### 4.1 泛型参数语法

泛型参数是函数类型的一部分，与普通参数统一使用 `()` 语法：

```
GenericType     ::= Identifier '(' TypeArgList ')'
TypeArgList     ::= TypeExpr (',' TypeExpr)* ','?
TypeBound       ::= Identifier
                 |  Identifier '+' Identifier ('+' Identifier)*
```

泛型类型定义中，`(T: Type)` 是类型构造器的参数签名，`-> Type` 表示返回类型：

```yaoxiang
List: (T: Type) -> Type = { ... }
Map: (K: Type, V: Type) -> Type = { ... }
```

### 4.1.1 容器类型

容器类型是泛型类型构造器，不是内置原语——与用户自定义泛型同一待遇，经由统一的泛型实例化路径处理。长度信息的归属是三个容器概念的根本区别：

| 类型          | 长度     | 语义                         | 底座                        |
| ------------- | -------- | ---------------------------- | --------------------------- |
| `Array(T, N)` | 类型     | 定长数组（const 泛型 N）     | 核心原语（栈/内联优先）     |
| `Vec(T)`      | 运行时值 | 运行时长度的原始缓冲，可增长 | 核心原语（堆上连续缓冲）    |
| `List(T)`     | 运行时值 | 源名 `List` 的可增长列表注解 | 同 `Vec(T)`（源名落点归一） |
| `Dict(K, V)`  | 运行时值 | 键值映射                     | `HeapValue::Dict`           |

> `List(T)` 不是独立于 `Vec(T)` 的类型：`std/list.yx` 自 22a67d93 起整体以
> `Vec(T)` 为底座，不再定义 `List` 记录；源名 `List` 进类型域统一落 `Vec` 面。
> 可增长语义的全部策略（何时扩容、扩多少、能否共享）都在库里，编译器不参与。
> `Vec(T)` 是最小地基原语。
>
> Set(T) 已除名：无字面量、无运行时表示、无 std.set。需求出现时照 Dict 模式补全。

关键规则：

- **字面量落点由上下文决定**：`[...]` 裸字面量与 `List(T)` 注解落可增长列表——可增长列表的
  类型面单一名为 `Vec(T)`，`List(T)` 注解经源名归一与 `Vec(T)` 同落一个类型面；`Array(T, N)`
  注解直接作用于字面量时落定长数组。落点校验：元素个数 ==
  N、元素类型兼容 T，不符编译期 E1002；N 为符号常量（const 参数）时个数校验推迟到精化类型阶段。
  用户自定义 `List` 名的记录不再经 `List(T)` 注解展开——注解统一落 `Vec` 面，该记录的字段访问
  报正式诊断（E1053）。
- **禁止隐式 List→Array 转换**：定长性由类型层保证——push 只接受 `Vec(A)` receiver。
- **性能层次**：由底向上性能递减、灵活性递增：`Array` > `Vec`。
- **索引失败契约**（运行时报错为过渡态，目标态编译期精化覆盖，走值依赖类型，见 §8.5）：
  - 索引越界（含负索引）→ `E6003`
  - Dict 缺键 → `E6008`
- **String 索引口径**（#385）：`s[i]` 按 **Unicode 标量值（码点）**下标取字符，产出单字符
  `String`——与 `std.string` 的 `len` / `index_of` / `substring` / `chars` / `char_code`
  同一单位，组合使用同域不错位；越界（含负索引）走上方索引失败契约 `E6003`。
- **membership `in` 谓词**：返回 `Bool`
  不报错，右操作数覆盖List/Array/Dict(键)/Tuple/String/Range。一等霍尔谓词，是精化类型编译期可证命题的基底。`

泛型函数中，类型参数同样在签名中声明，编译器自动从实参推断：

```yaoxiang
map: (T: Type, R: Type) -> ((list: List(T), f: (T) -> R) -> List(R)) = ...
```

### 4.2 泛型类型定义

```yaoxiang
// 基础泛型类型
Option: (T: Type) -> Type = {
    some: (T) -> Option(T),
    none: () -> Option(T)
}

Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Result(T, E),
    err: (E) -> Result(T, E)
}

List: (T: Type) -> Type = {
    data: Array(T),
    length: Int,
    push: (self: List(T), item: T) -> Void,   // self 只是约定名，不是关键字
    get: (self: List(T), index: Int) -> Option(T)
}
```

**`?` 传播与 `Try` 接口**：`expr?` 是接口驱动的错误传播——接收者类型必须实现
`Try` 接口（四成员 `is_failure` / `success` / `residual` / `from_error`），
失败时以 `from_error(residual(t))` 的结果从当前函数提前返回，成功时表达式值
为 `success(t)`。外层函数的返回类型必须同样实现 `Try`，且其失败残余类型与
接收者一致（`E1081` / `E1082` / `E1083`）。`Result(T, E)` 与 `Option(T)` 由
`std.result` / `std.option` 提供 `Try` 实现（`Option` 的失败残余类型为
`Void`）；用户自定义和类型在类型体内写 `Try(自身, T, E)` 即可接入 `?`。
`?` 的 lowering 不区分内建与用户类型——同一接口，同一路径。

和类型的**变体集随定义或 `use` 导入进入检查器**：`Result`/`Option` 用前须
`use std.result` / `use std.option`（整模块与分组 `use std.{...}` 同权），
变体构造（类型限定形态）、match 变体解构与穷尽性判定都以这份注册为唯一判据；
native 函数签名返回的 `Result(Float, Error)` 铸出同名 `Generic`，与
`std.result` 的和类型按名同身份，`use` 后即可 match 解构。

### 4.3 泛型构造调用与类型推导

泛型类型定义的字段列表**自动生成构造函数**：每个**数据字段**对应一个构造参数，字段名即参数名；有默认值的字段构造时可省略，无默认值的字段必填。函数类型字段（方法）不生成构造参数。evidence 字段（§8.3）不生成构造参数——它的证据在构造点由编译器验证，不经实参位传入。

```yaoxiang
// 类型定义
Container: (T: Type) -> Type = {
    value: T,        // 无默认值 → 构造参数必填
    extra: T,
}
// 自动展开的完整形式（编译器内部视图，不要求用户手写）：
// Container: (T: Type) -> (value: T, extra: T) -> Type = {
//     value: T = value,
//     extra: T = extra,
// }
// 展开只列数据字段；evidence 字段不生成构造参数（§3.4）

// 调用：调用自动生成的构造函数
c  = Container(42, 43)            // 构造参数按字段顺序填；T 从元素自动解包 = Int
c2 = Container("a", "b")          // T = String
c3 = Container(Int)(42, 43)       // 显式类型参数 + 位置式构造参数
c4 = Container(Int)(extra=43, value=42)  // 字段名式，顺序任意
c5 = Container(Int)()             // 空构造：字段取默认值/零值（数据事后赋值）

// 字段默认值 → 构造参数可省略
Point: (T: Type) -> Type = { x: T = 0, y: T = 0 }
p  = Point(1.5, 2.5)              // T = Float，x←1.5, y←2.5
p2 = Point(Int)()                 // x=0, y=0
```

**调用规则**（单括号，按声明参数逐位匹配，自左向右）：

1. 实参逐位尝试匹配类型声明参数：`Type` 位接受类型实参，编译期值参数位（如 `Int`）接受编译期常量。
2. 若存在编译期值参数位匹配成功（部分匹配），按类型构造处理：逐位检查全部参数位，报错时按声明顺序**先报第一个不匹配/缺失的参数**。
3. 若实参完全对应不上声明参数（全部是值、无编译期值参数位可匹配），按构造参数处理：位置式按字段顺序填，类型参数从元素类型自动解包。

```yaoxiang
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),       // evidence 字段：Assert 是证明空间族（§8.3）
    data: Array(Array(T, Cols), Rows),    // 数据字段：Array 是数据类型族
}

m: Matrix(Int, 3, 4)              // 类型位置：一层类型构造
m2 = Matrix(Int, 3, 4)(data=[[1,2,3,4],[5,6,7,8],[9,10,11,12]])  // 两层：类型 + 构造参数
m3 = Matrix(Int, 3, 4)()          // 空构造（RFC-011 §9.3 模式，数据事后赋值）

Matrix(42)    // ❌ 位0: T←42 不匹配（42 不是类型）；位1: Rows←42 匹配；
              //    位2: Cols 缺失 → 先报第一个错误：T 期望 Type，找到 42
Container(42) // ❌ 缺构造参数 extra
Container(42, 43, 44)  // ❌ 构造参数超数
```

**类型推导**：泛型类型构造器的类型参数从构造参数元素自动解包（`Container(42, 43)` →
T=Int）；泛型函数的类型参数从实参类型自动解包（`map(numbers, f)` → T=Int,
R=String，见 §4.1）。无法解包时必须显式填充。

---

## 第五章：类型约束

### 5.1 单一约束

```
ConstrainedType ::= '(' Identifier ':' TypeBound ')' TypeExpr
```

```yaoxiang
// 接口类型定义（作为约束）
Clone: Type = {
    clone: () -> Clone
}

// 使用约束
clone: (T: Clone)(value: T) -> T = value.clone()
```

### 5.2 多重约束

> **约束的求解来源（RFC-011b）**：运算符约束名（`Add` / `Subtract` / `Multiply` / `Divide` /
> `Modulo` / `Equal` / `Index`）的求解 = 查接口实现登记表—— `T: Add` ≜ 已登记 `Add(T, T, T)`
> 实例化；`Equal` 另有结构推导（全字段可比的
> 记录自动可比）。`Zero` / `One` / `PartialOrd` 等名字尚未有定义来源，属悬空约束名。

```yaoxiang
// 多重约束语法
combine: (T: Clone + Add)(a: T, b: T) -> T = {
    a.clone() + b
}

// 泛型容器的排序
sort: (T: Clone + PartialOrd)(list: List(T)) -> List(T) = {
    result = list.clone()
    quicksort(&mut result)
    return result
}
```

### 5.3 函数类型约束

```yaoxiang
// 高阶函数约束
call_twice: (T: Type, F: () -> T)(f: F) -> (T, T) = (f(), f())

compose: (A: Type, B: Type, C: Type, F: (A) -> B, G: (B) -> C)(a: A, f: F, g: G) -> C = g(f(a))
```

---

## 第六章：关联类型

### 6.1 关联类型定义

```
AssociatedType ::= Identifier ':' TypeExpr
```

```yaoxiang
// Iterator trait（使用记录类型语法）
Iterator: (T: Type) -> Type = {
    Item: T,                    // 关联类型
    next: () -> Option(T),
    has_next: () -> Bool
}

// 使用关联类型
collect: (T: Type, I: Iterator(T))(iter: I) -> List(T) = {
    result = List(T)()
    while iter.has_next() {
        if let Some(item) = iter.next() {
            result.push(item)
        }
    }
    return result
}
```

### 6.2 泛型关联类型（GAT）

```yaoxiang
// 更复杂的关联类型
Container: (T: Type) -> Type = {
    Item: T,
    IteratorType: Iterator(T),  // 关联类型也是泛型的
    iter: () -> IteratorType
}
```

---

## 第七章：编译期泛型

### 7.1 编译期值参数

```
LiteralType   ::= Identifier ':' Int          // 编译期常量（候选）
```

> 判断依据是**在类型位置被引用**，而非「标注了具体类型」：`add: (a: Int, b: Int) -> Int = a + b` 中
> `a`/`b` 是运行时值参数（二者未出现在任何类型位置）。

**术语**：标注非 `Type` 具体类型（如
`Int`）的泛型参数是否进编译期，取决于其值是否在类型位置被引用（值依赖）。**无需
`const` 关键字**。

> **设计依据**：[RFC-011 §4.1 编译期值参数](../../rfc/accepted/011-generic-type-system.md)。

判定由**签名内可局部读取的强度声明**驱动：作者在类型位写下对值参数的引用（`(k: N)`、
`Array(T, N)`、`Assert(N > 0)`），即是一次强度声明；**量词（quantity）是它的机械读数**。
每个绑定推断一个量词 `q ∈ {0, 1, ω}`：q=0 编译期计算、运行期擦除、不占槽位；q=1 线性（Move）；
q=ω 自由（Dup）——1/ω 见第十一章类型属性。这不是隐式：类型位出现值名是作者亲手写下的声明，
与写 `b: Positive(b)`（§8.4）是同一个动作。

**「类型位置」指声明中的全部 `Type` 子树**——形参的标注类型、函数的返回类型、类型体的字段类型、
内层 `Fn` 的类型、`Assert` 谓词、`Array(T, N)` 这类类型构造的实参位。判定时遍历**全部** `Type`
子树，不按位置分情况；少扫一处（例如漏掉返回类型）就会把编译期值参数误判成运行时值参数。

**「被引用」按命名空间解析判定**，不做名字的字面比对：

1. 标识符先在**类型命名空间**解析——已声明的类型名与类型参数（`T: Type`）；
2. 解析到已声明类型 ⇒ 与形参无关。形参名与类型名同形**不构成遮蔽**：值命名空间与类型命名空间
   不查同一张表（见 [modules](modules.md) 的作用域与遮蔽规则），`(Int: Int) -> Int` 里的两个
   `Int` 分属两个命名空间；
3. 解析不到、而声明的形参里有同名候选 ⇒ 命中强度声明，该参数 q=0；
4. 都解析不到 ⇒ 报错：类型位置不存在「既非类型也非类型参数」的裸标识符。

自引用按单调不动点处理（集合只增不减，最多 |候选| 轮）。

**槽位分配以 q 为唯一输入**，调用点实参序列与实现头绑定序列是同一函数的两个**派生视图**：

- **调用点实参视图** = 形参 − 类型参数（按声明序）。q=0 参数仍占一个实参位：`f(42)(5)`
  中 42 给 N、5 给 n；实参位是「作者按声明序填了几个值」的载体。
- **实现头绑定视图** = 形参 − 类型参数 − q=0 参数（按声明序）。实现头只绑定运行期有值可绑
  的名字：`= (n) => n` 合法，`= (N, n) => n` 报 E1112。

E1011 与 E1112 都按**实现头绑定视图**计数。

| 写法                                                       | 判定             | 原因                         |
| ---------------------------------------------------------- | ---------------- | ---------------------------- |
| `add: (a: Int, b: Int) -> Int = a + b`                     | a/b 运行时值参数 | 仅在值位置出现，无强度声明   |
| `Array: (T: Type, N: Int) -> Type = { data: Array(T, N) }` | N 编译期值参数   | N 在类型构造实参位           |
| `factorial: (N: Int) -> (k: N) -> Int`                     | N 编译期值参数   | N 作内层参数 k 的类型        |
| `Foo: (T: Type, N: Int) -> Type = { x: T }`                | N 普通参数       | N 未在类型体引用，无强度声明 |

**核心设计**：用 `(N: Int)` 编译期值参数 + `(k: N)`
值参数，区分编译期常量与运行时值。**调用侧义务按声明强度检查**：`f(y)` 的合法性 = 实参 y 是否
携带编译期证据（字面量、值环境、单值钉住、Γ 等式），不是对 f 声明的全局分析；无证据时在调用点
报告，报错指向 f 类型中可见的 q=0 槽。落空候选（形态是候选、未在类型位引用）= 未做强度声明的
普通参数，按 q=1/ω 正常处理，无独立分流码。

```yaoxiang
// 编译期值参数：N 在类型位置（Array 长度槽）被引用
Measure: (T: Type, N: Int) -> Type = {
    data: Array(T, N),      // N 出现在类型构造实参位 → 编译期值参数
    length: N
}

// 使用方式：factorial(5) 在类型位置求值（编译期），结果 120 嵌入类型
arr: Measure(Int, factorial(5))  // 编译器在编译期计算 factorial(5) = 120

// 值依赖：N 作为内层参数 k 的类型
// N 是编译期值参数（出现在 (k: N) 的类型位）；
// k 是运行时值参数，其类型为字面量类型 N（单值类型）。
// 单值钉住：k 的值被其单值类型钉死，编译期可知，
// 故 k - 1 携带编译期证据，可填入递归调用的 N 位。
factorial: (N: Int) -> (k: N) -> Int = {
    match k {
        0 -> 1,
        _ -> k * factorial(k - 1)(k - 1)
    }
}
```

### 7.2 编译期常量数组

```yaoxiang
// 矩阵类型使用
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows)
}

// 编译期维度验证
identity_matrix: (T: Add + Zero + One, N: Int)(size: N) -> Matrix(T, N, N) = {
    // ...
}
```

---

## 第八章：条件类型与依赖记录

### 8.1 If 条件类型

```
IfType        ::= 'If' '(' BoolExpr ',' TypeExpr ',' TypeExpr ')'
```

```yaoxiang
// 类型级 If
If: (C: Bool, T: Type, E: Type) -> Type = match C {
    True -> T,
    False -> E
}

// 示例：编译期分支
NonEmpty: (T: Type) -> Type = If(T != Void, T, Never)
// IsTrue 桥接与 Assert 精化类型（详见 §8.4）
IsTrue: (b: Bool) -> Type = match b {
    true -> Void,       // ⊤，程序继续
    false -> Never,     // ⊥，发散/编译错误
}
Assert: (cond: Bool) -> Type = IsTrue(cond)
```

### 8.2 类型族

```yaoxiang
// 编译期类型转换
AsString: (T: Type) -> Type = match T {
    Int -> String,
    Float -> String,
    Bool -> String,
    _ -> String
}
```

### 8.3 依赖记录 Σ：evidence 字段

**依赖记录 Σ** 是「后面的字段可以引用前面字段」的记录类型。Σ 的字段分两类：

- **数据字段**：类型落在数据空间的字段。它占运行期数据槽，按普通字段参与构造与读写。
- **evidence 字段**：类型落在**证明空间**（命题）的字段——也就是「一条待证明的断言」。它
  不是运行期数据，而是编译期证据：构造该记录时，编译器必须为它交出一份经证明内核验证
  的证书。

划分的唯一判据是**证明空间判据**：把字段类型归一化，取其**结果类型族**在当前逻辑签名
里登记的空间——`Proof`（命题 / 精化 / 证明族的结果）或 `Data`（运行期数据）。落在
`Proof` ⇒ 进入 evidence 判定；落在 `Data` ⇒ 数据字段，**无论它引用了几个前序字段**。
空间由逻辑签名的 sort 登记与库 manifest 给出，不由字段名、实参形态或「看起来像谓词」的
语法猜。

本节称 evidence 字段；诊断文案中称 witness 字段（E1114 / E1115），二者同指一类字段。

> **设计依据**：[RFC-027 §14](../../rfc/accepted/027-compile-time-evaluation-types.md)
> （依赖记录 Σ 的完整语义）、[RFC-027 §4.1](../../rfc/accepted/027-compile-time-evaluation-types.md)
> （逻辑签名的 sort 登记）。
>
> **实现状态**：非泛型记录的字段分类（证明空间 → 位置 → 类别）、构造点证明义务（证据
> 自动合成，交唯一判定单元；当前判定档为直接求值 / 精确 Γ / 证明函数，SMT 不作证明
> 来源）、量词经记录模型传播到 IR、E4018 / E2031 / E1114 / E1115 的用户可达已落地
> ；泛型记录、const 参数与 proof family 的实例化判定也已落地
> （B.2b）。量词表示、运行期擦除与 5A 的判据本体在更早一轮完成。类型级
> `b.w`（B.3）已落地（admission 读法，D2 裁决 A）；跨模块导出（B.4）已落地（V1 只重证 + 逐库指纹比对；翻译/桥接待 §4.1 内核）。
> `evidence_ref` / `certificate_ref` 槽**不随 B.3 加入**；B.4 按 D1 裁 A
> **仍不物化两槽**（无生产者，待 §4.1 内核批次）；
> B.2 的显式证据入口是约束里的证明函数，不是构造实参。声明期非法位置复用
> E1092 / E1042（D1 裁决）。

#### 8.3.1 字段位置规则：proof-space 判据

设记录 `R` 的字段按源码顺序为 `f₀, f₁, …, fₙ₋₁`，字段 `fᵢ` 的类型为 `Tᵢ`。判定分三步：
**先定空间（命题族还是数据族），再定实参位置（前序 / 自身 / 前向），最后定字段类别**。

**第一步：定空间。** 把 `Tᵢ` 归一化，取其结果类型族在当前逻辑签名里登记的空间：

- 空间是 `Proof`（命题 / 精化类型 / `Assert` / `Terminates` / 证明族的结果）⇒ 进入
  evidence 判定；
- 空间是 `Data`（`Int`、`Array`、`Vec`、普通记录，或**数据类型族的应用**）⇒ **数据
  字段**，无论它引用了几个前序字段。

`data: Array(Int, n)` 的 `n` 引用前序数据字段，改变的是「数据槽的长度」，不是「生成
一条证明」。把它判成 evidence 会把缓冲区从运行期布局里抹掉——这是本规则要根除的误分类。

**第二步：定位置**（只对空间为 `Proof` 的字段生效）。按实参指向的位置分三种：

- 实参全是**严格前序数据字段** `fₕ (h < i)`、编译期常量、编译期值参数或类型参数 ⇒
  第三步定为 evidence（编译期值参数在实例化后取到具体常量，按编译期常量计，§8.3.3）；
- 实参**就是 `fᵢ` 自身**（自引用精化，如 `v: Pos(v)`）⇒ 第三步定为**数据字段
  （admission）**：该字段是承载值的变量，约束只是对它自身取值的检查，不是对别处事实的
  证明；
- 前向引用后序字段、引用另一个 evidence 字段、或把 `fᵢ`
  自身当 evidence 实参且与其它字段混用（SelfMixed） ⇒ 声明期
  拒绝。

**第三步：定类别。**

| #   | 形态                                                                                                                    | 判定                             | 运行期布局                                       |
| --- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------------------------------ |
| 1   | 空间 `Proof`，实参全为严格前序数据字段 / 编译期常量 / 编译期值参数 / 类型参数（正例 `w: Pos(v)`）                       | **evidence 字段**                | 不占槽；`base` 不进运行期布局                    |
| 2   | 空间 `Data`：普通值类型（`n: Int`）、数据类型族应用（正例 `data: Array(Int, n)`）、普通记录                             | **数据字段**                     | 占数据槽                                         |
| 3   | 空间 `Proof`，但实参就是 `fᵢ` 自身（自引用精化 `v: Pos(v)`）                                                            | **数据字段（admission）**        | 占数据槽；约束在构造点按既有精化义务判定（§8.4） |
| 4   | 空间 `Proof`，但前向引用后序字段、引用另一个 evidence 字段、或把 `fᵢ` 自身当 evidence 实参且与其它字段混用（SelfMixed） | **非法**：声明期拒绝，不静默降级 | 不产生任何字段                                   |

四行互不混淆：第 2 行是「普通值类型 / 数据族」一律数据字段；第 3 行是「命题族但自引用」
的 admission 数据字段；第 4 行是「命题族但位置不合法」一律声明期拒绝。**不存在「前向引用
也算数据字段」这条路径**——前向引用既不占数据槽，也不进运行期数据索引。

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }     // 空间 Proof

Box: Type = {                         // 正例：w 是 evidence
    v: Int,          // 数据字段
    w: Pos(v),       // evidence：Pos 是 Proof 族，实参 v 是严格前序数据字段
    z: Int,          // 数据字段；运行期索引 = 1（跳过 w）
}

Buf: Type = {                         // 反例：data 仍是数据字段
    n: Int,                 // 数据字段
    data: Array(Int, n),    // 数据字段：Array 是 Data 族，n 只决定长度，不生成证明
}

Admission: Type = {                   // 自引用精化：数据字段，不是 evidence
    v: Pos(v),           // Proof 族但实参是自身 ⇒ admission（表第 3 行）
}
```

**evidence 字段只能依赖严格前序数据字段。** 实参不得引用另一个 evidence 字段、不得前向
引用后序字段、不得引用自身。这条约束保证构造点按声明序走到该字段时所有实参已有编译期
值，命题是闭项，可交证明内核验证。

**`base` 不进运行期布局。** evidence 字段的基类型（精化类型的 `base`）只是内核判等与
归一化用的类型信息，绝不为该字段分配运行期槽位。evidence 字段也没有默认值——它没有
运行期值可给。

#### 8.3.2 构造点义务与证明

**源级构造只有一种形态：数据参数。** evidence 字段**不占任何构造实参位**——既没有
「把 witness 当值传进去」的写法，也没有「证据参数位」。构造的 arity 只数数据字段：
**编译期 arity = 运行期 arity = 数据字段数**。

**证据不是构造实参，来自构造点自动生成的证明义务。** 构造一条记录时，编译器为每条
evidence 字段生成一条证明义务：

1. 取该字段实参引用的严格前序数据字段的编译期值；
2. 代入字段的命题，得到闭命题（`Pos(3)` 归约为 `3 > 0`）；
3. 交证明内核按当前逻辑签名验证（RFC-027 §4）。

判定是三值的：

| 判定结果  | 编译期行为                                           |
| --------- | ---------------------------------------------------- |
| Proved    | 通过；证书编译期留存、运行期擦除                     |
| Disproved | 编译错误 + 反例（**E4018**）                         |
| Unproven  | 编译错误 + 未解命题 + 原因 + 补证据提示（**E2031**） |

**Unproven 表示证明内核尚未确认该命题。** 此时补充证据：写一个返回类型等于该命题的
**独立证明函数**，或在证明库里登记一条**命名证明**，由构造义务引用（RFC-027 §4.3）。
evidence 字段在构造点没有实参位。源级多传一个证据实参（`Box(3, 5, evidence)`）会报
E1010 / E1014 一族参数错误。

自引用精化字段（`v: Pos(v)`）是数据字段：它的约束在构造点按既有的精化义务判定（§8.4），
不产生 evidence 义务，也不改变字段的运行期索引。

#### 8.3.3 泛型记录：proof family 参数 `P: T -> Proposition`

泛型记录可以带一个 **proof family 参数** `P`——它的 kind 是 `T -> Proposition`：接受一个
类型参数、返回一个命题。`Proposition` 是逻辑签名里 `Proof` 空间的 sort 别名（RFC-027
§4.1），不是源级的类型名；源级写法与普通类型级函数参数同形，kind 约束在声明与实例化处
判定：

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,        // 数据字段
    w: P(v),     // evidence：P 是 Proof 族，实参 v 是严格前序数据字段
}
```

- `P` 的 kind 与 §8.3.1 的判据同源：**结果空间必须是 `Proof`**。把数据类型族（如
  `Array`）传给 `P` 是 kind 不符，在声明或实例化处直接拒绝——这是类型错误，不是
  「`w` 退化成数据字段」。
- `P` 是编译期参数位，不占运行期槽。实例化 `Cell(Int, Pos)` 时 `P` 绑定到证明族
  `Pos`，`w` 的命题变成 `Pos(v)`，evidence 判定与 §8.3.1 逐字相同。
- 判定在**实例化后**重跑一次。
- `P` 未绑定（泛型未实例化）时，`w` 的结果空间仍是 `Proof`（kind 已声明），但命题是
  开项，构造点返回 Unproven——不静默放行，也不退化成数据字段。

#### 8.3.4 跨模块导出

含 evidence 字段的记录跨模块使用时，命题与证据随类型定义一起导出，导入方不按字段名
重猜。导出物携带：类型族参数的 kind（含 proof family 参数）、每条 evidence 字段的证明
义务，以及每条 evidence 字段的证据槽——命题、显式证据来源或已验证证书、产出它的逻辑
签名哈希。

导入方用**自己的当前逻辑签名**验证这些命题：签名哈希不一致时，按 RFC-027 §4.1 的三条
显式路径处理——翻译项、桥接公理、或在导入方签名下重新证明。导入方不得直接复用导出方
的结论。

被引用的证明库条目必须出现在导入方的库列表里；否则结论是 Unproven，诊断提示登记该库
或写桥接公理。

> **实现状态（V1）**：当前实现只做导入方重证 + 逐库来源指纹比对；翻译项与桥接公理待
> RFC-027 §4.1 内核；`evidence_ref`/`certificate_ref` 两槽不物化（D1 A），`signature_hash`
> 为导出侧证据载荷指纹。

#### 8.3.5 类型级使用与值级拒绝

evidence 字段**只能类型级使用**。类型位置上的 `b.w` 是**用户可写的类型级语法**，指的是
该字段的**证据项**（证明项），不是运行期值：它指向该字段登记的证据引用，可作为另一条
命题的前提。V1 的语义是 **admission**（该证据槽命题在构造点已被证明；见
6.9.5-B.3 §五），不是按逻辑签名重放（§4.2 未落地）。

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Box: Type = {
    v: Int,
    w: Pos(v),
}

// 类型级使用：把 bb.w 当证据前提，不是取值
Holds: (bb: Box) -> Type = { bb.w }
needW: (b: Box, h: Holds(b)) -> Int = { b.v }
```

**值级读取 evidence 字段一律拒绝**：在值表达式里读 `b.w` 报 **E1114**
（`witness_field_not_readable`）。字段路径不是值项，求值器与运行期表示都不为它产物化
值。需要运行期数据时，把该字段建成普通数据字段。

```yaoxiang
b = Box(3)
x = b.w        // ❌ 值级读取 witness 字段 → E1114
```

> **设计依据**：[RFC-027 §14.5](../../rfc/accepted/027-compile-time-evaluation-types.md)
> （类型级使用的项形态，以及对 4A「类型级无用户语法」一条的取代）。类型级字段路径的语法
> 与解析已落地：类型位接受单层 `ident.ident`；值级读取仍报 E1114。

#### 8.3.6 不可变性、擦除与诊断码

**5A：含 evidence 字段的记录整体不可变。** 数据字段不得声明 `mut`、不得字段赋值、不得
`&mut` 借用、不得作为写方法的接收者（含自动写借用）。否则 evidence 的命题可能因字段
改写而失效。违反报 **E1115**（`witness_record_immutable`）。不含 evidence 字段的记录
不受此限制。

**擦除。** evidence 字段不占运行期槽，运行期布局只含数据字段；证明证书编译期留存、运行期
完全擦除（RFC-027 §13）。运行期数据索引只按数据字段计——记录 `{ v, w, z }` 的 `z` 的数据
索引是 1（跳过 witness 字段 `w`）。运行期模式下的布尔检查（§8.4）与 evidence 无关——它
检查的是运行期值，不是证书。

**诊断码分工**（各码各管一面，不互相顶替）：

| 码        | 触发                                        | 语义                               |
| --------- | ------------------------------------------- | ---------------------------------- |
| **E4018** | 构造点的 evidence 命题被判伪                | 精化谓词违反，附反例               |
| **E2031** | 构造点的 evidence 命题 Unproven（精化通道） | 精化约束无法证明，提示补显式证据   |
| **E1114** | 值级读取 evidence 字段                      | evidence 字段不可值级读取          |
| **E1115** | evidence 记录的可变写法                     | 该记录整体不可变                   |
| **E4023** | 非精化通道的一般性 Unproven                 | 一般性无法证明，带命题、原因与位置 |

**声明期拒绝清单**（与 [RFC-027 §14.6](../../rfc/accepted/027-compile-time-evaluation-types.md)
的四类表逐条一致）：空间为 `Proof` 的字段出现下列形态时在声明处直接拒绝，不进构造点、
也不静默降级为数据字段：

| #   | 拒绝形态                                                                  | 说明                                                                    |
| --- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| 1   | 前向引用后序字段 `fₕ (h > i)`                                             | 位置非法                                                                |
| 2   | 引用另一个 evidence 字段作实参                                            | 位置非法                                                                |
| 3   | 把 `fᵢ` 自身当 evidence 实参且与其它字段混用（SelfMixed，如 `P(fᵢ, fₕ)`） | 位置非法；纯自身 `P(fᵢ)` 是 §8.3.1 第 3 行的 admission 数据字段，不拒绝 |
| 4   | proof family 参数 `P` 的 kind 为数据类型族（§8.3.3）                      | kind 不符，声明/实例化处类型错误                                        |

**evidence 字段不得有默认值**（`w: Pos(v) = expr`，DefaultOnEvidence）：evidence 字段没有
运行期值可给，构造视图也没有它的实参位，写默认值在声明期拒绝。这是独立的字段声明检查，
不与上表四类合并计数，也不按「有默认值的数据字段」静默处理；`StructFieldInfo.has_default`
对 witness 恒为 `false`。§3.1.1 的默认值规则（有默认值构造时可省略、无默认值必填）只作用于
数据字段。

空间为 `Data` 的数据类型族应用与空间为 `Proof` 的纯自引用精化（`v: Pos(v)`，admission）
都是合法数据字段，不属非法位置。泛型未实例化时命题是开项，构造点返回 Unproven（§8.3.3），
不是声明期拒绝。

### 8.4 Assert 精化类型与 assert 断言

`assert` 和 `Assert`
是同一精化原语的两面——由 dispatch 分派管道按"谓词自由变量编译期是否可及"自动选择。

**核心签名**：`assert: (cond: Bool, ?msg: String | Error) -> Assert(IsTrue(cond))`

**dispatch 分派规则**：

| 判据                                           | 模式        | 行为                                                               |
| ---------------------------------------------- | ----------- | ------------------------------------------------------------------ |
| 所有自由变量编译期已知（泛型参数、编译期常量） | CompileTime | 进证明管道：true → 擦除为 Void，false → 编译错误（Never 不可居留） |
| 存在运行时自由变量（函数参数、外部输入）       | Runtime     | 插入运行时 Bool 检查，向流敏感假设集 Γ 注入精化事实                |

dispatch 是**按声明强度检查**（§7.1）在谓词位的实例。同一原则覆盖全部强度阶梯：无强度声明的
经典类型不进证明管道、不做量词推断；谓词标注（本节）、q=0 槽（§7.1）、依赖记录字段
（§8.3）与关系谓词各按其声明形态承担相应检查，成本随声明强度走，不由全局分析决定。

**流敏感假设集 Γ**：

编译器维护每个控制流点的已知命题集合：

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP 传播
mut x = x - 5       // Γ = {}  ← mut kill set：旧假设失效
```

`mut` 变量赋值后，涉及该变量的所有假设被移除（kill set）。分支合流时 Γ 取各分支交集。

### 8.5 Terminates：终止测度谓词

`Terminates` 是**内置谓词**，与 `Int`、`Never`
同属核心原语（内建名，不是关键字）。它把一个**测度**绑定到一段计算上，声明该计算终止，并给出终止的见证。

**形态**：两个元数，同一个谓词：

| 形态                    | 锚点           | 用途                                                         |
| ----------------------- | -------------- | ------------------------------------------------------------ |
| `Terminates(m)`         | 所在绑定的名字 | 默认形态——自递归函数、循环                                   |
| `Terminates(FnType, m)` | 显式函数类型   | 需显式指明测度归属时（测度定义在别处、同一测度服务多个计算） |

```yaoxiang
// 测度：普通函数，可单测、可复用，不参与运行时
gcd_measure: (a: Int, b: Int) -> Int = { b }

// 二元形态：测度定义在别处，显式指明归属
gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// 一元形态：锚点即绑定名，测度是作用域内的表达式
// 循环体是 `{}` 块，其值由尾表达式给出（spec §2.9）：体尾写了表达式才不是 `Void`
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n {
        i = i + 1
        i
    }
    return acc
}
```

**语义**：`Terminates(m)`
精化的就是它所在类型位所标注的那段计算的值类型。义务落在该计算上——函数落在每个递归调用点，循环落在回边——均为「下一状态的测度严格小于当前状态的测度」，并在该点的路径守卫下判定。

调用点的义务为 `m(callee_args) < m(caller_args)`；回边的义务为 `m(下一轮) < m(本轮)`。两者形式同一。

> **为何覆盖循环**：循环是匿名构造，通常无法被指称。绑定名即是名字——`acc: Terminates(n - i) = while ...`
> 中的 `acc` 提供了锚点，循环因此可指称。这是 `Terminates` 一元形态作用于循环的理由。

**测度**：不限制返回类型（不强制自然数）；其上的「严格递减」由该类型上可用的适定序给出。测度是否良基（如返回
`Int` 时是否 `>= 0`）是一条**独立的义务**，与递减义务同样由编译期证明管道判定。

**触发**：终止检查由**精化类型**触发——类型一旦被精化即进验证模式。未被精化的普通类型（如裸 `while`
循环、无精化签名的函数）不进验证模式，不生成终止义务。

**自动探索优先**：编译器先自动探索测度（线性秩函数、谓词违反计数、有界递增递减、乘法缩放四个模板），探索不出时才需要显式给出
`Terminates`。

**运行时表示**：纯编译期实体，随 witness 擦除，不进运行时二进制。

> 完整设计见
> [RFC-027 §6.9](../../rfc/accepted/027-compile-time-evaluation-types.md)（语义）与
> [RFC-027a](../../rfc/accepted/027a-termination-explicit-measure.md)（落地机制）。

---

## 第九章：类型联合与交集

### 9.1 类型联合

```
TypeUnion     ::= TypeExpr '|' TypeExpr
```

### 9.2 类型交集

```
TypeIntersection ::= TypeExpr '&' TypeExpr
```

**语法**：类型交集 `A & B` 表示同时满足 A 和 B 的类型

```yaoxiang
// 接口组合 = 类型交集
DrawableSerializable: Type = Drawable & Serializable

// 使用交集类型
process: (T: Drawable & Serializable)(item: T, screen: Surface) -> String = {
    item.draw(screen)
    return item.serialize()
}
```

---

## 第十章：函数重载与特化

### 10.1 函数重载

```yaoxiang
// 基本特化：使用函数重载（编译器自动选择）
sum: (arr: Array(Int)) -> Int = {
    return native_sum_int(arr.data, arr.length)
}

sum: (arr: Array(Float)) -> Float = {
    return simd_sum_float(arr.data, arr.length)
}

// 通用实现
sum: (T: Add)(arr: Array(T)) -> T = {
    result = Zero::zero()
    for item in arr {
        result = result + item
    }
    return result
}
```

### 10.2 平台特化

```yaoxiang
// 平台类型枚举（标准库定义）
Platform: Type = { X86_64: () -> Platform, AArch64: () -> Platform, RISC_V: () -> Platform, ARM: () -> Platform, X86: () -> Platform }

// P 是预定义泛型参数名，代表当前编译平台
sum: (P: X86_64)(arr: Array(Float)) -> Float = {
    return avx2_sum(arr.data, arr.length)
}

sum: (P: AArch64)(arr: Array(Float)) -> Float = {
    return neon_sum(arr.data, arr.length)
}
```

---

## 第十一章：类型属性

YaoXiang 只有一种类型属性需要区分：线性 vs 可复制。由编译器自动推导。

### 11.1 Move（默认所有权转移）

所有类型默认遵循 Move 语义。赋值、传参、返回 = 所有权转移。

```yaoxiang
// 含堆缓冲字段的 struct 不派生 Dup（字段落 Move）→ 默认 Move
Buf: Type = { data: Vec(Float) }
b: Buf = Buf([1.0, 2.0])
q = b           // Move，b 不可再读
```

### 11.2 Dup（浅拷贝：复制句柄，共享数据）

**Dup 属性用于引用/令牌类型与内部引用计数的句柄值类型**。Dup 类型的赋值 = 浅拷贝——复制句柄/令牌，底层数据共享。多个持有者指向同一块数据。

| 类型          | 属性   | 说明                                                       |
| ------------- | ------ | ---------------------------------------------------------- |
| `&T`          | Dup    | 零大小读取令牌，复制令牌 = 多个视角指向同一数据            |
| `ref T`       | Dup    | Rc/Arc 复制 = 引用计数+1，共享堆数据                       |
| String, Bytes | Dup    | 内部引用计数，赋值复制句柄共享底层 buffer                  |
| `&mut T`      | Linear | 零大小写入令牌，独占，不可复制                             |
| struct        | 派生   | 所有字段可复制（原语值类型 ∪ Dup）→ Dup，否则 Move（#398） |
| tuple         | 派生   | 逐元素判定，同 struct 规则（#398）                         |
| 其他所有类型  | Move   | 默认所有权转移                                             |

**原语值类型**（Int, Float, Bool,
Char）是编译器内置的特殊处理：赋值时自动值复制，两个值完全独立。这是编译器的原生行为，不属于 Dup 类型属性。

**派生规则**（#398 定案）——「所有字段均为 Dup 时自动派生」无法字面执行：
原语字段（Int 等）本身不属于 Dup，`{ x: Int, y: Int }` 会被误判为 Move。可执行形式：

1. **可复制字段集** = 原语值类型（Int / Float / Bool / Char / Range）∪ Dup（`&T`、`ref T`、String /
   Bytes、函数值（#352）、已达 Dup 的组合类型）；
2. **struct**：所有字段都在可复制字段集内 → 派生 Dup；**任一**字段落 Linear（`&mut T`）或 Move（嵌套 Move
   struct /
   Vec、Dict 等容器 / 资源）→ 整体保持 Move（不引入「部分可复制」的中间态）；evidence 字段没有运行期值，不参与派生（§8.3）；
3. **tuple**：与 struct 同规则，逐元素判定；空元组（单位）即 `Void`；
4. **派生是递归的**：字段为具名类型（如 `target: Point`）时展开其定义再判定，`A = { b: B }`
   随 B 的派生结果走；循环别名按深度上限保守落 Move；
5. **不在派生范围**（仍 Move，另案）：容器（Vec / Dict / Set / Option / Result / Array）与 enum。

```yaoxiang
// &T: Dup，可自由别名
view: &Point = &p
view2 = view     // Dup：复制令牌，两者均有效
print(view.x)    // 可用
print(view2.x)   // 可用

// &mut T: Linear，不可复制
mut_ref: &mut Point = &mut p
// r2 = mut_ref  // ❌ &mut T 不是 Dup，不能复制
```

### 11.3 Clone（显式深复制）与 Dup 的关系

**Clone** 是显式深复制接口。所有类型都可以实现 Clone，提供 `.clone()` 方法。

```yaoxiang
// Clone 接口定义（标准库）
Clone: Type = {
    clone: () -> Clone
}

// 使用
p: Point = Point(1.0, 2.0)
backup = p.clone()    // 深复制，p 仍然可用
p2 = p.clone()        // 可多次克隆
```

**Dup 与 Clone 的区别**：

|              | Dup                                 | Clone                     |
| ------------ | ----------------------------------- | ------------------------- |
| **语义**     | 浅拷贝：复制句柄/令牌，底层数据共享 | 深拷贝：创建完整独立副本  |
| **调用方式** | 隐式（赋值/传参自动）               | 显式（`.clone()`）        |
| **修改影响** | 互相影响（共享底层数据）            | 互不影响（独立副本）      |
| **适用类型** | `&T` 令牌、`ref T`                  | 任何实现 Clone 接口的类型 |
| **成本**     | 零开销（令牌是零大小类型）          | 视类型而定                |

**Dup 不蕴含 Clone，Clone 不蕴含 Dup**——它们是两个正交的概念：

```yaoxiang
// Dup 类型：复制令牌，底层数据共享
view: &Point = &p
view2 = view        // Dup：复制令牌，两者指向同一个 p
print(view.x)       // 可用
print(view2.x)      // 可用，看到的是同一份数据

// 原语值类型：编译器自动值复制（不是 Dup）
x: Int = 42
y = x               // 值复制，x 和 y 完全独立
print(x)            // 可用

// Clone：显式深拷贝，创建独立副本
p: Point = Point(1.0, 2.0)
q = p.clone()       // Clone：深复制，p 仍然可用

// 非 Dup 类型（字段落 Move，不派生）：Move 转移所有权
buf: Buf = Buf([1.0, 2.0])
buf2 = buf          // Move：Buf 含 Vec 字段，不派生 Dup（见 §11.2 派生规则）
```

**设计意图**：

- Dup 用于令牌/引用类型，解决"多个视角看同一份数据"的问题
- Clone 用于需要独立副本的场景，显式调用让成本可见
- 原语值类型（Int/Float/Bool/Char）的复制是编译器内置行为，不属于 Dup
- 自定义类型默认 Move（零拷贝高性能）；字段全可复制时自动派生 Dup（§11.2 派生规则）

## 第十二章：借用令牌类型

### 12.1 核心概念

`&T` 和 `&mut T` 是**零大小的编译期令牌类型**。它们不是"引用"，而是"访问权限的类型级证明"。

```
&T      →  零大小，冻结源数据（禁止 WriteToken 在此期间获取），
          冻结保证下多份只读安全 → Dup（可复制）
&mut T  →  零大小，独占读写（禁止任何其他令牌），
          独占访问下复制无意义 → Linear（非 Dup）
```

**关键特性**：

- 令牌是**普通类型**，遵循和所有其他类型一样的作用域规则
- 不需要生命周期标注 `'a`
- 不需要专用借用检查器——类型属性（Dup/Linear）自然推导权限
- 编译后完全消失，零运行时开销

### 12.2 基本使用

```yaoxiang
// 方法端：声明参数类型，决定需要的权限
Point.print: (self: &Point) -> Void = {
    print(self.x)               // &Point 令牌授予读权限
    print(self.y)
}

Point.shift: (self: &mut Point, dx: Float, dy: Float) -> Void = {
    self.x = self.x + dx        // &mut Point 令牌授予写权限
    self.y = self.y + dy
}

// 调用端：编译器自动选择借用或 Move
p = Point(1.0, 2.0)
p.print()                       // 编译器自动创建 &Point 令牌
p.shift(1.0, 1.0)               // 编译器自动创建 &mut Point 令牌
p.print()                       // OK，上一个令牌已随 shift 调用结束而释放

// 多个 &T 令牌共存——Dup 类型允许自由复制
distance: (a: &Point, b: &Point) -> Float = {
    sqrt((a.x - b.x)**2 + (a.y - b.y)**2)
}
d = distance(p, p2)
```

### 12.3 令牌的作用域与传播

令牌是普通类型，因此支持所有普通类型的操作：

**返回令牌**——令牌随返回值一起传播：

```yaoxiang
// ✅ 子令牌和父令牌一起返回
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}

p = Point(1.0, 2.0)
(px_ref, p) = p.get_x()        // 令牌返回给调用者
print(px_ref)                    // OK，令牌仍在作用域
```

**存结构体**——结构体可以携带令牌字段：

```yaoxiang
// ✅ 结构体携带令牌作为字段
Window: Type = {
    target: Point,
    view: &Point,              // 令牌字段——持有对 target 的只读视图
}
```

**闭包不捕获，上下文在创建点固化**——闭包只吃自己的参数，需要外层数据时通过柯里化在创建点把值固化进闭包：

```yaoxiang
// ✅ 上下文经柯里化固化：threshold 是参数，gt_point(threshold) 在创建点把值固化进闭包
gt_point: (t: Float) -> (p: Point) -> Bool = (p) => p.x > t
filter_by_threshold: (items: List(Point), threshold: Float) -> List(Point) = {
    items.filter(gt_point(threshold))
}
```

> 注：闭包（函数值）逃逸后其定义处作用域可能已死，故不得隐式捕获外层变量；但调用点（创建点）作用域必然存活，上下文在该点固化为值进入闭包是安全的。

### 12.4 自动借用选择

调用端编译器按以下优先级自动选择：

```
1. 如果实参后续还有使用 → 优先创建令牌（&T 或 &mut T，根据方法签名）
2. 如果实参后续不再使用 → Move
3. 优先匹配顺序：&T < &mut T < Move
```

```yaoxiang
p = Point(1.0, 2.0)
p.print()          // print 的参数类型为 &Point → 编译器创建 &Point 令牌
p.shift(1.0, 1.0)  // shift 的参数类型为 &mut Point → 编译器创建 &mut Point 令牌
p2 = p             // 后续不再使用 → Move
```

**方法接收者跟随签名语义**（RFC-011a 接收者拼写约定同款）：接收者是 `&T` → 只读借用令牌；`&mut T`
→ 可变借用令牌；按值 →
Move（消费接收者）。调用点产生的借用令牌随调用结束释放（transient，§12.5 区间语义）；接口的借用接收者由接口作者显式声明
`&Self`，impl 签名经 `Self ↦ impl 类型` 替换后须与接口完全一致（RFC-011a §3）。

### 12.5 令牌冲突检测

令牌冲突检测是**借用霍尔命题**（RFC-009a），不是独立的流敏感分析。编译器自动生成借用命题（`borrow_conflict`/`use_after_move`/`use_after_drop`/`mut_violation`）送入证明管道验证；令牌活性是区间
`[created_at, last_use]`（见 RFC-009a §反向 BFS 活性分析）：

```yaoxiang
// ❌ &mut 和派生的 &T 不能同时活跃
bad_alias: (p: &mut Point) -> Void = {
    p.x = 10.0                   // ✅ 正常使用 WriteToken
    print(p.y)
}

// ✅ 令牌作用域结束后自动释放
good_seq: (p: &mut Point) -> Void = {
    {
        // 内部作用域
        print(p.x)               // 使用 &mut Point
    }
    // 内部作用域结束
    p.x = 10.0                   // ✅ WriteToken 仍可用
}

// ❌ 同一实参不能同时创建 &mut 令牌和其他令牌
alias_bad: (a: &mut Point, b: &Point) -> Void = { ... }
p = Point(1.0, 2.0)
alias_bad(p, p)                  // ❌ p 同时派生 &mut 和 & 令牌
```

### 12.6 编译器内部：品牌机制

用户从不接触品牌。编译器在内部为每个令牌分配编译期唯一标识：

```
用户看到的编译器内部表示
────────────────────────────────────────
&Point         →  ReadToken(Point, #N)    // #N 是编译期唯一整数
&mut Point     →  WriteToken(Point, #M)   // #M 是编译期唯一整数
```

品牌的用途：

- **防伪造**：令牌由所有者胶囊颁发，构造点不存在伪造入口
- **关联追踪**：字段访问派生的 `&Float` 携带派生品牌（`#N.field_x`），编译器可追踪到父令牌
- **冲突检测**：同源 WriteToken 与派生 ReadToken 的活跃区间互斥

品牌在单态化和内联后完全消失，生成的机器码中不存在。**零运行时开销。**

### 12.7 令牌 Sum 类型

```
&BorrowToken ::= &T          // ReadToken（冻结源数据 → Dup 安全）
               | &mut T      // WriteToken（独占读写 → Linear）
```

### 12.8 借用令牌 vs ref

|        | `&T` / `&mut T`                  | `ref`                   |
| ------ | -------------------------------- | ----------------------- |
| 做什么 | 看一眼/原地改                    | 共享持有                |
| 范围   | 随令牌值的作用域                 | 跨作用域                |
| 成本   | 零开销（零大小类型，编译后消失） | Rc 或 Arc（编译器选）   |
| 逃逸   | 可（令牌随返回值/结构体传播）    | 本来就是用来逃逸的      |
| 跨任务 | 不可（令牌未实现跨任务传递）     | 可（编译器自动选 Arc）  |
| 环检测 | 不涉及                           | 任务内静默，跨任务 lint |

---

## 附录：类型定义速查

### A.1 类型定义

```
// === 记录类型（花括号） ===

// 记录类型
Point: Type = { x: Float, y: Float }

// 带变体的记录类型（使用函数字段）
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Result(T, E), err: (E) -> Result(T, E) }

// === 依赖记录 Σ（evidence 字段，见 §8.3） ===

// 编译期谓词 + evidence 字段：w 不占构造参数位与运行期数据槽
Pos: (v: Int) -> Type = { v > 0 }
Box: Type = { v: Int, w: Pos(v) }

// === 接口类型（花括号，字段全为函数） ===

// 接口定义
Serializable: Type = { serialize: () -> String }

// 实现接口的类型
Point: Type = {
    x: Float,
    y: Float,
    Serializable    // 实现 Serializable 接口
}

// === 函数类型 ===

Adder: Type = (Int, Int) -> Int

// === 终止测度（内置谓词，见 §8.5） ===

// 一元：锚点即绑定名（自递归函数、循环）
// 体尾须给出值——`while` 的值 = 循环体块的值 = 尾表达式（spec §2.9）
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n { i = i + 1; i }
    return acc
}

// 二元：显式指明测度归属（测度定义在别处）
gcd_measure: (a: Int, b: Int) -> Int = { b }
gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

### A.2 泛型语法

```
// 泛型类型
List: (T: Type) -> Type = { data: Array(T), length: Int }
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Result(T, E), err: (E) -> Result(T, E) }

// 泛型函数
map: (T: Type, R: Type)(list: List(T), f: (T) -> R) -> List(R) = { ... }

// 类型约束
clone: (T: Clone)(value: T) -> T = value.clone()
combine: (T: Clone + Add)(a: T, b: T) -> T = body

// 关联类型
Iterator: (T: Type) -> Type = { Item: T, next: () -> Option(T) }

// 编译期泛型：N 在类型位置 (k: N) 被引用 → 编译期值参数
factorial: (N: Int)(k: N) -> Int = { ... }
Measure: (T: Type, N: Int) -> Type = { data: Array(T, N), length: N }

// proof family 参数：kind 是 T -> Proposition（结果空间必须是 Proof）
Cell: (T: Type, P: (T: Type) -> Type) -> Type = { v: T, w: P(v) }

// 条件类型
If: (C: Bool, T: Type, E: Type) -> Type = match C { True -> T, False -> E }

// 函数特化
sum: (arr: Array(Int)) -> Int = { ... }
sum: (arr: Array(Float)) -> Float = { ... }
```

### A.3 类型属性速查

```
// === Move（默认） ===
// 所有类型默认 Move。赋值、传参、返回 = 所有权转移

// === 原语值类型（编译器内置） ===
Int, Float,     // 赋值时自动值复制，两个值完全独立
Bool, Char      // 编译器按原语值类型内置处理

// === Dup（浅拷贝：复制句柄，共享底层数据） ===
&T              // 零大小读取令牌，复制令牌 = 多个视角指向同一数据
ref T           // Rc/Arc 复制 = 引用计数+1，共享堆数据
String, Bytes   // 内部引用计数，复制句柄共享底层 buffer
struct / tuple  // 派生：所有字段 ∈（原语值类型 ∪ Dup）→ Dup（#398）

// === 不派生（保持 Move） ===
Vec/Dict/Set    // 容器与 enum 不在派生范围（#398）

// === Linear ===
&mut T          // 零大小写入令牌，Linear（独占，不可复制）

// === Clone（显式深复制） ===
value.clone()   // 创建独立副本，修改不影响原值
```

### A.4 借用令牌速查

```
// === 借用令牌 ===
&T              // 零大小编译期读令牌，冻结源数据 → Dup（可复制）
&mut T          // 零大小编译期写令牌，独占读写 → Linear（不可复制）

// 调用端自动选择
// 1. 实参后续还有使用 → 创建令牌
// 2. 实参后续不再使用 → Move
// 3. 优先匹配：&T < &mut T < Move

// 令牌传播
// ✅ 可返回、可存结构体、可被闭包捕获
// ❌ 不可跨任务（令牌未实现跨任务传递）
```

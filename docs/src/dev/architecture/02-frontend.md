# 前端与类型

> 本文描述 L2 的词法、语法与类型表示边界：token 如何产出、Pratt 解析器如何组织、类型在 AST 与
> `MonoType` 之间如何转换。
> 分层与路由见 [01-architecture.md](01-architecture.md)；IR 与验收判据见
> [03-ir-and-criteria.md](03-ir-and-criteria.md)。

## 词法

`src/frontend/core/lexer/`：

| 文件           | 职责                                                              |
| -------------- | ----------------------------------------------------------------- |
| `tokenizer.rs` | 扫描循环：空白、注释、符号、标识符、数字、字符串、f-string 的入口 |
| `tokens.rs`    | `TokenKind`（唯一 token 种类来源）与 token 结构                   |
| `symbols.rs`   | 关键字与符号表                                                    |
| `literals.rs`  | 数字（各进制/分隔符/后缀）、字符、字符串、转义、f-string 字面量   |
| `state.rs`     | 词法状态（位置、插值栈、错误收集）                                |

规则：

- 每个 token 携带源文件绝对 span（起止行列/偏移）；后续阶段不得重算或猜测位置。
- 数字扫描只有一条路径：按基数解析，统一处理分隔符、前缀、指数与溢出；不在调用点复制扫描逻辑。
- 转义解码只有一份实现；字符串、字符、f-string 共用。
- f-string 在词法期切分文本段与插值表达式；插值的 span 记源文件绝对偏移。插值内部的表达式交给 parser 解析，词法层不嵌套一次完整 tokenize。
- 非法字面量必须报诊断并产出可继续的 token（错误恢复），不得 panic 或静默吞掉。
- 词法错误码与帮助文本在 `src/util/diagnostic/codes/` 与 `locales/` 中定义；改文案同步改所有语种。

## 语法

`src/frontend/core/parser/`：

| 文件                  | 职责                                                            |
| --------------------- | --------------------------------------------------------------- |
| `mod.rs`              | 入口：`parse_module` / 表达式入口 / 与调用方的接口              |
| `parser_state.rs`     | token 游标、作用域内的声明累积、`TypeEnvProbe` 注入             |
| `pratt/precedence.rs` | **唯一**优先级与算子属性表                                      |
| `pratt/nud.rs`        | 前缀/原子解析（字面量、标识符、分组、块、if、match、lambda…）   |
| `pratt/led.rs`        | 中缀/后缀解析（二元、赋值、调用、字段、索引、`?`、`as`、`in`…） |
| `statements/`         | 语句与声明：绑定、函数、类型、导入、模式、类型语法              |
| `probe.rs`            | `TypeEnvProbe` trait 与 `NameKind`；parser 只通过它问类型层     |

规则：

- Pratt 解析只有一套绑定力阶梯，全部在 `precedence.rs`。新增运算符只改这张表 + token +
  `ast::BinOp` + SPEC + 测试。
- 结合性由表显式声明；不靠 `bp_right = bp_left + 1` 这类隐式约定。
- `parser` 不持有类型语义：不判定内置类型名、不判定谓词名、不做类型检查；需要这些事实时经
  `state.probe()`。
- `Type::Name` 构造时经探针定出 `NameKind`，后续 match 不再比较字符串。
- 括号的柯里语义：`(T)` 是完整类型（`Paren`），`(a: T) -> R` 是参数组；`NamedParen`
  只承载返回位具名 binder。
- 函数签名的形参名归 `Type::Fn.params`（`Param` 自带名字），不再引入平行的名字数组。

## 错误恢复

- 语法错误产出 `Expr::Error` / `StmtKind::Error`
  占位节点并跳过到同步点（`synchronize()`：语句边界、声明起始、块闭合）。
- 恢复后继续解析，尽量让一次编译报出多个独立错误；不得因一个语法错误丢弃整棵树。
- 错误节点的 span 指向出错 token；后续阶段遇到 Error 节点只做抑制，不重复报同一错。
- 多文件形态按单元隔离：一个文件 parse 失败不影响其他单元的诊断收集。

## 两种表示

| 表示        | 位置                              | 角色                                                                    |
| ----------- | --------------------------------- | ----------------------------------------------------------------------- |
| `ast::Type` | `src/ast/mod.rs`                  | 语法层的类型表达式；由 parser 构造，只在 L2/L3 的编译期语义中使用       |
| `MonoType`  | `src/frontend/core/types/mono.rs` | L3 的工作表示与 IR 的类型标注；携带已解析的类型参数、类型变量与精化信息 |

`ast::Type` 当前 13 个变体：`Name` / `Struct` / `NamedStruct` / `Tuple` / `Fn` / `Generic` /
`Literal` / `Ptr` / `Ref` / `MetaType` / `ConstExpr` / `Paren` / `NamedParen`。其中 `Literal` /
`ConstExpr` / `MetaType` 及括号节点是**仅编译期**的形态；它们不得进入 IR。

`MonoType` 覆盖 `Never` / `Void` / `Bool` / `Int` / `Float` / `Char` / `Struct` / `Enum` / `Fn` /
`TypeVar` / `TypeRef` / `Generic` / `Union` / `Intersection` / `Ref` / `AssocType` / `MetaType` /
`Literal` / `Refined` / 依赖函数类型等；`TypeVar` 与替换态只存在于类型检查过程，不得进入 IR。

## 转换边界

- 唯一的生产侧转换是
  `impl From<ast::Type> for MonoType`（`types/mono.rs`）。类型检查、单态化与 IR 构造都消费
  `MonoType`。
- 生产侧**没有** `MonoType → ast::Type` 的反向转换；单态化只回写结构化结果，不重建语法类型。
- IR 的类型标注只能是 `MonoType` 中的**已解析子集**：`TypeVar`、`MetaType`、`Literal`、`ConstExpr`
  等编译期形态不得出现在指令操作数、函数签名或 `type_table` 中。
- 类型相等 = 身份 + 类型实参；字段表由 `apply_params` 从共享 `StructBody` 现算，不内联在类型值里。

## 类型身份

名义类型的身份是**规范路径**，不是裸名。身份只有一种编码：类型层的 `Nominal`（包装
`TypePath`），绑定层的 `DefPath` 加本次编译句柄 `DefId`；`DefPath::project`
是唯一限定名投影，投影只出不进（不得按点切分或截断身份串反解）。

载体（`types/mono.rs` 与 `types/identity.rs`）：

- `StructType.identity`、`EnumType.name`、`MonoType::Generic.name`、`MonoType::TypeRef` 携带
  `Nominal`；
- `StructBody.interfaces` 存接口身份；
- `module=""` 的平路径表示内建、类型参数或合成名；
- 凡经 `TypeDefinition` 声明的类型必须携带模块，std 不例外；从未声明的名字（幻名）不构成身份。

方法身份同源：方法表键是 `DefPath`，typecheck 经 `sema::import_face`
单点解析，IR 只读决议投影。用户可见语义见[语言规范 §2.3](../../reference/language-spec/type-system.md)。

## 内置类型名

内置类型名共 15 个：`Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` / `Int32` / `Int64`
/ `Float` / `Float32` / `Float64` / `Char` / `String` / `Bytes`。

- 拼写只有一种；`Int` / `Int64` / `String` 等没有小写或别名拼写。
- `()` 是 `Void` 的类型写法，由 `Type::Name{"()"}` 承载，不是独立变体。
- 权威解析表是 `MonoType::from_builtin_name`（`types/mono.rs`），`type-tables --report`
  的 T2 门禁拿它与 `CONST_PARAM_TYPES`、LSP 类型名清单三方对账。

## 名字定种与探针

parser 不持有类型语义：

- `parser/probe.rs` 定义 `TypeEnvProbe` trait 与 `NameKind`；parser 在构造 `Type::Name` 时经
  `state.probe()` 定种，一次定死。
- 生产入口注入 `BuiltinProbe`；单元测试用 `NullProbe`。
- `CONST_PARAM_TYPES`
  属 L3（`sema/probe.rs`），parser 不得硬编码内置类型名或谓词名（`check-boundary.py` B6）。

## 运算符表示

- `ast::BinOp` / `ast::UnOp` 是语法层的主表示。
- `const_data::BinOp` / `UnOp` 是编译期常量求值的表示；两侧按语义对齐，唯一映射点在
  `const_eval::convert_ast_binop`。
- 不为对齐而改名或复制第三套枚举；新增运算符只改优先级表、`ast` 与映射点。

## 类型表门禁

`tools/type-tables` 在构建期运行（`build.rs` 调用 `type_tables::build_gate`）：

| 检查           | 内容                                                                                    | 失败条件                                                                 |
| -------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| T1 构造点分列  | 扫描 `ast::Type` 变体，统计 parser 前向 / AST→AST 重建 / 反向桥三类构造点，并与基线对账 | 前向零构造变体未登记、已登记变体出现构造点、豁免点未命中、基线或口径漂移 |
| T2 名字表一致  | `from_builtin_name`、`CONST_PARAM_TYPES`、LSP 内置名清单                                | 同一名字三张表不一致；已删除拼写被加回                                   |
| T4 变体→臂一致 | `Type` 变体清单 vs `From<ast::Type> for MonoType` 的 match 臂                           | 变体无臂或臂指向已删变体（编译期已保证大部分）                           |

T1/T2 是构建硬失败；`REGISTERED_ZERO_FORWARD` 与 `DEAD_VARIANTS_03` 当前均为空表。

## 测试

- 词法：`lexer/tests/literals.rs`（各进制、转义、f-string、非法形态）。
- 语法：`parser/tests/`（表达式、语句、声明、类型、模式、错误恢复）。
- 优先级：`parser/tests/associativity.rs` 逐算子钉住结合性与层级；新增运算符必须补一条。
- 语料：`tests/yaoxiang/` 与 `tests/yaoxiang-multifile/` 覆盖端到端语法形态。

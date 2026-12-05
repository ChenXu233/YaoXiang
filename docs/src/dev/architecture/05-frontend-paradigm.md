# 前端：词法与语法

> 本文描述 L2 的当前结构与边界：词法如何产出 token、Pratt 解析器如何组织、错误如何恢复。
> 类型语义见 [03](03-type-unification.md)；阶段契约见 [02](02-stage-contract.md)。

## 词法

`src/frontend/core/lexer/`：

| 文件 | 职责 |
| --- | --- |
| `tokenizer.rs` | 扫描循环：空白、注释、符号、标识符、数字、字符串、f-string 的入口 |
| `tokens.rs` | `TokenKind`（唯一 token 种类来源）与 token 结构 |
| `symbols.rs` | 关键字与符号表 |
| `literals.rs` | 数字（各进制/分隔符/后缀）、字符、字符串、转义、f-string 字面量 |
| `state.rs` | 词法状态（位置、插值栈、错误收集） |

规则：

- 每个 token 携带源文件绝对 span（起止行列/偏移）；后续阶段不得重算或猜测位置。
- 数字扫描只有一条路径：按基数解析，统一处理分隔符、前缀、指数与溢出；不在调用点复制扫描逻辑。
- 转义解码只有一份实现；字符串、字符、f-string 共用。
- f-string 在词法期切分文本段与插值表达式；插值的 span 记源文件绝对偏移。插值内部的表达式交给 parser 解析，词法层不嵌套一次完整 tokenize。
- 非法字面量必须报诊断并产出可继续的 token（错误恢复），不得 panic 或静默吞掉。
- 词法错误码与帮助文本在 `src/util/diagnostic/codes/` 与 `locales/` 中定义；改文案同步改所有语种。

## 语法

`src/frontend/core/parser/`：

| 文件 | 职责 |
| --- | --- |
| `mod.rs` | 入口：`parse_module` / 表达式入口 / 与调用方的接口 |
| `parser_state.rs` | token 游标、作用域内的声明累积、`TypeEnvProbe` 注入 |
| `pratt/precedence.rs` | **唯一**优先级与算子属性表 |
| `pratt/nud.rs` | 前缀/原子解析（字面量、标识符、分组、块、if、match、lambda…） |
| `pratt/led.rs` | 中缀/后缀解析（二元、赋值、调用、字段、索引、`?`、`as`、`in`…） |
| `statements/` | 语句与声明：绑定、函数、类型、导入、模式、类型语法 |
| `probe.rs` | `TypeEnvProbe` trait 与 `NameKind`；parser 只通过它问类型层 |

规则：

- Pratt 解析只有一套绑定力阶梯，全部在 `precedence.rs`。新增运算符只改这张表 + token + `ast::BinOp` + SPEC + 测试。
- 结合性由表显式声明；不靠 `bp_right = bp_left + 1` 这类隐式约定。
- `parser` 不持有类型语义：不判定内置类型名、不判定谓词名、不做类型检查；需要这些事实时经 `state.probe()`。
- `Type::Name` 构造时经探针定出 `NameKind`，后续 match 不再比较字符串。
- 括号的柯里语义：`(T)` 是完整类型（`Paren`），`(a: T) -> R` 是参数组；`NamedParen` 只承载返回位具名 binder。
- 函数签名的形参名归 `Type::Fn.params`（`Param` 自带名字），不再引入平行的名字数组。

## 错误恢复

- 语法错误产出 `Expr::Error` / `StmtKind::Error` 占位节点并跳过到同步点（`synchronize()`：语句边界、声明起始、块闭合）。
- 恢复后继续解析，尽量让一次编译报出多个独立错误；不得因一个语法错误丢弃整棵树。
- 错误节点的 span 指向出错 token；后续阶段遇到 Error 节点只做抑制，不重复报同一错。
- 多文件形态按单元隔离：一个文件 parse 失败不影响其他单元的诊断收集。

## 测试

- 词法：`lexer/tests/literals.rs`（各进制、转义、f-string、非法形态）。
- 语法：`parser/tests/`（表达式、语句、声明、类型、模式、错误恢复）。
- 优先级：`parser/tests/associativity.rs` 逐算子钉住结合性与层级；新增运算符必须补一条。
- 语料：`tests/yaoxiang/` 与 `tests/yaoxiang-multifile/` 覆盖端到端语法形态。

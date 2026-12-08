---
title: 'P0-04 type-leak audit'
description: '类型信息在 IR、字节码、运行期与 Σ 证据边界上的泄漏清单与分类'
---

# P0-04 type-leak audit

> **快照**：`3dbfccd85`（P0-03 文档提交之后）。
>
> **方法**：静态扫描 `src/`
> 的类型表示与边界，结合已有测试锚点；本轮不改生产代码、不造新语料。结论中的“实测”指现有测试或代码路径可核对，未跑新的运行时探针。

## 1. 结论

共确认 **7 类泄漏面**，其中 3 类需要行为修正，2 类属于已接受擦除但缺文档，2 类属于规范超前：

| ID  | 泄漏面                                             | 证据                                                                                            | 类别                 | 去向                                  |
| --- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------- | ------------------------------------- |
| T1  | IR 校验把 `TypeVar` / `TypeRef` 视为“信息不足”放行 | `src/middle/ir/verify.rs` 的数值宽度兼容判据                                                    | 需修正（B/C）        | 校验器区分“未知”与“兼容”              |
| T2  | 显式未知 `TypeRef("?")` 可进入 IR                  | `src/middle/lower/scope.rs` 的 `UNKNOWN_VALUE_TYPE`；`src/middle/ir/tests/expr_result_types.rs` | 需修正（B/C）        | 未收敛类型在 IR 入口拒绝或带诊断      |
| T3  | `MetaType` / `DepFn` 仍出现在字节码类型表          | `src/middle/bytecode/file.rs` 的 type tag；`src/frontend/core/types/mono.rs` 的变体             | 需修正（B/C）        | 字节码只接受运行期可表示类型          |
| T4  | `Refined` 在字节码中折叠为 `base`                  | `src/middle/bytecode/file.rs` 的 `to_type_id`                                                   | 已接受擦除，缺文档   | 证明擦除；类型查询不得依赖 refinement |
| T5  | Σ witness / `Quantity::Zero` 不进入 RuntimeValue   | `StructFieldInfo.quantity`；`RuntimeValue::Struct`；`EvidenceSlot`                              | 已接受擦除，测试锚定 | 保持；补边界文档                      |
| T6  | `space` 实现为二值 `Data/Proof`，规范要求三值      | `src/frontend/core/types/eval/dependent_types.rs` 的 `SortSpace`；RFC-011c §5.1                 | 规范超前（D 类）     | 按 011c 迁移；未解出报错              |
| T7  | GAT / 条件类型 / 类型族缺少端到端                  | 规范 §6.2/§8.1/§8.2；设计纲要 §1.2.5                                                            | 规范超前（D 类）     | P0-05 矩阵登记；收编 011c 或显式延期  |

## 2. 扫描证据

### 2.1 类型表示面

`MonoType`（`src/frontend/core/types/mono.rs`）同时承载运行期类型与编译期类型：

- 运行期可表示：`Never`、`Void`、`Bool`、`Int`、`Float`、`Char`、`Struct`、`Enum`、`Fn`、`Generic`、`Union`、`Intersection`、`Ref`；
- 编译期/推断面：`TypeVar`、`TypeRef`、`MetaType`、`DepFn`、`Refined`、`AssocType`、`Literal`/`ConstExpr`
  等。

IR 注释明确要求 `TypeVar`、`MetaType`、`Literal`、`ConstExpr` 不得出现在 IR 类型标注；字节码却仍给
`MetaType` / `DepFn` 分配 type tag。这是 T3 的直接来源。

### 2.2 显式未知

`src/middle/lower/scope.rs` 定义
`UNKNOWN_VALUE_TYPE = "?"`，并明确“推断变量不得进 IR；未收敛类型保持显式未知”。`src/middle/lower/release.rs`
把 `TypeRef("?")` 视为不可释放类型；`src/middle/ir/verify.rs` 在宽度兼容判据中把 `TypeVar` /
`TypeRef` 当“信息不足”放行。

问题：`verify`
放行的是“未知”，不是“同型”；未知类型参与宽度比较时不会报错。T1/T2 的红态用例应覆盖“未知 vs 具体宽度”的赋值/返回。

### 2.3 擦除面

- `Refined` 在字节码 `to_type_id` 中只取 `base`；证明约束运行期不存在，属设计内擦除（T4）。
- Σ evidence 字段 `StructFieldInfo.quantity = Some(Quantity::Zero)`
  不进入构造函数实参；`RuntimeValue::Struct` 只带 `type_id`、字段句柄与 vtable，不含 witness（T5）。
- `TypeDefPayload.record_model`
  属 frontend 导出载荷；IR 没有 evidence 槽，跨模块证据只在编译期消费。该边界需要文档化，测试锚点见
  `src/frontend/module/tests/type_def_payload.rs` 与
  `src/middle/passes/codegen/tests/witness_constructor.rs`。

### 2.4 规范超前

- `SortSpace` 当前只有 `Data | Proof`；RFC-011c 要求 `Data/Proof/TypeLevel` + 模板。
- GAT（规范 §6.2）、条件类型（§8.1）、类型族（§8.2）在规范中有完整章节；实现侧缺少端到端验收，P0-05 逐项登记。
- `ProofContext` 目前携带 `env/assumptions/dep_graph/budget/dep_env`，没有
  `LogicSignature`；SMT 裸信分支属信任面问题，另行登记，不计入本 audit 的类型泄漏计数。

## 3. 分类规则

本 audit 使用**泄漏类型**而不是语义修正 A–F 分类；行为修正仍需按 03 的分流判据落 D/E/F：

| 类别 | 含义                     | 处理                                            |
| ---- | ------------------------ | ----------------------------------------------- |
| L1   | 编译期类型进入运行期边界 | 拒绝或显式擦除；红态用例先红后绿                |
| L2   | 未知类型被当作兼容类型   | 校验器区分 unknown 与 unify；补诊断             |
| L3   | 类型信息在擦除后仍被消费 | 文档化边界；禁止在运行期查询 refinement/witness |
| L4   | 规范特性没有实现/验收    | P0-05 矩阵登记；收编或延期                      |
| L5   | 表示漂移（两套类型表）   | 统一到 canonical 表示；P0-06 清单               |

## 4. 红态用例

1. **L2 未知 vs 宽度**：函数返回值 `TypeRef("?")`，调用方按 `Int(64)` 使用；`verify`
   当前按“信息不足”放行。预期：IR 入口拒绝或显式 `Unproven`。
2. **L1 未收敛 `TypeVar` 进 IR**：泛型函数特化前漏替换；`verify`
   放行。预期：IR 类型表只接受已替换类型。
3. **L1 `MetaType` / `DepFn` 落字节码**：`to_type_id`
   有 tag，但运行期没有对应值表示。预期：字节码写出时拒绝，或类型表只存运行期子集。
4. **L3 refinement 查询**：对 `Refined` 值执行运行期类型查询/打印；当前只看到
   `base`。预期：文档声明不允许依赖 refinement，诊断给能力边界。
5. **L3 witness 读取**：值级 `b.w` 必须保持 E1114；现有测试已锚定，作为回归用例。
6. **L4 GAT/条件/类型族**：规范示例在 `check` 下的行为；P0-05 矩阵逐项给出“已实现/部分/仅规范”。

## 5. 关闭判据

- L1/L2 每类至少一个红态用例先红后绿；
- 字节码类型表与 IR 类型表有同一“运行期可表示类型”子集；
- L3 边界写进类型系统文档，不在运行期查询 refinement/witness；
- L4 每项在 P0-05 矩阵有状态与目标阶段，不出现 spec-only 悬空；
- L5 的 canonical 项在 P0-06 清单有 canonical/legacy/delete 决策。

## 6. 与 P0-05/P0-06 的接口

- P0-05 直接消费本表的 T3/T6/T7 和 L4；
- P0-06 消费 T1–T3 的表示漂移与 L5；
- 本 audit 不修代码；修正按 P0/P1 的实现批次落，行为变更按 03 的 A–F 分流登记。

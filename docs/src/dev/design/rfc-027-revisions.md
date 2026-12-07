---
title: 'RFC-027 修订清单（P0-03）'
description: 'RFC-027 的 Γ、内核、SMT 与证明函数逐条修订、兼容性与验收映射'
---

# RFC-027 修订清单（P0-03）

> **对象**：[RFC-027: 编译期谓词与统一静态验证](../../rfc/accepted/027-compile-time-evaluation-types.md)（已接受，实现进行中）。
>
> **性质**：P0-03 交付物；逐条修订清单。用户已批准 B，RFC-027 正文已按本清单落地；清单保留为验收依据。SPEC 随后同步。
>
> **依赖**：[RFC-011c 草案](../../rfc/draft/011c-dependently-typed-core.md)
> §5.8、[RFC-027b 草案](../../rfc/draft/027b-relation-specs.md) §8.5、[设计纲要](./verification.md)
> §9.2 与 D1–D12。
>
> **原则**：修改为主、新增为辅；每条给现状、修订、依据、兼容与验收；新语义对象由 011c/027b 承载，027 保留内核/证书/生产者的契约。

## 1. 范围与不变量

本清单覆盖四组修订：

| 组       | 内容                                                | 依据                     |
| -------- | --------------------------------------------------- | ------------------------ |
| Γ        | 内核入口的上下文、路径条件、假设                    | D1；011c §5.8；027b §8.5 |
| 内核     | 证明项/证书、判等、space、擦除                      | 011c §5.1–§5.11          |
| SMT      | 不可信 producer、proof-producing 适配器、降级、预算 | 027 §8；D7/D11           |
| 证明函数 | `ExplicitProof` 到 core proof term、Bool 迁移、信任 | D4；027 §4.3             |

修订保持以下不变量：

1. 内核是 `Proved` 的唯一出口；producer 在 TCB 外；
2. `unsat` 不构成 `Proved`；`sat` 模型经内核确认才构成 `Disproved`；
3. 规格表面保持三条规则；关键字集合保持不变；
4. RFC-027 的已接受契约保留；修订按 RFC 流程登记，正文在批准后就地改写；
5. 旧 accepted 程序的行为保持不变；D 类变更逐条登记并同提交再生基线。

## 2. 修订总表

| ID   | 条款                                     | 现状                                      | 修订                                                               | 决策/类别   | 验收                                   |
| ---- | ---------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------ | ----------- | -------------------------------------- |
| R-01 | §4 `Kernel::check` 输入                  | 三参数：signature/certificate/proposition | 四参数：`(Γ, proof, proposition, signature)`；`Γ` 为真实类型上下文 | D1；D 类    | 伪假设被拒；缺 Γ 的调用点编译失败      |
| R-02 | §4.2 `ProofStep.context`                 | 证书自带 Γ，未与真实 Γ 对账               | 删除该字段；假设只来自 `Γ`；`Assumption` 为变量引用                | D1；D 类    | 证书伪造 `[P]` 不能证出 `P`            |
| R-03 | §4.2 `EvidenceRef::ExplicitProof`        | 存 `AstNodeId`                            | 存 core proof term；内核直接检查                                   | D4；D 类    | 证明函数按类型检查；Bool 执行显式登记  |
| R-04 | §4.1 `CheckVerdict` / 实现 `ProofResult` | 三值与 `Result<(), ProofFailure>` 并存    | 统一成功载荷：`CheckVerdict<C>`；失败侧统一 `ProofFailure`         | B/D；实现   | 同一义务只走一条判定路径               |
| R-05 | §4.1 `SortSpace`                         | 二值 `Proof/Data`，per-family             | 三值 `Data/Proof/TypeLevel` + space 模板；未解出报错               | D；D 类     | `And`/`ExistsI`/`Acc` 判定与 011c 一致 |
| R-06 | §4 `Certificate` 与 proof term           | 证书步骤为主                              | 内部证明用 proof term；`Certificate` 保留给外部 lemma/公理库       | D；D 类     | 两种形态同一内核；无第二检查器         |
| R-07 | §4.3 证明函数                            | `ExplicitProof` + Bool 执行               | 返回命题的 core proof term；Bool 仅迁移期兼容并登记信任            | D4；D 类    | 新代码强制 proof term；迁移清单可核    |
| R-08 | §8.1 禁止 `Unsat ⇒ Proved`               | 已写                                      | 保留；验收见 §8.7                                                  | 保留        | 伪造 unsat 不通过                      |
| R-09 | §8.1 `sat` 模型                          | 直接构造 `Disproved`                      | 模型转内核可判反例/证书；未确认则 `Unproven`                       | D；D 类     | 伪模型不假拒绝                         |
| R-10 | §8.3 proof-producing 适配器              | 设计                                      | 阶段 2 实现；`linarith` 等规则登记进签名                           | D7/D11      | 适配器产出的步骤逐步过内核             |
| R-11 | §8.3 阶段 1 降级                         | 允许保守降级                              | `unsat` 只作 `ProducerHint`；缺证书一律 `Unproven`                 | D7；需裁决  | 阶段 1 无裸信 SMT                      |
| R-12 | §8.4 预算/重放                           | producer 预算                             | 内核重放步数硬上限独立于 producer 预算                             | B；实现     | 超预算报 `Unproven`，内核不超时        |
| R-13 | §8.6 wasm 差异                           | 按判定精度解释                            | 按 producer 可得性解释；签名与内核一致                             | 文档        | native/wasm 同签名同结论               |
| R-14 | SMT 裸信分支                             | `predicate.rs` 裸信 SMT                   | 改为候选证书 + `Kernel::check`；`Sat` 经内核确认                   | B（修复）   | 红态用例先红后绿；§8.7 验收            |
| R-15 | §12 Γ/等式桥                             | 路径条件 + q=0 证据                       | Γ 物化为 proof 变量；q 修订按 011c §5.6；`n: N` 钉住保留           | D1/D4；D 类 | Γ 假设可核；旧 accepted 程序零漂移     |
| R-16 | §11 dispatch                             | CompileTime/Runtime                       | 保留两模式；证明项/运行期 check 分工写清                           | B/D         | 运行期 check 不当证明                  |
| R-17 | §13 擦除                                 | 证书/q=0/witness 三类                     | 扩到类型/索引/Proof/TypeLevel；与 011c §5.7 对齐                   | B/D         | 证明字段不占槽；TypeLevel 擦除         |
| R-18 | §14 Σ/space                              | per-family `SortDecl.space`               | space 模板；proof/data 字段；`ExistsI` 等 011c 形态                | D；D 类     | 依赖记录字段分类与 011c 一致           |
| R-19 | §4.1 签名哈希/库                         | 覆盖 sorts/rules/axioms/libraries         | 保留；把 proof term 模式纳入同一哈希域                             | B           | 改库/改规则即换签名                    |
| R-20 | §8.3 SMT 证明格式                        | SMT-LIB 输入                              | 登记规则 + 适配器；未登记理论 `unsat` 不进 `Proved`                | 需裁决（Q） | 未登记理论用例 Unproven                |
| R-21 | RFC 流程/兼容                            | 027 已接受                                | 用户批准 B；正文已落地；SPEC 随后同步                              | 流程        | 正文改动有裁决记录                     |
| R-22 | 验收/测试                                | 分散                                      | 对抗/变异/回归/基线四组；D 类同提交再生                            | B           | 无假接受；门禁全绿                     |

## 3. Γ 与内核

### R-01 内核入口

**现状**：§4 的入口为
`Kernel::check(signature, certificate, proposition) -> CheckVerdict<Certificate>`。证书自带
`ProofStep.context`，内核按证书的步骤重放。

**修订**：入口统一为：

```text
Kernel::check(Γ, proof, proposition, signature) -> CheckVerdict<Checked>
```

- `Γ` 是真实类型上下文：变量绑定 + Proof 类型假设；路径条件由 elaboration 物化为 Γ 的变量；
- `proof` 接受 core proof term 与 `Certificate` 两种形态；`Certificate`
  是外部 lemma/公理库的步骤编码；
- `proposition` 是 proof 的类型；`signature` 提供 sorts/rules/axioms/libraries/hash；
- 参数顺序以本清单为准；011c §5.8、027b §8.5、设计纲要 §4.9 同步；
- `check` 保持纯函数、确定性、无搜索；fuel/步数耗尽返回失败。

**依据**：设计纲要 D1；011c §5.8；027b §8.5；当前 §4.2 的 `context` 未与真实 Γ 对账。

**验收**：

1. 证书自带 `[P]` 不能证出 `P`（`Assumption` 不在 Γ 中即拒）；
2. 同一证明在 Γ 增删假设后结论改变；
3. 缺 Γ 的内核调用不编译；
4. 跨签名搬运被拒（哈希不符）。

### R-02 删除 `ProofStep.context`

**现状**：§4.2 `ProofStep` 带 `context: Γ`，证书可自带假设；内核按证书重放，未与真实 Γ 对账。

**修订**：

- 删除 `ProofStep.context`；
- `premises` 里的 `GammaId` 改为 Γ 变量引用；
- `Assumption` 规则改为「引用 Γ 中的变量」，不再从证书取假设；
- 证书只需 steps + 结论 + signature_hash；上下文由入口 Γ 提供。

**依据**：D1；§4.2；011c §5.1 的「Γ 只有一种变量绑定」。

**验收**：伪造 `context`、伪造 `GammaId`、删除真实假设、替换 Γ 四种用例都拒绝。

### R-03 `ExplicitProof` 到 proof term

**现状**：§4.2
`EvidenceRef = ExplicitProof(AstNodeId)`；§4.3 证明函数是「一类证明项」，但表示停在 AST 节点 id。

**修订**：

- `ExplicitProof` 携带 core proof term（011c 的 `Term`），`AstNodeId` 只保留用于诊断/源码定位；
- 证明函数由 elaboration 转成 core term；内核按 011c 的规则检查；
- `Bool` 执行形态保留为迁移期兼容：在签名登记信任假设与迁移清单；新代码要求返回命题的 proof term；
- proof term 与 `Certificate` 使用同一入口、同一内核。

**依据**：D4；011c §5.8；027 §4.3。

**验收**：证明函数类型错误被拒；Bool 执行未登记即拒绝；迁移清单可核。

### R-04 统一 `CheckVerdict` 与 `ProofResult`

**现状**：§4.1 定义三值 `CheckVerdict<C>`；实现侧
`ProofResult = Result<(), ProofFailure>`（`verdict.rs`）；两者并存。

**修订**：

- 公共类型保留 `CheckVerdict<C>`；
- 成功载荷为 `Checked`（内核验证过的 proof/certificate）；失败侧统一
  `ProofFailure`（Disproved/Unproven 等）；
- 实现 `ProofResult` 作为 `Result<C, ProofFailure>` 的别名/适配，不再保留第二套判定语义；
- 诊断层只认一种失败代数。

**依据**：设计纲要 §9.2；当前 `verdict.rs`。

**验收**：同一义务只走一条路径；三值诊断可区分；旧调用点迁移后行为不变。

### R-05 `SortSpace` 扩为三值 + 模板

**现状**：§4.1 `SortSpace = Proof/Data`；`SortDecl.space` 按家族登记。

**修订**：

- 读数扩为 `Data/Proof/TypeLevel`（011c §5.1）；
- `SortDecl.space` 由 per-family 常量扩为
  **space 模板**：常量（`Vec`=Data、`Eq`=Proof）与参数化（`And`/`Or` 的实参 join）；
- 记录/Π 的 space 按字段/返回类型计算；归纳族按模板实例化；
- `space` 未解出 = 报错；`Unknown` 占位只存在 elaboration 期；
- `And(P,Q)`（P/Q 为 Proof）、`ExistsI`、`Acc` 按 011c §5.7 的单例消去判据处理。

**依据**：011c §5.1/§5.4/§5.7；当前实现 `SortSpace` 二值（`dependent_types.rs`）。

**验收**：`And`/`Or`/`ExistsI`/`Acc` 的 space 判定与 011c 用例一致；未知 space 拒绝。

### R-06 `Certificate` 与 proof term 双形态

**现状**：§4 以 `Certificate` 步骤为主；§4.1 的 `LibraryRef` 支持 axiom/proof 库。

**修订**：

- 内部证明用 core proof term；`Certificate`
  保留给外部 lemma/公理库（SMT 适配器、tactic 产出的 lemma）；
- 外部 lemma 是 `lemma(id)` 常量；命题在 signature；证据为 core term 或证书；
- 证书按登记规则重放；内核检查两者，不另造第二检查器；
- 证书的 `signature_hash`/`proposition`/`steps` 保留；上下文来自入口 Γ。

**依据**：011c §5.8；027 §4.2；027b §8.5。

**验收**：内部证明、外部 lemma、SMT lemma 三种形态都过同一内核；未登记公理被拒。

### R-07 证明函数

**现状**：§4.3 证明函数是显式证据；实现中 Bool 证明函数经解释器执行。

**修订**：

- 证明函数返回命题类型；elaboration 产出 core proof term；
- Bool 执行保留为迁移期兼容：登记信任假设、迁移清单、到期删除；
- 新代码（P2 起）要求 proof term；
- 证明函数的诊断给命题、缺口、补证据提示。

**依据**：D4；011c §5.8；027 §4.3。

**验收**：新 proof term 用例；Bool 迁移用例；未登记 Bool 用例拒绝。

### R-15 Γ、等式桥与 q

**现状**：§12 的 Γ 是流敏感假设集；§12 的等式桥把 Γ 常量等式作为 q=0 槽证据。

**修订**：

- Γ 在 elaboration 时物化为内核 Γ 的 Proof 变量；内核只认变量引用；
- q=0 的强度声明与调用点四源证据按 011c
  §5.6 修订：q 改为擦除/所有权读数；普通绑定的调用点证据义务退休；`n: N` 的单值/钉住规则保留；
- 路径条件 join/析取保留；assumption kill 规则保留；
- 旧 accepted 程序行为保持；D 类变更同提交再生基线。

**依据**：D1/D4；011c §5.6；027 §12。

**验收**：Γ 假设可核；q 视图/计数用例；旧程序零漂移。

## 4. SMT 与 producer

### R-08 禁止 `Unsat ⇒ Proved`

**现状**：§8.1 已写「禁止 `Unsat ⇒ Proved`」；实现按 §8.3 的适配器推进。

**修订**：保留条款；验收见 §8.7。

**依据**：§8.1；D11；当前 `predicate.rs` 的 `SMTResult::Unsat => Ok(())`。

**验收**：伪造 `unsat` 的 producer 不能使义务通过；内核重放 `steps`。

### R-09 `sat` 模型

**现状**：§8.1 规定 `sat` 只是候选反例；§8.3 要求它转成内核可判的证伪证书。

**修订**：

- `sat` 模型转成内核可判的反例/证伪证书；
- 未经内核确认的模型返回 `Unproven`，并提示补反例；
- 翻译失真（issue #561）用例进对抗清单。

**依据**：§8.1；D11。

**验收**：伪模型不假拒绝；真反例经内核确认；未确认模型报告 Unproven。

### R-10 proof-producing 适配器

**现状**：§8.3 设计适配器；phase 1 保守降级。

**修订**：

- 阶段 2 实现适配器：SMT 的 `unsat` 展开为登记规则的 `ProofStep` 序列；
- `linarith` 等规则进 `libraries` 的 axiom library manifest；
- 适配器属 TCB 外 producer；步骤逐步重放；
- 未登记理论的 `unsat` 不进 `Proved`。

**依据**：§8.3；D7/D11。

**验收**：线性算术用例经适配器过内核；未登记理论用例 Unproven；适配器错误被拒。

### R-11 阶段 1 保守降级

**现状**：§8.3 允许保守降级；design D7 推荐先测量再降级。

**修订**：

- 阶段 1 的 `unsat` 只作 `ProducerHint`；
- 算术片段走内核直判 + 已登记证明库；缺证书一律 `Unproven`；
- 降级范围、期限、用户可见诊断写清；D 类行为变更需裁决。

**依据**：D7；§8.3。

**验收**：阶段 1 无裸信 SMT；用户能看到降级诊断；阶段 2 切换有回归。

### R-12 预算/重放

**现状**：§8.4 有 producer 预算表；内核重放步数硬上限。

**修订**：

- producer 搜索预算与内核重放步数上限独立；
- 超预算返回 `Unproven`；诊断为能力边界/预算原因；
- 内核重放步数不随 producer 预算缩放。

**依据**：§8.4。

**验收**：超预算用例；内核步数上限用例；诊断一行摘要。

### R-13 wasm 差异

**现状**：§8.6 按 producer 可得性解释 wasm 差异。

**修订**：保留；同一签名下 native/wasm 内核行为一致；producer 少一条搜索路径只影响接受率。

**依据**：§8.6。

**验收**：同签名同结论；wasm 缺 Z3 时报 Unproven 并给原因。

### R-14 SMT 裸信分支

**现状**：`predicate.rs` 的 `try_implication`/`try_smt_solve` 裸信 `Unsat`；`ProofContext` 无
`LogicSignature`；无 `Certificate`。

**修订**：

- 引入 `LogicSignature`/`Certificate`/`ProofTerm` 表示；
- `ProofContext` 携带当前签名与 Γ；
- `try_implication`/`try_smt_solve` 改为产出候选证书；
- `Kernel::check` 成为 `Proved` 唯一出口；
- `Sat` 反例经内核确认；
- 按 §8.3 登记规则。

**依据**：§8.3/§8.7；issue #561；D11。

**验收**：红态用例先红后绿；旧合法程序不回归；D 类同提交登记。

**状态**：RFC 契约已按 P0-03 落地；`predicate.rs` 代码修复待 P4，验收见 §8.7。

### R-19 签名哈希与库

**现状**：`signature.hash` 覆盖 sorts/rules/axioms/libraries；证书携带 `signature_hash`。

**修订**：

- 保留哈希域；proof term 模式纳入同一签名域；
- 改任一库/manifest 即换签名；缓存/证书按哈希失效；
- 内置库与用户库同列，无隐藏信任根。

**依据**：§4.1。

**验收**：改库即失效；跨签名复用被拒；哈希不符即 Unproven。

### R-20 SMT 证明格式

**现状**：SMT-LIB 是 producer 输入；适配器格式未定。

**修订**：登记规则 + 适配器；具体格式（Alethe 或自有 step 格式）在实现轮裁决；内核只认登记规则。

**依据**：§8.3；D11。

**验收**：格式变更不改内核；未登记规则被拒。

## 5. 擦除、Σ、dispatch 与兼容

### R-16 dispatch

**现状**：§11 的 CompileTime/Runtime 两模式；运行期 check 与证明项分工。

**修订**：

- CompileTime：producer 交候选证书 → 内核检查；
- Runtime：插入值层 check，并向 Γ 注入精化事实；
- 运行期 check 属运行期行为，不进入证书；证明项擦除；
- 两模式共享同一 Γ/命题语义。

**依据**：§11；011c §5.7。

**验收**：运行期 check 不冒充证明；CompileTime 缺证书报 Unproven；Γ 注入可核。

### R-17 擦除

**现状**：§13 三类擦除：证书/q=0/Σ witness；Runtime check 保留。

**修订**：

- 证明项/证书编译期留存、运行期擦除；
- q=0 与 Σ witness 擦除；
- 扩到 011c 的 TypeLevel/Proof 消去限制；
- 证明字段不占槽；源级构造实参只含数据字段；
- 运行期 check 保留，不进入证书。

**依据**：§13；011c §5.7。

**验收**：证明字段不占槽；TypeLevel 擦除；运行期 check 用例。

### R-18 Σ 与 space

**现状**：§14 以 per-family `SortDecl.space` 判定 evidence/数据字段。

**修订**：

- space 模板（§4.1）作为唯一判据；记录/Π 结构计算，归纳族模板实例化；
- `ExistsI`/`And`/`Acc` 按 011c §5.7 的单例消去判据；
- proof/data 字段分类、构造器 data-only、witness 擦除保持；
- 跨模块证据槽与签名哈希对齐。

**依据**：§14；011c §5.1/§5.7。

**验收**：`Box`/`Buf` 用例；`ExistsI` 大消去用例；space 未知拒绝。

### R-21 流程与兼容

**现状**：RFC-027 已接受；实现进行中。

**修订**：

- 用户批准 B；RFC-027 正文已按本清单就地改写；
- SPEC 在 RFC 修订接受后同步；RFC 保持 SPEC 上游；
- D 类变更逐条登记，旧 accepted 程序行为保持，基线同提交再生；
- 011c/027b 草案与 027 修订同批评审；新语义对象由子 RFC 承载；
- 关键字集合保持；三规则保持。

**依据**：设计纲要 §9.1；RFC-039；D12。

**验收**：正文/SPEC 改动有裁决记录；旧程序零漂移；子 RFC 链接一致。

### R-22 测试与验收

**现状**：027 的测试分散在 proof/verdict/checker；无统一对抗清单。

**修订**：

- 对抗测试：伪造 `context`、伪造 `GammaId`、伪造
  `unsat`、伪模型、space 未知、未登记公理、跨签名复用；
- 变异测试：删一条检查必须让对应用例变红；
- 回归：旧 accepted 程序 + 语料差分；
- D 类：基线同提交再生，人工 review；
- 诊断：Unproven 三要素；Disproved 反例可核。

**依据**：设计纲要 §11.1；RFC-036。

**验收**：0 假接受；红态常驻用例；门禁全绿。

## 6. 实施映射

| 步骤 | 内容                     | 文件/接口                       | 验收           |
| ---- | ------------------------ | ------------------------------- | -------------- |
| S1   | 入口四参数 + Γ           | kernel 入口、`ProofContext`     | R-01/R-02 用例 |
| S2   | proof term + Certificate | `Kernel::check`、证书类型       | R-03/R-06 用例 |
| S3   | CheckVerdict 统一        | `verdict.rs`、诊断              | R-04 用例      |
| S4   | space 三值/模板          | `dependent_types.rs`、signature | R-05/R-18 用例 |
| S5   | proof 函数               | elaboration、证明执行器         | R-07 用例      |
| S6   | SMT 适配器/降级          | `predicate.rs`、`libraries`     | R-08–R-14 用例 |
| S7   | 擦除/Σ/Γ                 | §13/§14/§12 实现                | R-15–R-18 用例 |
| S8   | 文档/SPEC                | RFC 正文、SPEC                  | R-21 记录      |

实施顺序按 S1→S8；S6 的适配器依赖 S2/S3；S4 依赖 011c 的 space 规则；S7 依赖 011c 的擦除规则。

## 7. 决策与开放问题

**已批准**：用户选择 B，R-01–R-22 全批；Q1–Q8 按 B 落地，Q5（格式）与 Q8（兼容层期限）在实现轮定。

| #   | 问题           | 选项                   | 建议                                        | 状态        |
| --- | -------------- | ---------------------- | ------------------------------------------- | ----------- |
| Q1  | 入口参数顺序   | 四参数/兼容旧三参数    | 四参数 `(Γ, proof, proposition, signature)` | 已批准（B） |
| Q2  | 证明函数形态   | Bool/ proof term       | 新代码 proof term；Bool 迁移登记            | 已批准（B） |
| Q3  | SMT 降级时机   | 立即/测量后            | 先测量，再降级                              | 已批准（B） |
| Q4  | SMT 策略       | 小内核+证书/验证求解器 | 小内核+证书默认                             | 已批准（B） |
| Q5  | SMT 证明格式   | Alethe/自有 step       | 实现轮定；内核只认登记规则                  | 实现轮定    |
| Q6  | 证书缓存       | 阶段 1 树内/跨阶段     | 阶段 1 树内；阶段 4 缓存                    | 否（工程）  |
| Q7  | 与 027b 的边界 | 027 修订/子 RFC        | 语义对象进 027b；内核/证书进 027            | 已批准（B） |
| Q8  | 旧三参数调用点 | 立即删/兼容层          | 兼容层一个版本；之后删                      | 实现轮定    |

**建议落地顺序**：S1/S2 先打通「真 Γ + proof
term + 内核唯一出口」；S6 在 S2 后接适配器；S4/S7 与 011c 同步；S8 的 RFC 正文已改，SPEC 随后同步。

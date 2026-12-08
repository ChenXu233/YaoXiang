---
title: 'P0-09 P0 收口'
description: 'P0 产出物、提交、门禁与待裁决项汇总'
---

# P0-09 P0 收口

> **范围**：P0-00 至 P0-08 的产出物核对、门禁记录与待裁决项汇总。P0-09 是收口任务，不新增设计语义。
>
> **当前 HEAD**：`bde7caa60`（P0-07/08 提交之后）。

## 1. 任务核对

| 任务  | 产出                                                                      | 状态         |
| ----- | ------------------------------------------------------------------------- | ------------ |
| P0-00 | 设计纲要、三条规则、WBS                                                   | 已提交       |
| P0-01 | [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md)                | 草案         |
| P0-02 | [RFC-027c](../../rfc/draft/027c-relation-specs.md)                        | 草案         |
| P0-03 | [RFC-027 修订清单](./rfc-027-revisions.md)                                | 已批准并落地 |
| P0-04 | [type-leak audit](./type-leak-audit.md)                                   | 静态审计     |
| P0-05 | [规格-实现矩阵](./spec-implementation-matrix.md)                          | 22 项        |
| P0-06 | [canonical/legacy 清单](./canonical-legacy-list.md)                       | 20 项        |
| P0-07 | [D1–D8 数据](./d1-d8-measurements.md)                                     | 静态证据     |
| P0-08 | [P0 验收语料](./p0-acceptance.md) + `tests/baselines/p0-acceptance.jsonl` | 13 条子集    |
| P0-09 | 本收口                                                                    | 完成         |

## 2. 提交

```text
0c8011d3a docs(rfc): 完成 RFC-027 修订与 011c/027b 草案
3dbfccd85 docs(rfc): 清理实现历史注记与设计表日期列
9676bd31b docs(design): 完成 P0-04 至 P0-06 审计与矩阵
bde7caa60 docs(design): 完成 P0-07 与 P0-08 数据与验收基线
```

## 3. 门禁

- prettier、markdownlint、check-docs-refs、check-docs-orphan、check_tracking（55 RFC / 0
  error）、docs:build 通过；
- P0 基线子集 13 行，JSONL 可解析；
- 本轮没有改生产代码，没有新增运行时探针；P0-04/P0-07 的 D7 真实红态数据仍待实现批次；D2 已移出 P0 核心，归 P1 数值库策略。

## 4. 待裁决

- **D2 数值宽度**：归 P1 类型精度/数值库；核心只给 `Int(w)`/`Float(w)`
  构造子，宽化/溢出由库公理提供。
- **D3 路径合流**：析取 join 默认 + path split 兜底。
- **D6 顶层规格形态**：先两端等式，或两端等式 + 后置精化并行。
- **D7 SMT 降级**：立即降级，或等 proof-producing 适配器；推荐先测量。
- **C16** `ref` 与 `&` 的语义边界待核（P0-06）。
- **space 三值迁移**与 GAT/条件类型/类型族去向（P0-04 T6/T7、P0-05 仅规范项）。

## 5. 结论

P0 的契约、审计、矩阵、清单、数据记录与验收子集已齐备；实现类修正留给 P0.5/P0.6 及后续批次。P0 收口不声称 D3/D6/D7 已裁决，也不声称 P0-04 的运行时红态已完成；D2 已移出 P0 核心，归 P1 数值库策略。

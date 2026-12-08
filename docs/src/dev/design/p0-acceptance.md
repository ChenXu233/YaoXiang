---
title: 'P0 验收语料与基线快照'
description: 'P0 验收选用的现有语料、基线子集与复核命令'
---

# P0 验收语料与基线快照

> **快照**：`9676bd31b` 的 `tests/baselines/corpus-parity.jsonl`。
>
> **定位**：P0 验收语料从现有三层语料中选取，**不新增测试语义**；覆盖 Π/Σ/refinement/evidence/termination 的正负形态。完整基线仍是
> `corpus-parity.jsonl`；本文件给出 P0 子集，便于 P0 收口复核。

## 1. 语料清单

| #   | 文件                                                                                     | 期望       | 覆盖                      |
| --- | ---------------------------------------------------------------------------------------- | ---------- | ------------------------- |
| 1   | `tests/yaoxiang/02-type-system/refinement/call_arg_evidence.yx`                          | 行为测试   | 调用点证据                |
| 2   | `tests/yaoxiang/02-type-system/refinement/return_refinement.yx`                          | 行为测试   | 返回位精化                |
| 3   | `tests/yaoxiang/02-type-system/refinement/type_level_evidence_path.yx`                   | 行为测试   | 类型级 evidence           |
| 4   | `tests/yaoxiang/02-type-system/generics/const_arg_evidence_forms.yx`                     | 行为测试   | 编译期值参数证据          |
| 5   | `tests/yaoxiang/02-type-system/termination/explicit_termination_measure_loop.yx`         | 行为测试   | 显式测度循环              |
| 6   | `tests/yaoxiang/06-compile-errors/refinement/call_arg_no_evidence_err.yx`                | 编译错误   | 缺调用点证据              |
| 7   | `tests/yaoxiang/06-compile-errors/refinement/witness_field_read_err.yx`                  | 编译错误   | witness 值级读取（E1114） |
| 8   | `tests/yaoxiang/06-compile-errors/refinement/return_refinement_multi_arg_literal_err.yx` | 编译错误   | 返回位多参数谓词          |
| 9   | `tests/yaoxiang/06-compile-errors/generics/const_arg_missing_evidence_err.yx`            | 编译错误   | 编译期值参数缺证据        |
| 10  | `tests/yaoxiang-multifile/record-evidence-import/main.yx`                                | 多文件行为 | Σ 跨模块证据              |
| 11  | `tests/yaoxiang-multifile/record-evidence-import-violation/main.yx`                      | 多文件错误 | 证据跨模块违规            |
| 12  | `tests/yaoxiang-multifile/record-evidence-witness-premise/main.yx`                       | 多文件行为 | witness 作前提            |
| 13  | `tests/yaoxiang-multifile/record-evidence-source-drift/main.yx`                          | 多文件错误 | 证据来源漂移              |

## 2. 基线子集

`tests/baselines/p0-acceptance.jsonl` 是从 `tests/baselines/corpus-parity.jsonl`
按上述 13 个文件过滤出的**只读快照**，共 13 行；记录格式与完整基线一致（expectation / file / check /
run）。完整基线仍以 `corpus-parity.jsonl` 为准。

## 3. 复核命令

```bash
# 只核对 P0 子集；完整基线另跑 check-corpus-parity.py
python scripts/ci/check-corpus-parity.py \
  tests/baselines/p0-acceptance.jsonl \
  target/corpus-current.jsonl
```

完整语料的行为探针命令见 `examples/corpus_probe.rs` 文件头；本子集不替代完整基线门禁。

## 4. 边界

- 本清单是**验收选择**，不是新增语料；不改变任何测试的 expectation。
- P0-04 的“未知类型/TypeVar/MetaType”红态用例目前没有稳定源码表层，未塞进本子集；它们留在 P0-04 红态清单，等实现边界明确后补。
- 基线子集与完整基线的文件时间/记录顺序保持同源；若完整基线再生，子集必须同步重过滤并人工 review。

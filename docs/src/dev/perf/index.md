---
title: '性能趋势'
description: 'nightly 基准的跨夜趋势：编译器微基准与多语言横比'
aside: false
pageClass: perf-page
---

# 性能趋势

本页展示 nightly 基准在 `dev` 分支上的跨夜趋势。数据来自 `benches/history/*.jsonl`：每次
nightly 运行向每个序列追加一条读数，页面打开时读取
`scripts/ci/bench-history.py --render-chart` 派生的 `docs/src/public/perf/history.json`。

纵轴取中位数。墙钟样本右偏，一次调度抖动就能拉高均值；中位数抗离群。趋势线只用于同一套
CI 环境内的回归判断，跨 runner 的绝对读数不可比。折线默认显示 7 次滑动平均，抑制 nightly
runner 抖动；悬停提示保留每次运行的原始读数。

<PerformanceTrends />

## 数据口径

- **编译器微基准**：Criterion 测 Yaoxiang 自身，覆盖启动、解释执行、前端编译与 formatter；
  序列为 `criterion/<bench>`。
- **多语言横比**：shootout 用同一程序比较多种语言实现，输入规模固定；序列为
  `shootout/<bench>/<lang>/<input>`。

- 每个 nightly 每条序列一个点；失败的测点不画线，原始记录仍保留为 `kind: failure`。
- `history.json` 为控制体积，每个序列只保留最近 720 个点；原始 JSONL 不截断。
- 发版标记来自 `benches/history/releases.jsonl`；没有标记时开关不显示。

本页是维护者视图，不是对外性能承诺。对外结论应引用具体运行、提交与机器环境。

## 重建派生数据

```bash
python scripts/ci/bench-history.py --render-chart \
  --history-dir benches/history \
  --out docs/src/public/perf/history.json
```

页面组件在 `docs/src/.vitepress/theme/components/PerformanceTrends.vue`，只读取派生文件，
不直接解析 JSONL。

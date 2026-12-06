---
title: 'Performance Trends'
description:
  'Overnight trends for nightly benchmarks: compiler microbenchmarks and cross-language comparisons'
aside: false
pageClass: perf-page
---

# Performance Trends

This page presents overnight trends for nightly benchmarks on the `dev` branch. The data comes from
`benches/history/*.jsonl`: each nightly run appends one reading to each series, and when the page is
opened, it reads `docs/src/public/perf/history.json`, which is derived by
`scripts/ci/bench-history.py --render-chart`.

The vertical axis uses the median. Wall-clock samples are right-skewed, and a single scheduling
hiccup can inflate the mean; the median is robust to outliers. The trend line is used only to assess
regressions within the same CI environment; absolute readings from different runners are not
comparable. By default, the line shows a 7-run moving average to dampen nightly runner jitter; hover
tooltips retain the original reading from each run.

<PerformanceTrends />

## Data Methodology

- **Compiler microbenchmarks**: Criterion measures Yaoxiang itself, covering startup, interpreted
  execution, front-end compilation, and the formatter; the series is `criterion/<bench>`.
- **Cross-language comparisons**: shootout compares implementations in multiple languages using the
  same program, with a fixed input size; the series is `shootout/<bench>/<lang>/<input>`.

- Each nightly run contributes one point per series; failed measurements are not plotted, but the
  original records are still retained as `kind: failure`.
- To control file size, `history.json` retains only the most recent 720 points for each series; the
  original JSONL is not truncated.
- Release markers come from `benches/history/releases.jsonl`; when there are no markers, the toggle
  is not displayed.

This page is intended for maintainers and is not an external performance guarantee. External
conclusions should cite the specific run, commit, and machine environment.

## Rebuild Derived Data

```bash
python scripts/ci/bench-history.py --render-chart \
  --history-dir benches/history \
  --out docs/src/public/perf/history.json
```

The page component is at `docs/src/.vitepress/theme/components/PerformanceTrends.vue`; it reads only
the derived file and does not directly parse JSONL.

---
title: 'Performance Trends'
description: 'Nightly benchmark trends for compiler microbenchmarks and the cross-language shootout'
aside: false
pageClass: perf-page
---

# Performance Trends

This page shows nightly benchmark trends on the `dev` branch. Data comes from
`benches/history/*.jsonl`: every nightly run appends one reading per series, and the page reads
`docs/src/public/perf/history.json` derived by `scripts/ci/bench-history.py --render-chart`.

The vertical axis is the median. Wall-clock samples are right-skewed and one scheduling hiccup
inflates the mean; the median resists outliers. Use the trend lines to spot regressions within the
same CI environment; absolute numbers from different runners are not comparable. The line uses a
7-run moving average by default to damp nightly runner noise; the hover tooltip keeps each run's raw
reading.

<PerformanceTrends />

## Data definitions

- **Compiler microbenchmarks**: Criterion measures YaoXiang itself: startup, interpretation,
  frontend compilation, and formatter; series `criterion/<bench>`.
- **Cross-language shootout**: the shootout runs the same program in several languages at a fixed
  input size; series `shootout/<bench>/<lang>/<input>`.

- Each nightly run contributes one point per series; failed measurements are not drawn, and the
  original record stays as `kind: failure`.
- To bound its size, `history.json` keeps the latest 720 points per series; the raw JSONL is not
  truncated.
- Release markers come from `benches/history/releases.jsonl`; the toggle is hidden when no marker
  exists.

This is a maintainer view, not a public performance promise. Public conclusions should cite a
specific run, commit, and machine environment.

## Rebuilding the derived data

```bash
python scripts/ci/bench-history.py --render-chart \
  --history-dir benches/history \
  --out docs/src/public/perf/history.json
```

The page component lives at `docs/src/.vitepress/theme/components/PerformanceTrends.vue`. It reads
only the derived file and never parses the JSONL history directly.

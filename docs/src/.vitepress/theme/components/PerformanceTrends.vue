<script setup>
/**
 * 性能趋势图：读取 docs/src/public/perf/history.json。
 * 数据由 scripts/ci/bench-history.py --render-chart 从 benches/history/*.jsonl 派生。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useData, withBase } from 'vitepress'

const { lang } = useData()
const isEn = computed(() => String(lang.value || '').toLowerCase().startsWith('en'))

const TEXT = {
  zh: {
    loading: '正在读取基准数据…',
    errorTitle: '基准数据读取失败',
    invalidData: 'history.json 结构不合法',
    retry: '重试',
    chartTitle: 'YaoXiang 性能趋势',
    chartDesc: '按 nightly 运行顺序绘制的各基准序列中位数折线图。',
    criterion: '编译器微基准',
    shootout: '多语言横比',
    criterionGroup: 'Criterion 微基准',
    search: '筛选序列…',
    selected: '已选',
    clear: '清空',
    all: '全选',
    normalized: '相对首个点',
    smooth: '7 次滑动平均',
    log: '对数纵轴',
    logDisabled: '相对变化可能为负，不能同时使用对数纵轴',
    releases: '发版标记',
    nightly: '次 nightly',
    series: '条序列',
    generated: '数据生成于',
    latest: '最近运行',
    run: '运行',
    commit: '提交',
    input: '输入',
    noSelection: '选择至少一条序列以显示趋势。',
    noMatches: '没有匹配的序列。',
    noData: 'history.json 为空：先跑一次 nightly 让历史入库。',
    logEmpty: '当前选择在对数纵轴下没有正数值。',
    unavailable: '—',
    noSignal: '精度以下',
    limit: '最多同时显示 8 条序列。',
    deltaTitle: '相对首点',
    pickerTitle: '序列',
    dataNote: '纵轴为中位数；悬停图表查看每次运行。',
  },
  en: {
    loading: 'Loading benchmark history…',
    errorTitle: 'Failed to load benchmark history',
    invalidData: 'history.json has an unexpected shape',
    retry: 'Retry',
    chartTitle: 'YaoXiang performance trends',
    chartDesc: 'Median benchmark time per nightly run.',
    criterion: 'Compiler microbenchmarks',
    shootout: 'Cross-language shootout',
    criterionGroup: 'Criterion microbenchmarks',
    search: 'Filter series…',
    selected: 'Selected',
    clear: 'Clear',
    all: 'All',
    normalized: 'Relative to first point',
    smooth: '7-run average',
    log: 'Logarithmic axis',
    logDisabled: 'Relative changes can be negative; the log axis is unavailable',
    releases: 'Release markers',
    nightly: 'nightly runs',
    series: 'series',
    generated: 'Data generated',
    latest: 'Latest run',
    input: 'input',
    noSelection: 'Select at least one series to show a trend.',
    noMatches: 'No matching series.',
    noData: 'history.json is empty: run nightly once to record history.',
    logEmpty: 'The current selection has no positive values on a log axis.',
    unavailable: '—',
    noSignal: 'below precision',
    limit: 'At most 8 series can be shown at once.',
    deltaTitle: 'vs first point',
    pickerTitle: 'Series',
    dataNote: 'The vertical axis is the median; hover the chart for per-run values.',
  },
}

const t = computed(() => (isEn.value ? TEXT.en : TEXT.zh))

const PALETTE = ['#2563eb', '#dc2626', '#16a34a', '#d97706', '#7c3aed', '#0891b2', '#db2777', '#65a30d']
const MAX_SELECTED = 8
const SUITES = ['criterion', 'shootout']
const DEFAULTS = {
  criterion: [
    'criterion/yaoxiang_fibonacci_iterative',
    'criterion/interp_fib_recursive_27',
    'criterion/yaoxiang_list_operations',
    'criterion/cli_cold_start_hello',
  ],
  shootout: [
    'shootout/fibonacci/yaoxiang/30',
    'shootout/fibonacci/rust/30',
    'shootout/fibonacci/cpp/30',
    'shootout/fibonacci/go/30',
    'shootout/fibonacci/python/30',
  ],
}

const data = ref(null)
const loading = ref(true)
const error = ref('')
const activeSuite = ref('criterion')
const query = ref('')
const normalized = ref(false)
const smooth = ref(true)
const showReleases = ref(true)
const notice = ref('')
const hoverRun = ref(null)
const chartWidth = ref(900)
const rootEl = ref(null)
const chartHost = ref(null)

const selected = reactive({ criterion: new Set(), shootout: new Set() })
const logScale = reactive({ criterion: false, shootout: true })

let observer = null
let noticeTimer = null

const runs = computed(() => (data.value && Array.isArray(data.value.runs) ? data.value.runs : []))
const series = computed(() => (data.value && Array.isArray(data.value.series) ? data.value.series : []))
const releases = computed(() => (data.value && Array.isArray(data.value.releases) ? data.value.releases : []))
const runIndex = computed(() => {
  const index = new Map()
  runs.value.forEach((run, i) => index.set(String(run.run), i))
  return index
})

function suiteOf(id) {
  return String(id).startsWith('shootout/') ? 'shootout' : 'criterion'
}

function seriesForSuite(suite) {
  return series.value.filter((item) => suiteOf(item.id) === suite)
}

const counts = computed(() => ({
  criterion: seriesForSuite('criterion').length,
  shootout: seriesForSuite('shootout').length,
}))

function isAllZero(item) {
  return Array.isArray(item.points) && item.points.length > 0 && item.points.every((point) => Number(point[1]) === 0)
}

const activeSelected = computed(() => seriesForSuite(activeSuite.value).filter((item) => selected[activeSuite.value].has(item.id)))

function hashId(id) {
  let hash = 0
  for (let i = 0; i < id.length; i += 1) hash = (hash * 31 + id.charCodeAt(i)) | 0
  return Math.abs(hash)
}

const colorMap = computed(() => {
  const map = new Map()
  const used = new Set()
  for (const item of activeSelected.value) {
    let index = hashId(item.id) % PALETTE.length
    let guard = 0
    while (used.has(index) && used.size < PALETTE.length && guard < PALETTE.length) {
      index = (index + 1) % PALETTE.length
      guard += 1
    }
    used.add(index)
    map.set(item.id, PALETTE[index])
  }
  return map
})

function colorOf(id) {
  return colorMap.value.get(id) || PALETTE[hashId(id) % PALETTE.length]
}

function seriesLabel(id) {
  const parts = String(id).split('/')
  if (parts[0] === 'shootout') return `${parts[1]} · ${parts[2]} · n=${parts[3]}`
  return parts.slice(1).join('/')
}

function pickerLabel(id) {
  const parts = String(id).split('/')
  if (parts[0] === 'shootout') return `${parts[2]} · n=${parts[3]}`
  return parts.slice(1).join('/')
}

function groupKey(id) {
  if (String(id).startsWith('shootout/')) return String(id).split('/')[1] || 'shootout'
  return 'criterion'
}

function groupLabel(key) {
  return key === 'criterion' ? t.value.criterionGroup : key
}

function formatValue(value) {
  if (value === null || value === undefined || !Number.isFinite(Number(value))) return t.value.unavailable
  const v = Number(value)
  const abs = Math.abs(v)
  if (abs >= 1000) return `${(v / 1000).toFixed(abs >= 10000 ? 1 : 2)} s`
  if (abs >= 1) return `${v.toFixed(abs >= 100 ? 0 : 2)} ms`
  if (abs >= 0.001) return `${(v * 1000).toFixed(abs >= 0.01 ? 1 : 0)} µs`
  if (abs >= 0.000001) return `${(v * 1e6).toFixed(0)} ns`
  return v === 0 ? '0 ms' : `${v.toExponential(1)} ms`
}

function formatTick(value) {
  if (normalized.value) return `${value > 0 ? '+' : ''}${Math.round(value)}%`
  return formatValue(value)
}

function formatDate(ts) {
  return String(ts || '').slice(5, 10) || '—'
}

function clamp(value, min, max) {
  return Math.max(min, Math.min(max, value))
}

function niceStep(raw) {
  if (!(raw > 0)) return 1
  const magnitude = 10 ** Math.floor(Math.log10(raw))
  const normalizedRaw = raw / magnitude
  const multiplier = normalizedRaw <= 1 ? 1 : normalizedRaw <= 2 ? 2 : normalizedRaw <= 5 ? 5 : 10
  return multiplier * magnitude
}

const chart = computed(() => {
  const width = Math.max(300, chartWidth.value)
  const height = width < 640 ? 300 : 420
  const left = width < 480 ? 50 : 64
  const right = 18
  const top = 26
  const bottom = 36
  const plotW = Math.max(10, width - left - right)
  const plotH = Math.max(10, height - top - bottom)
  const runCount = runs.value.length
  const x0 = 0
  const x1 = Math.max(1, runCount - 1)
  const px = (index) => left + ((index - x0) / (x1 - x0)) * plotW

  const useLog = !normalized.value && logScale[activeSuite.value]
  const base = { width, height, left, right, top, bottom, plotW, plotH, x0, x1 }

  if (!runCount || !series.value.length) {
    return { ...base, empty: true, reason: 'data', series: [], yTicks: [], xTicks: [], releases: [] }
  }
  if (!activeSelected.value.length) {
    return { ...base, empty: true, reason: 'selection', series: [], yTicks: [], xTicks: [], releases: [] }
  }

  const drawable = []
  for (const item of activeSelected.value) {
    const firstPoint = Array.isArray(item.points) ? item.points.find((point) => Number(point[1]) > 0) : null
    const firstRaw = firstPoint ? Number(firstPoint[1]) : null
    const rows = []
    for (const point of item.points || []) {
      const index = runIndex.value.get(String(point[0]))
      if (index === undefined) continue
      const raw = Number(point[1])
      if (!Number.isFinite(raw)) continue
      let value = raw
      if (normalized.value) {
        if (!(firstRaw > 0)) continue
        value = (raw / firstRaw - 1) * 100
      }
      if (useLog && !(value > 0)) continue
      rows.push({ i: index, raw, v: value, rawV: value })
    }
    if (rows.length) {
      rows.sort((a, b) => a.i - b.i)
      if (smooth.value && rows.length >= 3) {
        const values = rows.map((row) => row.v)
        const smoothed = values.map((_, index) => {
          const from = Math.max(0, index - 3)
          const to = Math.min(values.length, index + 4)
          const window = values.slice(from, to)
          return window.reduce((sum, value) => sum + value, 0) / window.length
        })
        rows.forEach((row, index) => {
          row.v = smoothed[index]
        })
      }
      drawable.push({ id: item.id, color: colorOf(item.id), firstRaw, rows })
    }
  }

  if (!drawable.length) {
    return { ...base, empty: true, reason: normalized.value ? 'selection' : 'data', series: [], yTicks: [], xTicks: [], releases: [] }
  }

  const domainValues = drawable.flatMap((item) => item.rows.map((row) => row.rawV))
  const positive = domainValues.filter((value) => value > 0)
  if (useLog && !positive.length) {
    return { ...base, empty: true, reason: 'log', series: [], yTicks: [], xTicks: [], releases: [] }
  }

  let yMin
  let yMax
  if (useLog) {
    yMin = Math.min(...positive)
    yMax = Math.max(...positive)
    if (yMin === yMax) {
      yMin /= 1.2
      yMax *= 1.2
    } else {
      const pad = (yMax / yMin) ** 0.05
      yMin /= pad
      yMax *= pad
    }
  } else if (normalized.value) {
    const magnitude = Math.max(...domainValues.map((value) => Math.abs(value)), 1)
    yMin = -magnitude * 1.08
    yMax = magnitude * 1.08
  } else {
    yMin = Math.min(...domainValues)
    yMax = Math.max(...domainValues)
    if (yMin === yMax) {
      const delta = Math.abs(yMax) * 0.1 || 1
      yMin -= delta
      yMax += delta
    } else {
      const pad = (yMax - yMin) * 0.08
      yMin -= pad
      yMax += pad
    }
  }
  if (!(yMax > yMin)) {
    yMax = yMin + 1
  }

  const logMin = Math.log(Math.max(yMin, Number.MIN_VALUE))
  const logMax = Math.log(Math.max(yMax, Number.MIN_VALUE))
  const ratio = (value) => {
    if (useLog) return (Math.log(value) - logMin) / (logMax - logMin)
    return (value - yMin) / (yMax - yMin)
  }
  const py = (value) => top + (1 - ratio(value)) * plotH

  const yTicks = []
  if (useLog) {
    for (let k = 0; k <= 4; k += 1) {
      const value = Math.exp(logMin + ((logMax - logMin) * k) / 4)
      yTicks.push({ v: value, y: py(value), label: formatTick(value) })
    }
  } else {
    const step = niceStep((yMax - yMin) / 4)
    const start = Math.ceil(yMin / step) * step
    for (let k = 0; k < 12; k += 1) {
      const value = start + k * step
      if (value > yMax + step * 1e-9) break
      if (value >= yMin - step * 1e-9) yTicks.push({ v: value, y: py(value), label: formatTick(value) })
    }
  }

  const chartSeries = drawable.map((item) => {
    let path = ''
    item.rows.forEach((row, index) => {
      path += `${index ? 'L' : 'M'}${px(row.i).toFixed(1)} ${py(row.v).toFixed(1)}`
    })
    const last = item.rows[item.rows.length - 1]
    return {
      ...item,
      path,
      rows: item.rows.map((row) => ({ ...row, x: px(row.i), y: py(row.v), rawY: py(row.rawV) })),
      lastX: px(last.i),
      lastRawY: py(last.rawV),
    }
  })

  const xTickCount = Math.max(2, Math.min(6, Math.floor(plotW / 130)))
  const xTicks = []
  for (let k = 0; k < xTickCount; k += 1) {
    const index = Math.round(((runCount - 1) * k) / (xTickCount - 1))
    if (xTicks.some((tick) => tick.i === index)) continue
    const run = runs.value[index]
    xTicks.push({ i: index, x: px(index), label: formatDate(run && run.ts) })
  }

  const releaseMarks = []
  if (showReleases.value && releases.value.length) {
    for (const release of releases.value) {
      if (!release || !release.ts) continue
      let index = runs.value.findIndex((run) => String((run && run.ts) || '') >= String(release.ts))
      if (index < 0) index = runCount - 1
      const x = px(index)
      if (x < left - 0.5 || x > left + plotW + 0.5) continue
      releaseMarks.push({ x, label: String(release.version || ''), y: top - 8 })
    }
  }

  return {
    ...base,
    empty: false,
    reason: '',
    series: chartSeries,
    yTicks,
    xTicks,
    releases: releaseMarks,
  }
})

const hover = computed(() => {
  const result = chart.value
  if (!result || result.empty || hoverRun.value === null) return null
  const index = hoverRun.value
  if (index < result.x0 || index > result.x1 || index >= runs.value.length) return null
  const run = runs.value[index] || {}
  const x = result.left + ((index - result.x0) / Math.max(1, result.x1 - result.x0)) * result.plotW
  const items = result.series.map((item) => {
    const row = item.rows.find((candidate) => candidate.i === index)
    return {
      id: item.id,
      color: item.color,
      label: seriesLabel(item.id),
      value: row ? row.raw : null,
      text: row ? formatValue(row.raw) : t.value.unavailable,
      y: row ? row.rawY : null,
      delta: row && item.firstRaw > 0 ? (row.raw / item.firstRaw - 1) * 100 : null,
    }
  })
  return {
    run,
    x,
    items,
    left: clamp(x - 130, 8, Math.max(8, result.width - 268)),
  }
})

const legend = computed(() =>
  (chart.value.series || []).map((item) => {
    const last = item.rows[item.rows.length - 1]
    return {
      id: item.id,
      color: item.color,
      label: seriesLabel(item.id),
      latest: last ? formatValue(last.raw) : t.value.unavailable,
      delta: last && item.firstRaw > 0 ? (last.raw / item.firstRaw - 1) * 100 : null,
    }
  }),
)

const meta = computed(() => {
  const list = runs.value
  const first = list[0]
  const last = list[list.length - 1]
  return {
    runs: list.length,
    firstDate: first ? String(first.ts || '').slice(0, 10) : '—',
    lastDate: last ? String(last.ts || '').slice(0, 10) : '—',
    lastRun: last ? last.run : '—',
    lastSha: last ? String(last.sha || '').slice(0, 7) : '',
    generated: data.value && data.value.generated_at ? `${String(data.value.generated_at).slice(0, 16).replace('T', ' ')} UTC` : '—',
    totalSeries: series.value.length,
  }
})

const groupedSeries = computed(() => {
  const needle = query.value.trim().toLowerCase()
  const list = seriesForSuite(activeSuite.value).filter((item) => !needle || String(item.id).toLowerCase().includes(needle))
  const groups = new Map()
  for (const item of list) {
    const key = groupKey(item.id)
    if (!groups.has(key)) groups.set(key, [])
    groups.get(key).push(item)
  }
  return [...groups.entries()].map(([key, items]) => ({ key, label: groupLabel(key), items }))
})

const logEnabled = computed({
  get: () => !normalized.value && !!logScale[activeSuite.value],
  set: (value) => {
    logScale[activeSuite.value] = value
  },
})

function latestValue(item) {
  const points = Array.isArray(item.points) ? item.points : []
  if (!points.length) return t.value.unavailable
  return formatValue(points[points.length - 1][1])
}

function toggleSeries(id) {
  const set = selected[activeSuite.value]
  if (set.has(id)) {
    set.delete(id)
    return
  }
  if (set.size >= MAX_SELECTED) {
    flashNotice(t.value.limit)
    return
  }
  set.add(id)
}

function selectGroup(group) {
  const set = selected[activeSuite.value]
  for (const item of group.items) {
    if (set.size >= MAX_SELECTED) {
      flashNotice(t.value.limit)
      break
    }
    if (!isAllZero(item)) set.add(item.id)
  }
}

function clearSelection() {
  selected[activeSuite.value].clear()
}

function flashNotice(message) {
  notice.value = message
  if (noticeTimer) window.clearTimeout(noticeTimer)
  noticeTimer = window.setTimeout(() => {
    notice.value = ''
    noticeTimer = null
  }, 2600)
}

function onPointerMove(event) {
  const result = chart.value
  if (!result || result.empty) return
  const rect = event.currentTarget.getBoundingClientRect()
  if (!rect.width) return
  const ratio = clamp((event.clientX - rect.left) / rect.width, 0, 1)
  hoverRun.value = Math.round(result.x0 + ratio * (result.x1 - result.x0))
}

function clearHover() {
  hoverRun.value = null
}

function initSelection(payload) {
  const ids = new Set(payload.series.map((item) => item.id))
  for (const suite of SUITES) {
    const picked = []
    for (const id of DEFAULTS[suite]) {
      if (ids.has(id)) {
        const item = payload.series.find((candidate) => candidate.id === id)
        if (item && !isAllZero(item)) picked.push(id)
      }
    }
    if (picked.length < 2) {
      for (const item of payload.series) {
        if (picked.length >= 4) break
        if (suiteOf(item.id) !== suite || isAllZero(item) || picked.includes(item.id)) continue
        picked.push(item.id)
      }
    }
    selected[suite] = new Set(picked.slice(0, MAX_SELECTED))
  }
  activeSuite.value = counts.value.criterion ? 'criterion' : 'shootout'
}

async function load() {
  loading.value = true
  error.value = ''
  try {
    const response = await fetch(withBase('/perf/history.json'), { cache: 'no-store' })
    if (!response.ok) throw new Error(`HTTP ${response.status}`)
    const payload = await response.json()
    if (!payload || !Array.isArray(payload.runs) || !Array.isArray(payload.series)) {
      throw new Error(t.value.invalidData)
    }
    data.value = payload
    initSelection(payload)
  } catch (err) {
    error.value = err && err.message ? err.message : String(err)
  } finally {
    loading.value = false
  }
}

function measure() {
  const element = chartHost.value || rootEl.value
  if (!element) return
  const width = element.getBoundingClientRect().width
  if (width > 0) chartWidth.value = Math.max(300, Math.floor(width))
}

function setupObserver() {
  if (observer) observer.disconnect()
  const element = chartHost.value || rootEl.value
  if (!element) return
  measure()
  if (typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(() => measure())
  observer.observe(element)
}

watch([loading, error], () => nextTick(setupObserver))
watch([activeSuite, normalized, smooth], () => {
  hoverRun.value = null
})

onMounted(() => {
  setupObserver()
  load()
})

onBeforeUnmount(() => {
  if (observer) observer.disconnect()
  if (noticeTimer) window.clearTimeout(noticeTimer)
})
</script>

<template>
  <div ref="rootEl" class="perf-root">
    <div v-if="loading" class="perf-state" aria-live="polite">
      <span class="perf-spinner" aria-hidden="true"></span>
      {{ t.loading }}
    </div>

    <div v-else-if="error" class="perf-state perf-state-error" role="alert">
      <p><strong>{{ t.errorTitle }}</strong> {{ error }}</p>
      <button class="perf-button" type="button" @click="load">{{ t.retry }}</button>
    </div>

    <template v-else>
      <div class="perf-meta">
        <span><strong>{{ meta.runs }}</strong> {{ t.nightly }}</span>
        <span>{{ meta.firstDate }} → {{ meta.lastDate }}</span>
        <span><strong>{{ meta.totalSeries }}</strong> {{ t.series }}</span>
        <span>{{ t.generated }} {{ meta.generated }}</span>
        <span v-if="meta.lastSha">{{ t.latest }} #{{ meta.lastRun }} @{{ meta.lastSha }}</span>
      </div>

      <div class="perf-tabs" role="tablist">
        <button
          v-for="suite in SUITES"
          :key="suite"
          class="perf-tab"
          :class="{ 'is-active': activeSuite === suite }"
          type="button"
          role="tab"
          :aria-selected="activeSuite === suite"
          @click="activeSuite = suite"
        >
          {{ suite === 'criterion' ? t.criterion : t.shootout }}
          <span class="perf-tab-count">{{ counts[suite] }}</span>
        </button>
      </div>

      <div class="perf-toolbar">
        <p class="perf-hint">{{ t.dataNote }}</p>
        <div class="perf-toggles">
          <label>
            <input v-model="smooth" type="checkbox" />
            {{ t.smooth }}
          </label>
          <label>
            <input v-model="normalized" type="checkbox" />
            {{ t.normalized }}
          </label>
          <label :title="normalized ? t.logDisabled : ''">
            <input v-model="logEnabled" type="checkbox" :disabled="normalized" />
            {{ t.log }}
          </label>
          <label v-if="releases.length">
            <input v-model="showReleases" type="checkbox" />
            {{ t.releases }}
          </label>
        </div>
      </div>

      <div class="perf-layout">
        <div class="perf-chart-card">
          <div ref="chartHost" class="chart-canvas">
            <template v-if="!chart.empty">
              <svg
                class="perf-svg"
                :viewBox="`0 0 ${chart.width} ${chart.height}`"
                :width="chart.width"
                :height="chart.height"
                role="img"
                :aria-label="t.chartTitle"
              >
                <title>{{ t.chartTitle }}</title>
                <desc>{{ t.chartDesc }}</desc>

                <g class="perf-grid">
                  <line
                    v-for="tick in chart.yTicks"
                    :key="`grid-${tick.v}`"
                    :x1="chart.left"
                    :x2="chart.left + chart.plotW"
                    :y1="tick.y"
                    :y2="tick.y"
                  />
                </g>

                <g class="perf-axis">
                  <text
                    v-for="tick in chart.yTicks"
                    :key="`y-${tick.v}`"
                    :x="chart.left - 10"
                    :y="tick.y + 4"
                    text-anchor="end"
                  >
                    {{ tick.label }}
                  </text>
                  <text
                    v-for="tick in chart.xTicks"
                    :key="`x-${tick.i}`"
                    :x="tick.x"
                    :y="chart.height - 14"
                    text-anchor="middle"
                  >
                    {{ tick.label }}
                  </text>
                </g>

                <g v-if="chart.releases.length" class="perf-releases">
                  <g v-for="mark in chart.releases" :key="`release-${mark.x}-${mark.label}`">
                    <line :x1="mark.x" :x2="mark.x" :y1="chart.top" :y2="chart.top + chart.plotH" />
                    <text :x="mark.x + 4" :y="mark.y">{{ mark.label }}</text>
                  </g>
                </g>

                <g class="perf-series">
                  <g v-for="item in chart.series" :key="item.id">
                    <circle
                      v-for="row in item.rows"
                      :key="`raw-${item.id}-${row.i}`"
                      class="perf-raw-dot"
                      :cx="row.x"
                      :cy="row.rawY"
                      r="1.6"
                      :fill="item.color"
                    />
                    <path :d="item.path" :stroke="item.color" />
                    <circle
                      class="perf-last-dot"
                      :cx="item.lastX"
                      :cy="item.lastRawY"
                      r="3"
                      :fill="item.color"
                    />
                  </g>
                </g>

                <g v-if="hover" class="perf-hover">
                  <line :x1="hover.x" :x2="hover.x" :y1="chart.top" :y2="chart.top + chart.plotH" />
                  <circle
                    v-for="item in hover.items.filter((entry) => entry.value !== null && entry.y !== null)"
                    :key="`hover-${item.id}`"
                    :cx="hover.x"
                    :cy="item.y"
                    r="3.5"
                    :fill="item.color"
                  />
                </g>

                <rect
                  class="perf-hit"
                  :x="chart.left"
                  :y="chart.top"
                  :width="chart.plotW"
                  :height="chart.plotH"
                  @pointermove="onPointerMove"
                  @pointerdown="onPointerMove"
                  @pointerleave="clearHover"
                />
              </svg>

              <div v-if="hover" class="perf-tooltip" :style="{ left: `${hover.left}px`, top: '12px' }">
                <div class="perf-tooltip-head">
                  {{ String(hover.run.ts || '').slice(0, 10) }} · {{ t.run }} #{{ hover.run.run }}
                </div>
                <div class="perf-tooltip-sub">
                  {{ t.commit }} {{ String(hover.run.sha || '').slice(0, 7) }}
                </div>
                <ul>
                  <li v-for="item in hover.items" :key="`tip-${item.id}`">
                    <span class="perf-swatch" :style="{ background: item.color }"></span>
                    <span class="perf-tooltip-name">{{ item.label }}</span>
                    <span class="perf-tooltip-value">{{ item.text }}</span>
                  </li>
                </ul>
              </div>
            </template>

            <div v-else class="perf-empty">
              {{ chart.reason === 'selection' ? t.noSelection : chart.reason === 'log' ? t.logEmpty : t.noData }}
            </div>
          </div>

          <div v-if="legend.length" class="perf-legend">
            <div v-for="item in legend" :key="`legend-${item.id}`" class="perf-legend-item">
              <span class="perf-swatch" :style="{ background: item.color }"></span>
              <span class="perf-legend-name">{{ item.label }}</span>
              <span class="perf-legend-latest">{{ item.latest }}</span>
              <span
                v-if="item.delta !== null"
                class="perf-delta"
                :class="item.delta > 0 ? 'is-worse' : item.delta < 0 ? 'is-better' : ''"
                :title="t.deltaTitle"
              >
                {{ item.delta > 0 ? '+' : '' }}{{ item.delta.toFixed(1) }}%
              </span>
            </div>
          </div>
        </div>

        <aside class="perf-picker">
          <div class="perf-picker-head">
            <input v-model="query" type="search" :placeholder="t.search" :aria-label="t.search" />
            <div class="perf-picker-actions">
              <span>{{ t.selected }} {{ selected[activeSuite].size }}/{{ MAX_SELECTED }}</span>
              <button type="button" @click="clearSelection">{{ t.clear }}</button>
            </div>
          </div>

          <div v-if="groupedSeries.length" class="perf-groups">
            <section v-for="group in groupedSeries" :key="group.key" class="perf-group">
              <header>
                <span>{{ group.label }}</span>
                <button type="button" @click="selectGroup(group)">{{ t.all }}</button>
              </header>
              <label
                v-for="item in group.items"
                :key="item.id"
                class="perf-item"
                :class="{ 'is-selected': selected[activeSuite].has(item.id), 'is-empty': isAllZero(item) }"
              >
                <input
                  type="checkbox"
                  :checked="selected[activeSuite].has(item.id)"
                  :disabled="isAllZero(item)"
                  @change="toggleSeries(item.id)"
                />
                <span class="perf-swatch" :style="{ background: colorOf(item.id) }"></span>
                <span class="perf-item-label">{{ pickerLabel(item.id) }}</span>
                <span class="perf-item-value">{{ isAllZero(item) ? t.noSignal : latestValue(item) }}</span>
              </label>
            </section>
          </div>
          <p v-else class="perf-empty-inline">{{ t.noMatches }}</p>

          <p v-if="notice" class="perf-notice" role="status">{{ notice }}</p>
        </aside>
      </div>
    </template>
  </div>
</template>

<style scoped>
.perf-root {
  margin: 24px 0 8px;
}

.perf-state {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 22px 18px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-2);
  font-size: 13.5px;
}

.perf-state-error {
  display: block;
  color: var(--vp-c-text-1);
}

.perf-state-error p {
  margin: 0 0 10px;
}

.perf-spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--vp-c-divider);
  border-top-color: var(--vp-c-brand-1);
  border-radius: 50%;
  animation: perf-spin 0.8s linear infinite;
}

@keyframes perf-spin {
  to {
    transform: rotate(360deg);
  }
}

.perf-button {
  padding: 5px 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 7px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 12.5px;
  cursor: pointer;
}

.perf-button:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-brand-1);
}

.perf-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 18px;
  margin-bottom: 16px;
  color: var(--vp-c-text-3);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
}

.perf-meta strong {
  color: var(--vp-c-text-1);
  font-weight: 600;
}

.perf-tabs {
  display: inline-flex;
  gap: 4px;
  padding: 4px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 10px;
  background: var(--vp-c-bg-soft);
}

.perf-tab {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 6px 13px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--vp-c-text-2);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.perf-tab:hover {
  color: var(--vp-c-text-1);
}

.perf-tab.is-active {
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  box-shadow: var(--vp-shadow-1);
}

.perf-tab-count {
  min-width: 18px;
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--vp-c-default-soft);
  color: var(--vp-c-text-3);
  font-size: 11px;
  line-height: 1.5;
  text-align: center;
}

.perf-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 18px;
  margin: 14px 0 12px;
}

.perf-hint {
  margin: 0;
  color: var(--vp-c-text-3);
  font-size: 12.5px;
}

.perf-toggles {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  color: var(--vp-c-text-2);
  font-size: 12.5px;
}

.perf-toggles label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  user-select: none;
}

.perf-toggles input {
  margin: 0;
  accent-color: var(--vp-c-brand-1);
}

.perf-toggles input:disabled + * {
  opacity: 0.6;
}

.perf-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 300px;
  gap: 16px;
  align-items: start;
}

.perf-chart-card,
.perf-picker {
  min-width: 0;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
}

.perf-chart-card {
  padding: 10px 12px 12px;
}

.chart-canvas {
  position: relative;
  width: 100%;
  min-height: 220px;
}

.perf-svg {
  display: block;
  width: 100%;
  height: auto;
  touch-action: pan-y;
}

.perf-grid line {
  stroke: var(--vp-c-divider);
  stroke-width: 1;
  shape-rendering: crispEdges;
}

.perf-axis text {
  fill: var(--vp-c-text-3);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.perf-releases line {
  stroke: #d97706;
  stroke-width: 1;
  stroke-dasharray: 4 3;
  opacity: 0.8;
}

.perf-releases text {
  fill: #d97706;
  font-size: 10.5px;
}

.perf-series path {
  fill: none;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.perf-raw-dot {
  opacity: 0.28;
}

.perf-last-dot {
  stroke: var(--vp-c-bg-soft);
  stroke-width: 1.5;
}

.perf-hover line {
  stroke: var(--vp-c-text-2);
  stroke-width: 1;
  stroke-dasharray: 3 3;
}

.perf-hover circle {
  stroke: var(--vp-c-bg-soft);
  stroke-width: 1.5;
}

.perf-hit {
  fill: transparent;
  cursor: crosshair;
}

.perf-tooltip {
  position: absolute;
  z-index: 5;
  width: 260px;
  padding: 10px 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 9px;
  background: var(--vp-c-bg-elv);
  box-shadow: var(--vp-shadow-2);
  pointer-events: none;
  font-size: 12px;
}

.perf-tooltip-head {
  color: var(--vp-c-text-1);
  font-weight: 600;
}

.perf-tooltip-sub {
  margin-top: 2px;
  color: var(--vp-c-text-3);
  font-size: 11px;
}

.perf-tooltip ul {
  margin: 8px 0 0;
  padding: 0;
  list-style: none;
}

.perf-tooltip li {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 1px 0;
  min-width: 0;
}

.perf-tooltip-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--vp-c-text-2);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.perf-tooltip-value {
  color: var(--vp-c-text-1);
  font-variant-numeric: tabular-nums;
}

.perf-legend {
  display: flex;
  flex-wrap: wrap;
  gap: 7px 16px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--vp-c-divider);
  font-size: 12.5px;
}

.perf-legend-item {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.perf-legend-name {
  max-width: 300px;
  overflow: hidden;
  color: var(--vp-c-text-2);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.perf-legend-latest {
  color: var(--vp-c-text-1);
  font-variant-numeric: tabular-nums;
}

.perf-delta {
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}

.perf-delta.is-worse {
  color: #dc2626;
}

.perf-delta.is-better {
  color: #16a34a;
}

.perf-swatch {
  flex: none;
  width: 9px;
  height: 9px;
  border-radius: 2px;
}

.perf-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 220px;
  padding: 20px;
  color: var(--vp-c-text-3);
  font-size: 13px;
  text-align: center;
}

.perf-note {
  margin: 8px 0 0;
  color: var(--vp-c-text-3);
  font-size: 12px;
}

.perf-picker {
  display: flex;
  flex-direction: column;
  max-height: 520px;
  padding: 12px;
}

.perf-picker-head {
  flex: none;
}

.perf-picker input[type='search'] {
  width: 100%;
  box-sizing: border-box;
  padding: 6px 9px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 8px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 13px;
}

.perf-picker input[type='search']:focus {
  border-color: var(--vp-c-brand-1);
  outline: none;
}

.perf-picker-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 8px 0 2px;
  color: var(--vp-c-text-3);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.perf-picker-actions button,
.perf-group header button {
  padding: 0;
  border: 0;
  background: none;
  color: var(--vp-c-brand-1);
  font-size: 12px;
  cursor: pointer;
}

.perf-groups {
  overflow: auto;
  padding-right: 2px;
}

.perf-group header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 10px 0 4px;
  color: var(--vp-c-text-3);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}

.perf-item {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 3px 4px;
  border-radius: 6px;
  font-size: 12.5px;
  cursor: pointer;
}

.perf-item:hover {
  background: var(--vp-c-default-soft);
}

.perf-item.is-selected {
  background: color-mix(in srgb, var(--vp-c-brand-1) 9%, transparent);
}

.perf-item.is-empty {
  opacity: 0.5;
  cursor: not-allowed;
}

.perf-item.is-empty:hover {
  background: transparent;
}

.perf-item input {
  margin: 0;
  accent-color: var(--vp-c-brand-1);
}

.perf-item-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--vp-c-text-2);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.perf-item-value {
  color: var(--vp-c-text-3);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}

.perf-empty-inline {
  margin: 10px 0;
  color: var(--vp-c-text-3);
  font-size: 12.5px;
}

.perf-notice {
  margin: 8px 0 0;
  color: #d97706;
  font-size: 12px;
}

@media (max-width: 960px) {
  .perf-layout {
    grid-template-columns: 1fr;
  }

  .perf-picker {
    max-height: 420px;
  }
}

@media (max-width: 640px) {
  .perf-meta {
    gap: 4px 12px;
  }

  .perf-toolbar {
    align-items: flex-start;
    flex-direction: column;
  }

  .perf-tab {
    padding: 5px 10px;
    font-size: 12.5px;
  }
}
</style>
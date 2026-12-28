<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import * as echarts from 'echarts/core'
import { LineChart, PieChart, TreemapChart } from 'echarts/charts'
import { GridComponent, TooltipComponent } from 'echarts/components'
import { CanvasRenderer } from 'echarts/renderers'
import { billPaidCents, billUnpaidCents, type Ledger } from '@/mock/ledgers'
import { useAppStore } from '@/stores/app'
import { currentMonth, formatMoney } from '@/utils/format'

echarts.use([PieChart, LineChart, TreemapChart, GridComponent, TooltipComponent, CanvasRenderer])

const props = defineProps<{
  ledger: Ledger
}>()

const { t, locale } = useI18n()
const app = useAppStore()

function round2(value: number): number {
  return Math.round(value * 100) / 100
}

const totalSpend = computed(() =>
  round2(props.ledger.bills.reduce((sum, bill) => sum + bill.amount, 0)),
)

const monthBills = computed(() => {
  const prefix = currentMonth()
  return props.ledger.bills.filter((bill) => bill.date.startsWith(prefix))
})

const monthSpend = computed(() =>
  round2(monthBills.value.reduce((sum, bill) => sum + bill.amount, 0)),
)

const billCount = computed(() => props.ledger.bills.length)

const perPerson = computed(() => {
  const memberCount = props.ledger.members.length
  return memberCount > 0 ? round2(totalSpend.value / memberCount) : 0
})

const paymentStats = computed(() => {
  let paidCents = 0
  let unpaidCents = 0
  let paidBills = 0
  let unpaidBills = 0
  for (const bill of props.ledger.bills) {
    const paid = billPaidCents(bill)
    const unpaid = billUnpaidCents(bill)
    paidCents += paid
    unpaidCents += unpaid
    if (paid > 0) paidBills += 1
    if (unpaid > 0) unpaidBills += 1
  }
  return { paidCents, unpaidCents, paidBills, unpaidBills }
})

const unpaidTotal = computed(() => round2(paymentStats.value.unpaidCents / 100))

const unpaidCount = computed(() => paymentStats.value.unpaidBills)

const paidTotal = computed(() => round2(paymentStats.value.paidCents / 100))

const paidCount = computed(() => paymentStats.value.paidBills)

const paidPercent = computed(() =>
  totalSpend.value > 0
    ? Math.round((paidTotal.value / totalSpend.value) * 100)
    : 0,
)

const maxBill = computed(() => {
  let result: { title: string; amount: number } | null = null
  for (const bill of props.ledger.bills) {
    if (!result || bill.amount > result.amount) {
      result = { title: bill.title, amount: bill.amount }
    }
  }
  return result
})

// ---------- 按顶级分类饼图（聚合子分类支出） ----------

interface TopCategoryRow {
  id: string
  name: string
  color: string
  icon: string
  total: number
  percent: number
}

const topCategoryRows = computed<TopCategoryRow[]>(() => {
  const data = props.ledger
  const total = totalSpend.value
  const rootOf = (categoryId: string) => {
    let current = data.categories.find((c) => c.id === categoryId)
    let guard = 0
    while (current && current.parentId && guard < 20) {
      current = data.categories.find((c) => c.id === current!.parentId)
      guard += 1
    }
    return current
  }
  const sums = new Map<string, number>()
  for (const bill of data.bills) {
    for (const detail of bill.paymentDetails) {
      const root = rootOf(detail.categoryId)
      if (root) sums.set(root.id, (sums.get(root.id) ?? 0) + detail.amount)
    }
  }
  return data.categories
    .filter((category) => category.parentId === null)
    .map((category) => {
      const totalOfCategory = round2(sums.get(category.id) ?? 0)
      return {
        id: category.id,
        name: category.name,
        color: category.color,
        icon: category.icon ?? '',
        total: totalOfCategory,
        percent: total > 0 ? Math.round((totalOfCategory / total) * 100) : 0,
      }
    })
    .filter((row) => row.total > 0)
    .sort((a, b) => b.total - a.total)
})

// ---------- 全分类统计（Treemap，直接按账目所属分类，包含所有层级） ----------

interface AllCategoryRow {
  id: string
  name: string
  color: string
  total: number
  count: number
  percent: number
}

const allCategoryRows = computed<AllCategoryRow[]>(() => {
  const data = props.ledger
  const total = totalSpend.value
  const stats = new Map<string, { total: number; count: number }>()
  for (const bill of data.bills) {
    for (const detail of bill.paymentDetails) {
      const entry = stats.get(detail.categoryId) ?? { total: 0, count: 0 }
      entry.total += detail.amount
      entry.count += 1
      stats.set(detail.categoryId, entry)
    }
  }
  return data.categories
    .map((category) => {
      const entry = stats.get(category.id)
      const totalOfCategory = round2(entry?.total ?? 0)
      return {
        id: category.id,
        name: category.name,
        color: category.color,
        total: totalOfCategory,
        count: entry?.count ?? 0,
        percent: total > 0 ? Math.round((totalOfCategory / total) * 100) : 0,
      }
    })
    .filter((row) => row.total > 0)
    .sort((a, b) => b.total - a.total)
})

// ---------- 按月趋势 ----------

interface MonthRow {
  month: string
  total: number
}

const monthRows = computed<MonthRow[]>(() => {
  const map = new Map<string, number>()
  for (const bill of props.ledger.bills) {
    const key = bill.date.slice(0, 7)
    map.set(key, (map.get(key) ?? 0) + bill.amount)
  }
  return Array.from(map.entries())
    .map(([month, total]) => ({ month, total: round2(total) }))
    .sort((a, b) => (a.month < b.month ? -1 : a.month > b.month ? 1 : 0))
})

// ---------- ECharts 实例 ----------

// 图表容器用 n-el 渲染：模板 ref 拿到的是组件实例（$el 才是真实 DOM），
// ECharts 与 ResizeObserver 都需要真实 HTMLElement，这里统一解包。
type ChartRef = HTMLDivElement | { $el?: Element } | null
const pieEl = ref<ChartRef>(null)
const treemapEl = ref<ChartRef>(null)
const lineEl = ref<ChartRef>(null)

function chartDom(target: ChartRef): HTMLDivElement | null {
  if (!target) return null
  if (target instanceof HTMLDivElement) return target
  return target.$el instanceof HTMLDivElement ? target.$el : null
}
let pieChart: ReturnType<typeof echarts.init> | null = null
let treemapChart: ReturnType<typeof echarts.init> | null = null
let lineChart: ReturnType<typeof echarts.init> | null = null
let resizeObserver: ResizeObserver | null = null

function cssVar(name: string, fallback: string): string {
  if (typeof window === 'undefined') return fallback
  const value = getComputedStyle(document.documentElement)
    .getPropertyValue(name)
    .trim()
  return value || fallback
}

function tooltipBase() {
  return {
    backgroundColor: cssVar('--eb-surface', '#ffffff'),
    borderColor: cssVar('--eb-border', '#e2e8f0'),
    borderWidth: 1,
    padding: [8, 10] as [number, number],
    textStyle: { color: cssVar('--eb-text', '#1f2937'), fontSize: 12 },
  }
}

function buildPieOption() {
  const surface = cssVar('--eb-surface', '#ffffff')
  const textSecondary = cssVar('--eb-text-secondary', '#64748b')
  const textTertiary = cssVar('--eb-text-tertiary', '#7b8a9e')
  const compact = (chartDom(pieEl.value)?.clientWidth ?? 420) < 480
  const rows = topCategoryRows.value
  const totalValue = rows.reduce((sum, row) => sum + row.total, 0)
  const firstFraction =
    totalValue > 0 && rows.length > 0 ? rows[0]!.total / totalValue : 0
  const startAngle = rows.length > 1 ? 90 - firstFraction * 180 : 90
  return {
    animationDuration: 450,
    tooltip: {
      trigger: 'item',
      ...tooltipBase(),
      formatter: (params: { name?: string; value?: number; percent?: number }) =>
        `${params.name ?? ''}<br/>${formatMoney(Number(params.value ?? 0))} · ${params.percent ?? 0}%`,
    },
    series: [
      {
        type: 'pie',
        radius: compact ? ['34%', '54%'] : ['48%', '70%'],
        center: compact ? ['50%', '50%'] : ['50%', '50%'],
        startAngle,
        minShowLabelAngle: 4,
        avoidLabelOverlap: true,
        itemStyle: {
          borderColor: surface,
          borderWidth: 2,
          borderRadius: 4,
        },
        label: {
          show: true,
          position: 'outside',
          formatter: '{b} {d}%',
          color: textSecondary,
          fontSize: compact ? 10 : 11,
        },
        labelLine: {
          show: true,
          length: compact ? 8 : 14,
          length2: compact ? 6 : 10,
          lineStyle: { color: textTertiary, width: 1 },
        },
        labelLayout: { hideOverlap: true, moveOverlap: 'shiftY' },
        emphasis: { scale: true, scaleSize: 4 },
        data: rows.map((row) => ({
          name: row.name,
          value: row.total,
          itemStyle: { color: row.color },
        })),
      },
    ],
  }
}

function buildTreemapOption() {
  const surface = cssVar('--eb-surface', '#ffffff')
  const total = totalSpend.value
  return {
    animationDuration: 450,
    tooltip: {
      trigger: 'item',
      ...tooltipBase(),
      formatter: (params: {
        name?: string
        value?: number
        data?: { count?: number }
      }) => {
        const value = Number(params.value ?? 0)
        const pct = total > 0 ? Math.round((value / total) * 100) : 0
        const count = params.data?.count ?? 0
        return `${params.name ?? ''}<br/>${formatMoney(value)} · ${pct}% · ${t('stats.countBills', { n: count })}`
      },
    },
    series: [
      {
        type: 'treemap',
        roam: false,
        nodeClick: false,
        breadcrumb: { show: false },
        left: 0,
        right: 0,
        top: 0,
        bottom: 0,
        squareRatio: 1.2,
        itemStyle: {
          borderColor: surface,
          borderWidth: 2,
          gapWidth: 2,
          borderRadius: 4,
        },
        label: {
          show: true,
          position: 'inside',
          formatter: '{b}',
          fontSize: 11,
          color: '#fff',
          textShadowColor: 'rgba(0, 0, 0, 0.35)',
          textShadowBlur: 2,
          overflow: 'truncate',
        },
        emphasis: {
          itemStyle: { borderColor: surface },
        },
        data: allCategoryRows.value.map((row) => ({
          name: row.name,
          value: row.total,
          count: row.count,
          itemStyle: { color: row.color },
        })),
      },
    ],
  }
}

function buildLineOption() {
  const primary = cssVar('--eb-primary', '#2563eb')
  const surface = cssVar('--eb-surface', '#ffffff')
  const borderSoft = cssVar('--eb-border-soft', '#f1f5f9')
  const textSecondary = cssVar('--eb-text-secondary', '#64748b')
  const months = monthRows.value.map((row) => row.month)
  const values = monthRows.value.map((row) => row.total)
  return {
    animationDuration: 450,
    grid: { left: 4, right: 14, top: 22, bottom: 4, containLabel: true },
    tooltip: {
      trigger: 'axis',
      ...tooltipBase(),
      axisPointer: { type: 'line', lineStyle: { color: borderSoft, width: 1 } },
      formatter: (params: Array<{ axisValue?: string; value?: number }>) => {
        const point = Array.isArray(params) ? params[0] : undefined
        if (!point) return ''
        return `${point.axisValue ?? ''}<br/>${formatMoney(Number(point.value ?? 0))}`
      },
    },
    xAxis: {
      type: 'category',
      data: months,
      boundaryGap: months.length <= 1,
      axisLine: { lineStyle: { color: borderSoft } },
      axisTick: { show: false },
      axisLabel: { color: textSecondary, fontSize: 11, margin: 12 },
    },
    yAxis: {
      type: 'value',
      splitNumber: 3,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { lineStyle: { color: borderSoft, type: 'dashed' } },
      axisLabel: {
        color: textSecondary,
        fontSize: 11,
        formatter: (value: number) => formatMoney(value),
      },
    },
    series: [
      {
        type: 'line',
        data: values,
        smooth: false,
        symbol: 'circle',
        symbolSize: 8,
        lineStyle: { color: primary, width: 2 },
        itemStyle: { color: surface, borderColor: primary, borderWidth: 2 },
        areaStyle: { color: primary, opacity: 0.14 },
        emphasis: { scale: 1.3 },
      },
    ],
  }
}

function ensureChart(
  chart: ReturnType<typeof echarts.init> | null,
  el: HTMLDivElement,
) {
  if (!chart || chart.getDom() !== el) {
    chart?.dispose()
    return echarts.init(el)
  }
  return chart
}

function renderCharts() {
  const pieDom = chartDom(pieEl.value)
  if (pieDom && topCategoryRows.value.length > 0) {
    pieChart = ensureChart(pieChart, pieDom)
    pieChart.setOption(buildPieOption(), true)
    pieChart.resize()
  } else if (pieChart) {
    pieChart.clear()
  }
  const treemapDom = chartDom(treemapEl.value)
  if (treemapDom && allCategoryRows.value.length > 0) {
    treemapChart = ensureChart(treemapChart, treemapDom)
    treemapChart.setOption(buildTreemapOption(), true)
    treemapChart.resize()
  } else if (treemapChart) {
    treemapChart.clear()
  }
  const lineDom = chartDom(lineEl.value)
  if (lineDom && monthRows.value.length > 0) {
    lineChart = ensureChart(lineChart, lineDom)
    lineChart.setOption(buildLineOption(), true)
    lineChart.resize()
  } else if (lineChart) {
    lineChart.clear()
  }
}

function disposeCharts() {
  pieChart?.dispose()
  treemapChart?.dispose()
  lineChart?.dispose()
  pieChart = null
  treemapChart = null
  lineChart = null
}

onMounted(() => {
  renderCharts()
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => {
      pieChart?.resize()
      treemapChart?.resize()
      lineChart?.resize()
    })
    for (const target of [pieEl.value, treemapEl.value, lineEl.value]) {
      const el = chartDom(target)
      if (el) resizeObserver.observe(el)
    }
  }
})

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  disposeCharts()
})

watch(
  () => [
    props.ledger.bills,
    props.ledger.categories,
    props.ledger.members,
    app.color,
    app.isDark,
    locale.value,
  ],
  async () => {
    await nextTick()
    renderCharts()
  },
  { deep: true },
)
</script>

<template>
  <n-el class="stats-panel">
    <n-el class="metric-grid">
      <n-card :bordered="true" size="small" class="metric-card">
        <n-statistic :label="t('stats.totalSpend')" :value="formatMoney(totalSpend)" />
        <n-text depth="3" class="metric-sub">
          {{ t('stats.totalBills', { n: billCount }) }}
        </n-text>
      </n-card>
      <n-card :bordered="true" size="small" class="metric-card">
        <n-statistic :label="t('stats.monthSpend')" :value="formatMoney(monthSpend)" />
        <n-text depth="3" class="metric-sub">
          {{ t('stats.monthBills', { n: monthBills.length }) }}
        </n-text>
      </n-card>
      <n-card :bordered="true" size="small" class="metric-card">
        <n-statistic :label="t('stats.paidAmount')" :value="formatMoney(paidTotal)" />
        <n-text depth="3" class="metric-sub">
          {{ t('stats.paidSummary', { n: paidCount, pct: paidPercent }) }}
        </n-text>
        <n-progress
          class="metric-progress"
          type="line"
          :percentage="paidPercent"
          :show-indicator="false"
          :height="5"
          :border-radius="999"
          :fill-border-radius="999"
          color="var(--eb-success)"
        />
      </n-card>
      <n-card
        :bordered="true"
        size="small"
        class="metric-card"
        :class="{ 'is-warning': unpaidCount > 0 }"
      >
        <n-statistic :label="t('stats.unpaidAmount')" :value="formatMoney(unpaidTotal)" />
        <n-text depth="3" class="metric-sub">
          {{ t('stats.unpaidSummary', { n: unpaidCount }) }}
        </n-text>
      </n-card>
      <n-card :bordered="true" size="small" class="metric-card">
        <n-statistic :label="t('stats.perPerson')" :value="formatMoney(perPerson)" />
        <n-text depth="3" class="metric-sub">
          {{ t('stats.membersCount', { n: ledger.members.length }) }}
        </n-text>
      </n-card>
      <n-card :bordered="true" size="small" class="metric-card">
        <n-statistic
          :label="t('stats.maxBill')"
          :value="maxBill ? formatMoney(maxBill.amount) : '—'"
        />
        <n-text depth="3" class="metric-sub metric-ellipsis">
          {{ maxBill?.title ?? '—' }}
        </n-text>
      </n-card>
    </n-el>

    <n-el class="stat-panels">
      <!-- 顶级分类饼图 -->
      <n-card :title="t('stats.byCategoryTop')" size="small" class="stat-panel">
        <n-el v-if="topCategoryRows.length === 0" class="chart-empty">
          {{ t('stats.noData') }}
        </n-el>
        <n-el v-show="topCategoryRows.length > 0" class="pie-chart-wrap">
          <n-el ref="pieEl" class="chart-box" />
          <n-el class="pie-center">
            <n-el tag="span" class="pie-center-label">{{ t('stats.totalSpend') }}</n-el>
            <n-el tag="strong" class="pie-center-value">{{ formatMoney(totalSpend) }}</n-el>
          </n-el>
        </n-el>
      </n-card>

      <!-- 全分类统计：Treemap -->
      <n-card :title="t('stats.byCategoryAll')" size="small" class="stat-panel">
        <n-el v-if="allCategoryRows.length === 0" class="chart-empty">
          {{ t('stats.noData') }}
        </n-el>
        <n-el v-show="allCategoryRows.length > 0" class="chart-fill">
          <n-el ref="treemapEl" class="chart-box" />
        </n-el>
      </n-card>

      <!-- 按月趋势：折线图 -->
      <n-card :title="t('stats.byMonth')" size="small" class="stat-panel">
        <n-el v-if="monthRows.length === 0" class="chart-empty">
          {{ t('stats.noData') }}
        </n-el>
        <n-el v-show="monthRows.length > 0" class="chart-fill">
          <n-el ref="lineEl" class="chart-box" />
        </n-el>
      </n-card>
    </n-el>
  </n-el>
</template>

<style scoped>
.stats-panel {
  display: grid;
  gap: 12px;
}

.metric-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 12px;
  align-items: stretch;
}

.metric-card {
  border-radius: 14px;
}

.metric-card :deep(.n-card-content) {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.metric-sub {
  font-size: 12px;
  line-height: 1.4;
}

.metric-ellipsis {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.metric-progress {
  margin-top: 2px;
}

.metric-card.is-warning :deep(.n-statistic-value) {
  color: var(--eb-warning);
}

.stat-panels {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
  gap: 12px;
  align-items: start;
}

/* 固定高度，避免图表卡片互相撑开 */
.stat-panel {
  height: 300px;
  border-radius: 14px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.stat-panel :deep(.n-card-header) {
  padding: 10px 16px;
}

.stat-panel :deep(.n-card-content) {
  flex: 1;
  min-height: 0;
  padding: 10px 16px 14px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.chart-empty {
  flex: 1;
  display: grid;
  place-items: center;
  color: var(--eb-text-tertiary);
  font-size: 13px;
}

.chart-box {
  width: 100%;
  height: 100%;
  min-height: 0;
}

.chart-fill {
  flex: 1;
  min-height: 0;
}

/* ---------- 顶级分类饼图 ---------- */

.pie-chart-wrap {
  position: relative;
  flex: 1;
  min-height: 0;
}

.pie-center {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  text-align: center;
  pointer-events: none;
}

.pie-center-label {
  color: var(--eb-text-secondary);
  font-size: 11px;
}

.pie-center-value {
  max-width: 92px;
  overflow: hidden;
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 640px) {
  .stat-panels {
    grid-template-columns: 1fr;
  }

  .stat-panel {
    height: auto;
  }

  .pie-chart-wrap {
    flex: none;
    height: 220px;
  }

  .chart-fill {
    flex: none;
    height: 230px;
  }
}
</style>

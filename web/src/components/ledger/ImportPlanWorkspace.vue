<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type {
  ImportDecision,
  ImportDecisions,
  ImportPlan,
  ImportPlanItem,
  ImportSectionKey,
} from '@/api/ledgers'
import { formatMoney } from '@/utils/format'

const props = defineProps<{
  plan: ImportPlan
  decisions: ImportDecisions
  loadingPlan: boolean
  isNew: boolean
}>()

const emit = defineEmits<{
  'set-decision': [section: ImportSectionKey, key: string, value: ImportDecision]
  'apply-all': [decision: ImportDecision]
  'reset-suggestions': []
}>()

const { t } = useI18n()

const SECTIONS: ImportSectionKey[] = [
  'bills',
  'settlements',
  'members',
  'categories',
  'attachmentFolders',
  'attachments',
]

const activeSection = ref<ImportSectionKey>('bills')
const statusFilter = ref<string>('all')
const keyword = ref('')

function decisionOf(section: ImportSectionKey, key: string): ImportDecision {
  return (
    props.decisions[section]?.[key] ??
    props.plan.sections[section].find((i) => i.key === key)?.suggestedDecision ??
    'keep'
  )
}

function labelOf(section: ImportSectionKey): string {
  return t(`ledgers.importSection${section[0].toUpperCase()}${section.slice(1)}`)
}

function fieldLabel(field: string): string {
  return t(`ledgers.importField${field[0].toUpperCase()}${field.slice(1)}`, field)
}

function displayValue(item: Record<string, unknown> | undefined, field: string): string {
  if (!item) return '—'
  const v = item[field]
  if (v === undefined || v === null || v === '') return '—'
  if (field === 'amount' && typeof v === 'number') return formatMoney(v)
  if (field === 'size' && typeof v === 'number') return `${v} B`
  if (field === 'sha256' && typeof v === 'string') return v.slice(0, 12) + '…'
  if (Array.isArray(v)) return v.length ? (v.every((x) => typeof x === 'object') ? JSON.stringify(v) : v.join('、')) : '—'
  return String(v)
}

function warningText(code: string): string {
  return t(`ledgers.importWarn${code[0].toUpperCase()}${code.slice(1).replace(/_([a-z])/g, (_, c: string) => c.toUpperCase())}`, code)
}

interface RowHeadline {
  main: string
  meta: string[]
  note: string
}

function headlineOf(section: ImportSectionKey, item: ImportPlanItem): RowHeadline {
  const src = (item.existing ?? item.incoming ?? {}) as Record<string, unknown>
  const note = typeof src.note === 'string' ? src.note : ''
  switch (section) {
    case 'bills':
      return {
        main: String(src.title ?? ''),
        meta: [String(src.date ?? ''), formatMoney(Number(src.amount ?? 0))],
        note,
      }
    case 'settlements':
      return {
        main: `${String(src.fromMemberName ?? '')} → ${String(src.toMemberName ?? '')}`,
        meta: [String(src.date ?? ''), formatMoney(Number(src.amount ?? 0))],
        note,
      }
    case 'members':
      return { main: String(src.name ?? ''), meta: [String(src.role ?? ''), String(src.permission ?? '')], note: '' }
    case 'categories':
      return {
        main: String(src.name ?? ''),
        meta: [String(src.color ?? ''), String(src.icon ?? '')].filter(Boolean),
        note: '',
      }
    case 'attachmentFolders':
      return { main: String(src.name ?? ''), meta: [], note: '' }
    case 'attachments':
      return {
        main: String(src.name ?? ''),
        meta: [
          typeof src.size === 'number' ? `${src.size} B` : '',
          typeof src.sha256 === 'string' ? src.sha256.slice(0, 12) : '',
        ].filter(Boolean),
        note: '',
      }
  }
}

function decisionOptions(item: ImportPlanItem): Array<{ value: ImportDecision; label: string }> {
  if (item.existing && item.incoming) {
    return [
      { value: 'keep', label: t('ledgers.importDecisionKeepShort') },
      { value: 'take', label: t('ledgers.importDecisionOverwriteShort') },
      { value: 'drop', label: t('ledgers.importDecisionDropShort') },
    ]
  }
  if (item.existing) {
    return [
      { value: 'keep', label: t('ledgers.importDecisionKeepShort') },
      { value: 'drop', label: t('ledgers.importDecisionDropShort') },
    ]
  }
  return [
    { value: 'take', label: t('ledgers.importDecisionAddShort') },
    { value: 'keep', label: t('ledgers.importDecisionSkipShort') },
  ]
}

interface DecoratedRow {
  key: string
  decision: ImportDecision
  statusLabel: string
  statusType: 'success' | 'warning' | 'error' | 'default'
  headline: RowHeadline
  diffs: Array<{ field: string; label: string; before: string; after: string }>
  options: Array<{ value: ImportDecision; label: string }>
  classes: Record<string, boolean>
}

const visibleRows = computed<DecoratedRow[]>(() => {
  const section = activeSection.value
  const items = props.plan.sections[section] ?? []
  const kw = keyword.value.trim().toLowerCase()
  const rows: DecoratedRow[] = []
  for (const item of items) {
    const decision = decisionOf(section, item.key)
    if (statusFilter.value === 'conflict' && item.status !== 'conflict' && item.status !== 'modified') continue
    if (statusFilter.value === 'take' && decision !== 'take') continue
    if (statusFilter.value === 'drop' && decision !== 'drop') continue
    if (kw && !JSON.stringify([item.existing, item.incoming]).toLowerCase().includes(kw)) continue

    const isMatched = !!item.existing && !!item.incoming
    const isConflict = isMatched && (item.status === 'conflict' || item.status === 'modified')
    const isAdded = !item.existing && !!item.incoming
    const isExistingOnly = !!item.existing && !item.incoming
    const skipped = decision === 'keep' && isAdded
    const dropped = decision === 'drop'

    let statusLabel: string
    let statusType: DecoratedRow['statusType']
    if (dropped) {
      statusLabel = t('ledgers.importStatusRemoved')
      statusType = 'error'
    } else if (skipped) {
      statusLabel = t('ledgers.importStatusSkipped')
      statusType = 'default'
    } else if (isConflict) {
      statusLabel = t('ledgers.importStatusConflict')
      statusType = 'warning'
    } else if (isAdded) {
      statusLabel = t('ledgers.importStatusAdded')
      statusType = 'success'
    } else if (isExistingOnly) {
      statusLabel = t('ledgers.importStatusKept')
      statusType = 'default'
    } else {
      statusLabel = t('ledgers.importStatusSame')
      statusType = 'default'
    }

    rows.push({
      key: item.key,
      decision,
      statusLabel,
      statusType,
      headline: headlineOf(section, item),
      diffs: isMatched
        ? item.diffFields.map((f) => ({
            field: f,
            label: fieldLabel(f),
            before: displayValue(item.existing, f),
            after: displayValue(item.incoming, f),
          }))
        : [],
      options: decisionOptions(item),
      classes: {
        'is-conflict': isConflict && !dropped,
        'is-added': isAdded && decision === 'take',
        'is-drop': dropped,
        'is-skip': skipped,
      },
    })
  }
  return rows
})

function sectionStatusCounts(section: ImportSectionKey) {
  const items = props.plan.sections[section] ?? []
  return {
    total: items.length,
    conflict: items.filter((i) => i.status === 'conflict' || i.status === 'modified').length,
    removed: items.filter((i) => decisionOf(section, i.key) === 'drop').length,
    taken: items.filter((i) => decisionOf(section, i.key) === 'take').length,
  }
}

const metricCells = computed(() => {
  const p = props.plan
  const { before: b, after: a, delta: d } = p.totals
  const deltaText = (n: number) => (n > 0 ? `+${n}` : String(n))
  const countCell = (key: string, label: string, bv: number, av: number, dv: number) => ({
    key,
    label,
    before: String(bv),
    after: String(av),
    delta: deltaText(dv),
    hasDelta: dv !== 0,
    deltaClass: dv > 0 ? 'is-pos' : 'is-neg',
  })
  const moneyDelta = d.totalAmountCents
  return [
    countCell('bills', t('ledgers.importBills'), b.bills, a.bills, d.bills),
    countCell('settlements', t('ledgers.importSettlements'), b.settlements, a.settlements, d.settlements),
    countCell('members', t('ledgers.importMembers'), b.members, a.members, d.members),
    countCell('categories', t('ledgers.importCategories'), b.categories, a.categories, d.categories),
    countCell('attachments', t('ledgers.importAttachments'), b.attachments, a.attachments, d.attachments),
    {
      key: 'total',
      label: t('ledgers.importTotalSpend'),
      before: formatMoney(b.totalAmountCents / 100),
      after: formatMoney(a.totalAmountCents / 100),
      delta:
        moneyDelta === 0
          ? '±¥0.00'
          : (moneyDelta > 0 ? '+' : '-') + formatMoney(Math.abs(moneyDelta) / 100),
      hasDelta: moneyDelta !== 0,
      deltaClass: moneyDelta > 0 ? 'is-pos' : 'is-neg',
    },
  ]
})
</script>

<template>
  <n-el class="import-plan">
    <!-- 覆盖前/后指标条 -->
    <n-el class="import-metrics">
      <n-el
        v-for="cell in metricCells"
        :key="cell.key"
        class="import-metric-cell"
        :class="{ 'has-delta': cell.hasDelta }"
      >
        <n-el tag="span" class="import-metric-label">
          {{ cell.label }}
          <n-el tag="em" v-if="cell.hasDelta" class="import-metric-delta" :class="cell.deltaClass">{{ cell.delta }}</n-el>
        </n-el>
        <n-el class="import-metric-values">
          <n-el tag="span" class="import-metric-before">{{ cell.before }}</n-el>
          <n-el tag="span" class="import-metric-arrow">→</n-el>
          <n-el tag="strong" class="import-metric-after">{{ cell.after }}</n-el>
        </n-el>
      </n-el>
    </n-el>

    <n-alert
      v-for="(w, idx) in plan.warnings"
      :key="idx"
      type="warning"
      :bordered="false"
      class="import-alert"
    >
      {{ warningText(w) }}
    </n-alert>

    <n-el class="import-workspace">
      <n-el class="import-sidebar">
        <n-button
          v-for="section in SECTIONS"
          :key="section"
          quaternary
          :bordered="false"
          block
          class="import-section-item"
          :class="{ 'is-active': activeSection === section }"
          @click="activeSection = section"
        >
          <n-el tag="span" class="import-section-name">{{ labelOf(section) }}</n-el>
          <n-tag
            size="tiny"
            :bordered="false"
            :type="sectionStatusCounts(section).conflict ? 'warning' : 'default'"
          >
            {{ sectionStatusCounts(section).total }}
          </n-tag>
        </n-button>
      </n-el>

      <n-el class="import-content">
        <n-el class="import-toolbar">
          <n-space :size="6">
            <n-button size="tiny" secondary @click="emit('apply-all', 'take')">{{ t('ledgers.importTakeAll') }}</n-button>
            <n-button v-if="!isNew" size="tiny" @click="emit('apply-all', 'drop')">{{ t('ledgers.importDropAll') }}</n-button>
            <n-button size="tiny" @click="emit('reset-suggestions')">{{ t('ledgers.importReset') }}</n-button>
          </n-space>
          <n-space :size="8" align="center">
            <n-input
              v-model:value="keyword"
              size="tiny"
              clearable
              :placeholder="t('ledgers.importSearch')"
              style="width: 140px"
            />
            <n-select
              v-model:value="statusFilter"
              size="tiny"
              style="width: 104px"
              :options="[
                { label: t('ledgers.importFilterAll'), value: 'all' },
                { label: t('ledgers.importStatusConflict'), value: 'conflict' },
                { label: t('ledgers.importTake'), value: 'take' },
                { label: t('ledgers.importStatusRemoved'), value: 'drop' },
              ]"
            />
          </n-space>
        </n-el>

        <n-scrollbar class="import-list">
          <n-el v-if="visibleRows.length === 0" class="import-list-empty">
            <n-empty :description="t('ledgers.importNoItems')" size="small" />
          </n-el>
          <n-el
            v-for="row in visibleRows"
            :key="row.key"
            class="import-row"
            :class="row.classes"
          >
            <n-el class="import-row-head">
              <n-el class="import-row-title">
                <n-tag size="small" :bordered="false" :type="row.statusType">{{ row.statusLabel }}</n-tag>
                <n-el tag="strong" class="import-row-main-title" :title="row.headline.main">{{ row.headline.main }}</n-el>
                <n-el tag="span" v-if="row.headline.meta.length" class="import-row-meta">
                  {{ row.headline.meta.join(' · ') }}
                </n-el>
              </n-el>
              <n-radio-group
                class="import-row-decision"
                :value="row.decision"
                size="small"
                :disabled="loadingPlan"
                @update:value="(v: ImportDecision) => emit('set-decision', activeSection, row.key, v)"
              >
                <n-radio-button v-for="opt in row.options" :key="opt.value" :value="opt.value">
                  {{ opt.label }}
                </n-radio-button>
              </n-radio-group>
            </n-el>
            <n-el v-if="row.headline.note" class="import-row-note" :title="row.headline.note">
              {{ row.headline.note }}
            </n-el>
            <n-el v-if="row.diffs.length" class="import-row-diffs">
              <n-el v-for="d in row.diffs" :key="d.field" class="import-diff-line">
                <n-el tag="span" class="import-diff-label">{{ d.label }}</n-el>
                <n-el tag="span" class="import-diff-before">{{ d.before }}</n-el>
                <n-el tag="span" class="import-diff-arrow">→</n-el>
                <n-el tag="span" class="import-diff-after">{{ d.after }}</n-el>
              </n-el>
            </n-el>
          </n-el>
        </n-scrollbar>
      </n-el>
    </n-el>
  </n-el>
</template>

<style scoped>
.import-plan {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.import-alert {
  flex-shrink: 0;
  font-size: 12px;
}

/* 指标条：单个指标展示 前 → 后 + 差额 */
.import-metrics {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr)) minmax(0, 1.6fr);
  gap: 6px 10px;
  padding: 10px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}
.import-metric-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.import-metric-label {
  display: flex;
  align-items: baseline;
  gap: 4px;
  color: var(--eb-text-tertiary);
  font-size: 11px;
  line-height: 15px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-metric-values {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 0 4px;
  min-width: 0;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.import-metric-before {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}
.import-metric-arrow {
  color: var(--eb-text-tertiary);
  font-size: 11px;
}
.import-metric-after {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 700;
  line-height: 19px;
}
.import-metric-delta {
  flex-shrink: 0;
  font-size: 11px;
  font-style: normal;
  font-weight: 600;
}
.import-metric-delta.is-pos {
  color: var(--eb-success);
}
.import-metric-delta.is-neg {
  color: var(--eb-error);
}

/* 冲突解决工作区 */
.import-workspace {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 136px minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  gap: 12px;
}
.import-sidebar {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
  min-height: 0;
  overflow-y: auto;
}
.import-section-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  width: 100%;
  padding: 6px 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--eb-text);
  cursor: pointer;
  font-size: 12px;
  text-align: left;
  transition: background-color 0.15s ease;
}
.import-section-item:hover {
  background: var(--eb-hover);
}
.import-section-item.is-active {
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-weight: 600;
}
.import-section-item.is-active .n-tag {
  background: var(--eb-primary);
  color: var(--eb-primary-contrast);
}
.import-section-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-content {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.import-toolbar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 6px;
}
.import-list {
  flex: 1;
  min-height: 0;
  padding-right: 4px;
}
.import-list-empty {
  padding: 24px 0;
}

/* 差异行：单行摘要 + 仅变化字段对比 */
.import-row {
  padding: 8px 10px;
  margin-bottom: 6px;
  border: 1px solid var(--eb-border);
  border-left: 3px solid var(--eb-border);
  border-radius: 8px;
  background: var(--eb-surface);
}
.import-row.is-conflict {
  border-left-color: var(--eb-warning);
}
.import-row.is-added {
  border-left-color: var(--eb-primary);
}
.import-row.is-drop .import-row-title,
.import-row.is-drop .import-row-note,
.import-row.is-drop .import-row-diffs,
.import-row.is-skip .import-row-title,
.import-row.is-skip .import-row-note {
  opacity: 0.55;
}
.import-row-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-width: 0;
}
.import-row-title {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
}
.import-row-main-title {
  flex-shrink: 0;
  max-width: 55%;
  overflow: hidden;
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-row-meta {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-row-decision {
  flex-shrink: 0;
}
.import-row-note {
  margin-top: 4px;
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.5;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-row-diffs {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: 6px;
  padding: 6px 8px;
  border-radius: 6px;
  background: var(--eb-surface-soft);
  font-size: 12px;
  line-height: 1.5;
}
.import-diff-line {
  display: flex;
  align-items: baseline;
  gap: 6px;
  flex-wrap: wrap;
  min-width: 0;
}
.import-diff-label {
  flex-shrink: 0;
  color: var(--eb-text-secondary);
  font-weight: 600;
}
.import-diff-before {
  color: var(--eb-error);
  text-decoration: line-through;
  word-break: break-all;
}
.import-diff-arrow {
  color: var(--eb-text-tertiary);
}
.import-diff-after {
  color: var(--eb-success);
  font-weight: 600;
  word-break: break-all;
}

/* 中等宽度：指标 3 列 */
@media (max-width: 820px) {
  .import-metrics {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}

/* 移动端 */
@media (max-width: 640px) {
  .import-plan {
    gap: 8px;
  }
  .import-metrics {
    gap: 6px 8px;
    padding: 8px 10px;
  }
  .import-metric-cell:last-child {
    grid-column: 1 / -1;
  }
  .import-workspace {
    grid-template-columns: 1fr;
    gap: 8px;
  }
  .import-sidebar {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    padding: 4px;
  }
  .import-section-item {
    padding: 5px 6px;
  }
  .import-row {
    padding: 7px 8px;
  }
  .import-row-head {
    flex-wrap: wrap;
    gap: 6px;
  }
  .import-row-title {
    flex-basis: 100%;
  }
  .import-row-decision {
    margin-left: auto;
  }
}
</style>

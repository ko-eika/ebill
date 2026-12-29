<script setup lang="ts">
import { computed, h, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import {
  useDialog,
  useMessage,
  type SelectOption,
  type TreeSelectOption,
  type TreeSelectRenderLabel,
  type TreeSelectRenderTag,
} from 'naive-ui'
import BillFormModal from '@/components/ledger/BillFormModal.vue'
import CategoryMark from '@/components/ledger/CategoryMark.vue'
import AttachmentPreviewModal from '@/components/ledger/AttachmentPreviewModal.vue'
import TimelineAttachments from '@/components/ledger/TimelineAttachments.vue'
import LedgerStatsPanel from '@/components/ledger/LedgerStatsPanel.vue'
import { PlusIcon } from '@/components/icons'
import { getApiErrorMessage } from '@/api/http'
import { NGAvatarGroup } from 'naive-ui/generic'
import {
  billCategoryShares,
  billHasUnpaid,
  billPaymentStatus,
  billUnpaidCents,
  categoryOf,
  categoryPath,
  categorySubtreeIds,
  memberOf,
  permissionsFor,
  type Bill,
  type BillAttachment,
  type Ledger,
} from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import {
  memberAvatarDropdownOptions,
  memberAvatarOptions,
} from '@/utils/avatar'
import { formatMoney, todayISO } from '@/utils/format'

const { t, locale } = useI18n()
const route = useRoute()
const auth = useAuthStore()
const store = useLedgerStore()
const dialog = useDialog()
const message = useMessage()

const ledger = computed(() => store.getLedger(String(route.params.id ?? '')))
const permissions = computed(() =>
  permissionsFor(ledger.value, auth.user?.id),
)

const keyword = ref('')
const categoryFilter = ref<string | null>(null)
const payerFilter = ref<string | null>(null)

const showForm = ref(false)
const editing = ref<Bill | null>(null)
const previewVisible = ref(false)
const previewAttachment = ref<BillAttachment | null>(null)

function openAttachmentPreview(attachment: BillAttachment) {
  if (attachment.type.startsWith('image/')) return
  previewAttachment.value = attachment
  previewVisible.value = true
}

const UNPAID_FILTER = '__unpaid__'

interface CategoryTreeOption extends TreeSelectOption {
  key: string
  label: string
  children?: CategoryTreeOption[]
}

const categoryTreeOptions = computed<CategoryTreeOption[]>(() => {
  const data = ledger.value as Ledger | undefined
  if (!data) return []
  const build = (parentId: string | null): CategoryTreeOption[] =>
    data.categories
      .filter((category) => category.parentId === parentId)
      .map((category) => {
        const children = build(category.id)
        return {
          key: category.id,
          label: category.name,
          ...(children.length > 0 ? { children } : {}),
        }
      })
  return build(null)
})

function renderCategoryOption(option: TreeSelectOption, size: number) {
  const category = ledger.value?.categories.find((c) => c.id === option.key)
  return h(
    'span',
    {
      class: 'cat-option',
      style: { display: 'inline-flex', alignItems: 'center', gap: '6px', minWidth: 0 },
    },
    [
      h(CategoryMark, {
        icon: category?.icon ?? '',
        color: category?.color ?? 'var(--eb-text-tertiary)',
        size,
      }),
      h(
        'span',
        {
          style: {
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          },
        },
        String(option.label ?? ''),
      ),
    ],
  )
}

const renderCategoryTreeLabel: TreeSelectRenderLabel = ({ option }) =>
  renderCategoryOption(option, 18)

const renderCategoryTag: TreeSelectRenderTag = ({ option }) =>
  renderCategoryOption(option, 16)

const payerOptions = computed<SelectOption[]>(() => {
  const data = ledger.value
  if (!data) return []
  return [
    { label: t('bills.filterUnpaid'), value: UNPAID_FILTER },
    ...data.members.map((m) => ({ label: m.name, value: m.id })),
  ]
})

const todayDate = computed(() => todayISO())

const filteredBills = computed<Bill[]>(() => {
  const data = ledger.value
  if (!data) return []
  const kw = keyword.value.trim().toLowerCase()
  return data.bills
    .filter((bill) => {
      if (categoryFilter.value) {
        const allowed = new Set(
          categorySubtreeIds(data, categoryFilter.value),
        )
        if (!bill.paymentDetails.some((detail) => allowed.has(detail.categoryId))) {
          return false
        }
      }
      if (payerFilter.value === UNPAID_FILTER) {
        if (!billHasUnpaid(bill)) return false
      } else if (
        payerFilter.value !== null &&
        !bill.paymentDetails.some((detail) => detail.memberId === payerFilter.value)
      ) {
        return false
      }
      if (kw) {
        const haystack = `${bill.title}\n${bill.note}`.toLowerCase()
        if (!haystack.includes(kw)) return false
      }
      return true
    })
    .sort((a, b) => {
      if (a.date !== b.date) return a.date < b.date ? 1 : -1
      return b.createdAt - a.createdAt
    })
})

interface DayGroup {
  date: string
  bills: Bill[]
  total: number
}

/** 按日期分组（日期倒序，同一天账目卡片并排展示） */
const groupedBills = computed<DayGroup[]>(() => {
  const groups: DayGroup[] = []
  for (const bill of filteredBills.value) {
    const last = groups[groups.length - 1]
    if (last && last.date === bill.date) {
      last.bills.push(bill)
      last.total = Math.round((last.total + bill.amount) * 100) / 100
    } else {
      groups.push({ date: bill.date, bills: [bill], total: bill.amount })
    }
  }
  const today = todayDate.value
  if (!groups.some((group) => group.date === today)) {
    groups.push({ date: today, bills: [], total: 0 })
  }
  return groups.sort((a, b) => (a.date === b.date ? 0 : a.date < b.date ? 1 : -1))
})

type DayStatus = 'default' | 'warning' | 'success'

/** 当日付款状态：全部未付款=default，部分未付款=warning，全部已付款=success */
function dayStatus(group: DayGroup): DayStatus {
  if (group.bills.length === 0) return 'default'
  const statuses = group.bills.map((bill) => billPaymentStatus(bill))
  if (statuses.every((status) => status === 'paid')) return 'success'
  if (statuses.every((status) => status === 'unpaid')) return 'default'
  return 'warning'
}

const ZH_WEEKDAYS = ['星期日', '星期一', '星期二', '星期三', '星期四', '星期五', '星期六']

function formatGroupDate(date: string): string {
  const parts = date.split('-').map(Number)
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return date
  const [year, month, day] = parts
  const value = new Date(year!, month! - 1, day!)
  if (locale.value === 'zh-CN') {
    return `${year}年${month}月${day}日 ${ZH_WEEKDAYS[value.getDay()] ?? ''}`
  }
  return new Intl.DateTimeFormat(locale.value, {
    year: 'numeric',
    month: 'long',
    day: 'numeric',
    weekday: 'long',
  }).format(value)
}

const hasFilter = computed(
  () =>
    keyword.value.trim().length > 0 ||
    categoryFilter.value !== null ||
    payerFilter.value !== null,
)

function clearFilters() {
  keyword.value = ''
  categoryFilter.value = null
  payerFilter.value = null
}

function memberName(memberId: string | null): string {
  if (!ledger.value) return '—'
  return memberOf(ledger.value, memberId)?.name ?? '—'
}

/** 付款摘要：已付款明细展示「成员（付款时间）」，未付款明细汇总金额 */
function payerSummary(bill: Bill): string {
  const parts = bill.paymentDetails
    .filter((detail) => detail.memberId !== null)
    .map((detail) => {
      const name = memberName(detail.memberId)
      return detail.paidAt ? `${name}（${detail.paidAt}）` : name
    })
  const unpaidCents = billUnpaidCents(bill)
  if (unpaidCents > 0) {
    parts.push(t('bills.unpaidAmount', { amount: formatMoney(unpaidCents / 100) }))
  }
  return parts.join('、') || '—'
}

function isEqualSplit(bill: Bill): boolean {
  const details = bill.bearerDetails
  if (details.length <= 1) return true
  const total = details.reduce((sum, detail) => sum + detail.amount, 0)
  const avg = total / details.length
  return details.every((detail) => Math.abs(detail.amount - avg) < 0.005)
}

function splitLabel(bill: Bill): string {
  if (bill.bearerDetails.length <= 1) return ''
  if (!isEqualSplit(bill)) return t('bills.splitByRatio')
  return t('bills.splitPerPerson', {
    amount: formatMoney(
      Math.round((bill.amount / bill.bearerDetails.length) * 100) / 100,
    ),
  })
}

/** 承担明细（悬停提示）：每人比例与分摊金额 */
function bearerTitle(bill: Bill): string {
  if (bill.bearerDetails.length <= 1) return ''
  return bill.bearerDetails
    .map((detail) => {
      const pct =
        bill.amount > 0
          ? Math.round((detail.amount / bill.amount) * 1000) / 10
          : 0
      return `${memberName(detail.memberId)} ${pct}% · ${formatMoney(detail.amount)}`
    })
    .join('\n')
}

function bearerAvatarOptions(bill: Bill) {
  return memberAvatarOptions(
    bill.bearerDetails.map((detail) => ({
      id: detail.memberId,
      name: memberName(detail.memberId),
    })),
  )
}

function billCategoryTags(bill: Bill) {
  if (!ledger.value) return []
  return billCategoryShares(bill).map((share) => ({
    ...share,
    category: categoryOf(ledger.value!, share.categoryId),
    path: categoryPath(ledger.value!, share.categoryId),
  }))
}

function openCreate() {
  if (!permissions.value.canWrite) return
  editing.value = null
  showForm.value = true
}

function openEdit(bill: Bill) {
  if (!permissions.value.canWrite) return
  editing.value = bill
  showForm.value = true
}

function confirmDelete(bill: Bill) {
  if (!ledger.value || !permissions.value.canWrite) return
  dialog.warning({
    title: t('bills.delete'),
    content: t('bills.confirmDelete', { title: bill.title }),
    positiveText: t('bills.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      if (!ledger.value) return
      try {
        await store.deleteBill(ledger.value.id, bill.id)
        message.success(t('bills.msgDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('common.errRequest')))
      }
    },
  })
}
</script>

<template>
  <n-el v-if="ledger" class="bills-tab">
    <!-- 统计信息（原独立统计页签内容，放在账目列表上方） -->
    <LedgerStatsPanel :ledger="ledger" />

    <!-- 搜索与筛选 -->
    <n-flex
      v-if="ledger.bills.length > 0"
      class="toolbar"
      align="center"
      :size="10"
      wrap
    >
      <n-input
        v-model:value="keyword"
        class="search"
        clearable
        :placeholder="t('bills.searchPh')"
      />
      <n-tree-select
        :value="categoryFilter"
        class="filter filter-cat"
        clearable
        :options="categoryTreeOptions"
        :render-label="renderCategoryTreeLabel"
        :render-tag="renderCategoryTag"
        :show-path="false"
        :default-expand-all="true"
        :placeholder="t('bills.filterCategory')"
        @update:value="(v: string | number | null) => (categoryFilter = v == null ? null : String(v))"
      />
      <n-select
        v-model:value="payerFilter"
        class="filter"
        clearable
        :options="payerOptions"
        :placeholder="t('bills.filterPayer')"
      />
      <n-button v-if="hasFilter" text type="primary" size="small" @click="clearFilters">
        {{ t('bills.clearFilter') }}
      </n-button>
    </n-flex>

    <!-- 账目时间线：按日期分组，同一天账目卡片水平并排、可换行；始终保留今天节点与记账占位 -->
    <n-card
      :bordered="true"
      class="timeline-card"
      content-style="padding: 0;"
    >
      <n-el class="timeline-scroll">
      <n-text
        v-if="hasFilter && filteredBills.length === 0"
        depth="3"
        class="filter-empty"
      >
        {{ t('bills.emptyFiltered') }}
      </n-text>

      <n-timeline class="bill-timeline">
        <n-timeline-item
          v-for="group in groupedBills"
          :key="group.date"
          :type="dayStatus(group)"
        >
          <template #header>
            <n-el class="day-head">
              <n-el class="day-title-line">
                <n-el tag="span" class="day-date">{{
                  formatGroupDate(group.date)
                }}</n-el>
                <n-tag
                  size="small"
                  round
                  :bordered="false"
                  :type="dayStatus(group)"
                >
                  <n-el class="day-stats">
                    <n-el tag="span">
                      {{ t('bills.dayCount', { n: group.bills.length }) }}
                    </n-el>
                    <n-el tag="span" class="day-stats-sep">·</n-el>
                    <n-el tag="span">{{ t('bills.dayTotal') }}</n-el>
                    <n-el tag="strong" class="day-total-amount">
                      {{ formatMoney(group.total) }}
                    </n-el>
                  </n-el>
                </n-tag>
              </n-el>
            </n-el>
          </template>

          <n-flex class="day-bills" wrap :size="12">
            <n-card
              v-for="bill in group.bills"
              :key="bill.id"
              class="bill-card"
              :class="{ 'is-unpaid': billHasUnpaid(bill) }"
              :bordered="true"
              size="small"
              content-style="display: flex; flex-direction: column; gap: 8px; padding: 14px 14px 12px;"
            >
              <n-el class="bill-card-head">
                <n-el class="bill-title-line">
                  <n-el tag="span" class="bill-title">{{ bill.title }}</n-el>
                </n-el>
                <n-el tag="span" class="bill-amount">
                  {{ formatMoney(bill.amount) }}
                </n-el>
              </n-el>

              <n-flex class="bill-tags" align="center" :size="6" wrap>
                <n-tag
                  v-for="tag in billCategoryTags(bill)"
                  :key="tag.categoryId"
                  size="small"
                  round
                  :bordered="false"
                  :title="`${tag.path} · ${formatMoney(tag.amount)}`"
                >
                  <n-el class="bill-cat-tag">
                    <CategoryMark
                      :icon="tag.category?.icon ?? ''"
                      :color="tag.category?.color ?? 'var(--eb-text-tertiary)'"
                      :size="14"
                    />
                    <n-el tag="span">{{ tag.category?.name ?? '—' }}</n-el>
                  </n-el>
                </n-tag>
                <n-tag
                  v-if="billPaymentStatus(bill) === 'partial'"
                  size="small"
                  round
                  type="warning"
                  :bordered="false"
                >
                  {{ t('bills.partialUnpaid') }}
                </n-tag>
                <n-tag
                  v-else-if="billPaymentStatus(bill) === 'unpaid'"
                  size="small"
                  round
                  type="warning"
                  :bordered="false"
                >
                  {{ t('bills.unpaid') }}
                </n-tag>
              </n-flex>

              <n-el class="bill-sub">
                <n-el tag="span">
                  {{ t('bills.paymentDetailsLabel') }}：{{ payerSummary(bill) }}
                </n-el>
                <template
                  v-if="
                    !bill.paymentDetails.some(
                      (detail) => detail.memberId === bill.createdBy,
                    )
                  "
                >
                  <n-el tag="span" class="sep">·</n-el>
                  <n-el tag="span">{{
                    t('bills.recordBy', { name: memberName(bill.createdBy) })
                  }}</n-el>
                </template>
              </n-el>

              <n-el v-if="bill.note" tag="p" class="bill-note">{{ bill.note }}</n-el>

              <TimelineAttachments
                v-if="bill.attachments.length"
                :attachments="bill.attachments"
                @preview="openAttachmentPreview"
              />

              <n-el class="bill-card-foot">
                <n-el class="bill-bearers">
                  <n-g-avatar-group
                    class="bearer-avatars"
                    :options="bearerAvatarOptions(bill)"
                    :max="4"
                    :size="20"
                    :theme-overrides="{ gap: '-5px' }"
                  >
                    <template #avatar="{ option }">
                      <n-tooltip>
                        <template #trigger>
                          <n-avatar round class="tiny-avatar">
                            {{ option.letter }}
                          </n-avatar>
                        </template>
                        {{ option.name }}
                      </n-tooltip>
                    </template>
                    <template #rest="{ options: restOptions, rest }">
                      <n-el tag="span" class="bearer-rest">
                        <n-dropdown
                          :options="memberAvatarDropdownOptions(restOptions)"
                          placement="top"
                        >
                          <n-avatar round class="tiny-avatar tiny-more">
                            +{{ rest }}
                          </n-avatar>
                        </n-dropdown>
                      </n-el>
                    </template>
                  </n-g-avatar-group>
                  <n-el
                    v-if="splitLabel(bill)"
                    tag="span"
                    class="split"
                    :title="bearerTitle(bill)"
                  >
                    {{ splitLabel(bill) }}
                  </n-el>
                </n-el>
                <n-el v-if="permissions.canWrite" class="row-actions">
                  <n-button quaternary size="tiny" @click="openEdit(bill)">
                    {{ t('common.edit') }}
                  </n-button>
                  <n-button
                    quaternary
                    size="tiny"
                    type="error"
                    @click="confirmDelete(bill)"
                  >
                    {{ t('common.delete') }}
                  </n-button>
                </n-el>
              </n-el>
            </n-card>

            <n-card
              v-if="group.date === todayDate && permissions.canWrite"
              class="bill-add-card"
              :bordered="true"
              content-style="display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 16px;"
              role="button"
              tabindex="0"
              :aria-label="t('ledger.addBill')"
              @click="openCreate"
              @keydown.enter="openCreate"
            >
              <n-el class="bill-add-icon"><PlusIcon :size="20" /></n-el>
              <n-el tag="strong" class="bill-add-title">
                {{ t('ledger.addBill') }}
              </n-el>
              <n-el tag="span" class="bill-add-hint">
                {{ t('bills.emptyHint') }}
              </n-el>
            </n-card>
          </n-flex>
        </n-timeline-item>
      </n-timeline>
      </n-el>
    </n-card>

    <BillFormModal
      v-model:show="showForm"
      :ledger="ledger"
      :bill="editing"
    />
    <AttachmentPreviewModal
      v-model:show="previewVisible"
      :attachment="previewAttachment"
    />
  </n-el>
</template>

<style scoped>
.bills-tab {
  display: grid;
  gap: 14px;
}

.timeline-scroll {
  padding: 18px 20px 6px;
}

/* 桌面端：固定统计与筛选栏，仅账目时间线区域滚动 */
@media (min-width: 1366px) {
  .bills-tab {
    display: flex;
    flex-direction: column;
    flex: 1;
    height: 100%;
    min-height: 0;
  }

  .bills-tab > :not(.timeline-card) {
    flex-shrink: 0;
  }

  .timeline-card {
    flex: 1 1 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .timeline-card :deep(.n-card-content) {
    flex: 1;
    min-height: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .timeline-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--eb-border) transparent;
  }
}

.filter-empty {
  display: block;
  margin: 0 0 12px;
  font-size: 12px;
}

/* 工具栏 */
.toolbar {
  display: flex;
}

.search {
  flex: 1 1 220px;
  min-width: 200px;
}

.filter {
  width: 150px;
}

.filter-cat {
  width: 170px;
}

/* 账目时间线 */
.timeline-card {
  border-radius: 14px;
}

.bill-timeline {
  width: 100%;
}

.bill-timeline :deep(.n-timeline-item) {
  padding-bottom: 22px;
}

.bill-timeline :deep(.n-timeline-item:last-child) {
  padding-bottom: 14px;
}

.bill-timeline :deep(.n-timeline-item-content__title) {
  margin: 0 0 10px;
  width: 100%;
}

.bill-timeline :deep(.n-timeline-item-content__meta) {
  display: none;
}

.bill-timeline :deep(.n-timeline-item-timeline__circle) {
  background: var(--day-color, var(--eb-text-tertiary));
  border-color: var(--day-color, var(--eb-text-tertiary));
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--day-color, var(--eb-text-tertiary)) 22%, transparent);
}

.bill-timeline :deep(.n-timeline-item--default-type .n-timeline-item-timeline__circle) {
  --day-color: var(--eb-text-tertiary);
}

.bill-timeline :deep(.n-timeline-item--warning-type .n-timeline-item-timeline__circle) {
  --day-color: var(--eb-warning);
}

.bill-timeline :deep(.n-timeline-item--success-type .n-timeline-item-timeline__circle) {
  --day-color: var(--eb-success);
}

.day-head {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 10px;
  flex-wrap: wrap;
  width: 100%;
}

.day-title-line {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}

.day-date {
  margin-right: 2px;
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.4;
}

.day-stats {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
}

.day-stats-sep {
  opacity: 0.55;
}

.day-total-amount {
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}

.day-bills {
  width: 100%;
}

/* 单笔账目卡片：同一天水平并排，超出自动换行 */
.bill-card {
  flex: 1 1 280px;
  max-width: 420px;
  min-width: 0;
  border-radius: 12px;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.bill-card:hover {
  border-color: color-mix(in srgb, var(--eb-text-tertiary) 35%, var(--eb-border));
  box-shadow: 0 6px 18px var(--eb-shadow);
}

.bill-card.is-unpaid {
  border-style: dashed;
}

/* 今天节点内的记账占位卡片 */
.bill-add-card {
  flex: 1 1 280px;
  max-width: 420px;
  min-width: 0;
  min-height: 132px;
  border-style: dashed;
  border-color: var(--eb-border);
  border-radius: 12px;
  background: color-mix(in srgb, var(--eb-surface) 72%, transparent);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background-color 0.15s ease,
    box-shadow 0.15s ease;
}

.bill-add-card:hover,
.bill-add-card:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  outline: none;
}

.bill-add-icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: 1px dashed color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  border-radius: 12px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.bill-add-title {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
}

.bill-add-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.bill-card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
}

.bill-title-line {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
}

.bill-cat-dot {
  display: block;
  width: 10px;
  height: 10px;
  border-radius: 3px;
  flex-shrink: 0;
}

.bill-title {
  font-size: 15px;
  font-weight: 600;
  line-height: 1.4;
  word-break: break-word;
}

.bill-amount {
  flex-shrink: 0;
  font-size: 17px;
  font-weight: 700;
  line-height: 1.4;
  letter-spacing: -0.01em;
  font-variant-numeric: tabular-nums;
}

.bill-tags {
  margin-top: -2px;
}

.bill-sub {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  line-height: 1.5;
}

.sep {
  color: var(--eb-text-tertiary);
}

.bill-note {
  margin: 0;
  padding: 8px 10px;
  border-left: 2px solid var(--eb-border);
  border-radius: 0 8px 8px 0;
  background: var(--eb-surface-soft);
  color: var(--eb-text-strong);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-line;
  word-break: break-word;
}

.bill-cat-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.bill-card-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--eb-border-soft);
}

.bill-bearers {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: var(--eb-text-tertiary);
  font-size: 11px;
}

.bearer-avatars {
  flex-shrink: 0;
}

.bearer-rest {
  display: inline-flex;
}

.tiny-avatar {
  border: 1.5px solid var(--eb-surface);
  background-color: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 10px;
  font-weight: 600;
}

.tiny-more {
  font-size: 9px;
}

.split {
  white-space: nowrap;
}

.cat-option {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.cat-dot {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  flex-shrink: 0;
}

@media (max-width: 640px) {
  .bill-card,
  .bill-add-card {
    flex-basis: 100%;
    max-width: none;
  }

  .filter {
    flex: 1 1 140px;
    width: auto;
  }
}
</style>

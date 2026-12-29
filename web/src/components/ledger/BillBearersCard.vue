<script setup lang="ts">
import { computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import type { SelectOption } from 'naive-ui'
import { MinusIcon, PlusIcon } from '@/components/icons'
import { memberOf, type Ledger } from '@/mock/ledgers'
import { formatMoney } from '@/utils/format'
import {
  applyPercentsToAmounts,
  normalizeRows,
  percentToAmount,
  splitEvenlyPercents,
  sumAmountCents,
  sumPercentCents,
  type BearerRow,
} from '@/utils/share'

const props = defineProps<{
  ledger: Ledger
  billAmount: number | null
  payerIds: string[]
}>()

const bearers = defineModel<BearerRow[]>({ required: true })

const { t } = useI18n()

// ---- 承担明细 ----

const bearerPercentSumCents = computed(() => sumPercentCents(bearers.value))
const bearerPercentText = computed(() => (bearerPercentSumCents.value / 100).toFixed(2))
const bearerAmountCents = computed(() => sumAmountCents(bearers.value))
const bearerAmountText = computed(() => formatMoney(bearerAmountCents.value / 100))
const billAmountCents = computed(() =>
  props.billAmount != null ? Math.round(props.billAmount * 100) : 0,
)
const bearerSumValid = computed(
  () => billAmountCents.value > 0 && bearerAmountCents.value === billAmountCents.value,
)

const bearerNames = computed<string[]>(() =>
  bearers.value
    .map((bearer) => memberOf(props.ledger, bearer.memberId)?.name)
    .filter((name): name is string => !!name),
)

const hasPaidPayer = computed(() => props.payerIds.length > 0)

function updateBearerPercent(row: BearerRow, percent: number | null) {
  row.percent = percent
  row.amount = percentToAmount(props.billAmount, percent)
}

function updateBearerAmount(row: BearerRow, amount: number | null) {
  row.amount = amount
  const total = props.billAmount ?? 0
  if (amount == null) {
    row.percent = null
    return
  }
  if (total <= 0) return
  row.percent = Math.round((amount / total) * 10000) / 100
}

function shareMemberOptions(rows: BearerRow[], currentMemberId: string): SelectOption[] {
  const used = new Set(
    rows.filter((row) => row.memberId !== currentMemberId).map((row) => row.memberId),
  )
  return props.ledger.members
    .filter((m) => !used.has(m.id))
    .map((m) => ({ label: m.name, value: m.id }))
}

function changeBearerMember(rows: BearerRow[], row: BearerRow, memberId: string | number) {
  const id = String(memberId)
  if (!id || id === row.memberId) return
  if (rows.some((item) => item !== row && item.memberId === id)) return
  row.memberId = id
}

function createBearerRow(insertIndex: number): BearerRow {
  void insertIndex
  const next = props.ledger.members.find(
    (m) => !bearers.value.some((row) => row.memberId === m.id),
  )
  const count = bearers.value.length
  const sum = bearerPercentSumCents.value
  const percent = count > 0 && sum > 0 ? sum / 100 / count : 100
  return {
    amount: percentToAmount(props.billAmount, percent),
    percent,
    memberId: next?.id ?? '',
  }
}

function normalizeBearerRows() {
  if (bearers.value.length === 0) return
  const sum = sumPercentCents(bearers.value)
  if (sum > 0 && Math.abs(sum - 10000) > 10) {
    bearers.value = applyPercentsToAmounts(
      normalizeRows(
        bearers.value.map((row) => ({ ...row, percent: row.percent ?? 0 })),
      ),
      props.billAmount,
    )
  }
}

function splitBearersEvenly() {
  const percents = splitEvenlyPercents(bearers.value.length)
  bearers.value = applyPercentsToAmounts(
    bearers.value.map((row, index) => ({
      ...row,
      percent: percents[index] ?? null,
    })),
    props.billAmount,
  )
}

function selectAllBearers() {
  const percents = splitEvenlyPercents(props.ledger.members.length)
  bearers.value = props.ledger.members.map((member, index) => {
    const percent = percents[index] ?? 100
    return {
      amount: percentToAmount(props.billAmount, percent),
      percent,
      memberId: member.id,
    }
  })
  // 确保金额合计精确等于账目总额
  bearers.value = applyPercentsToAmounts(bearers.value, props.billAmount)
}

function selectPayerBearer() {
  const payerIds = props.payerIds
  if (payerIds.length === 0) return
  const percents = splitEvenlyPercents(payerIds.length)
  bearers.value = applyPercentsToAmounts(
    payerIds.map((memberId, index) => ({
      amount: null as number | null,
      percent: percents[index] ?? 100,
      memberId,
    })),
    props.billAmount,
  )
}

// 账目金额变化时：承担明细按现有比例重算金额
watch(
  () => props.billAmount,
  (amount) => {
    if (bearers.value.length > 0) {
      bearers.value = applyPercentsToAmounts(bearers.value, amount)
    }
  },
)

// 新增 / 移除 / 更换承担人后：按现有比例权重自动归一化到 100%，并重算金额
watch(
  () => [bearers.value.length, ...bearers.value.map((row) => row.memberId)],
  () => normalizeBearerRows(),
)
</script>

<template>
  <n-card
    size="small"
    class="share-card bearers-card"
    content-style="padding: 8px 16px 10px;"
  >
    <template #header>
      <n-flex class="share-card-label" align="center" :size="10" wrap>
        <n-el tag="span">{{ t('bills.bearerDetails') }}</n-el>
        <n-button text type="primary" size="tiny" @click="selectAllBearers">
          {{ t('bills.bearerAll') }}
        </n-button>
        <n-button
          text
          type="primary"
          size="tiny"
          :disabled="!hasPaidPayer"
          @click="selectPayerBearer"
        >
          {{ t('bills.bearerPayerOnly') }}
        </n-button>
      </n-flex>
    </template>
    <template #header-extra>
      <n-button
        text
        type="primary"
        size="tiny"
        :disabled="bearers.length < 2"
        @click="splitBearersEvenly"
      >
        {{ t('bills.shareEven') }}
      </n-button>
    </template>

    <n-el class="share-editor">
      <n-el class="share-head">
        <n-el tag="span">{{ t('bills.bearerDetailAmount') }}</n-el>
        <n-el tag="span">{{ t('bills.bearerDetailRatio') }}</n-el>
        <n-el tag="span">{{ t('bills.bearerDetailMember') }}</n-el>
      </n-el>
      <n-el class="share-scroll-wrap">
        <n-scrollbar style="height: 120px">
          <n-dynamic-input
            v-model:value="bearers"
            class="share-dynamic"
            :min="1"
            :max="ledger.members.length"
            :on-create="createBearerRow"
          >
            <template #default="{ value }">
              <n-el class="share-row">
                <n-input-number
                  :value="value.amount"
                  class="share-amount-input"
                  :min="0"
                  :precision="2"
                  :show-button="false"
                  placeholder="0.00"
                  @update:value="(v: number | null) => updateBearerAmount(value, v)"
                >
                  <template #prefix>¥</template>
                </n-input-number>
                <n-input-number
                  :value="value.percent"
                  class="share-ratio-input"
                  :min="0"
                  :max="100"
                  :precision="2"
                  :step="1"
                  :show-button="true"
                  placeholder="0"
                  @update:value="(v: number | null) => updateBearerPercent(value, v)"
                >
                  <template #suffix>%</template>
                </n-input-number>
                <n-select
                  :value="value.memberId"
                  class="share-member-select"
                  :options="shareMemberOptions(bearers, value.memberId)"
                  @update:value="(id: string | number) => changeBearerMember(bearers, value, id)"
                />
              </n-el>
            </template>
            <template #action="{ index, create, remove }">
              <n-el class="share-actions">
                <n-button
                  circle
                  size="small"
                  :disabled="bearers.length <= 1"
                  :title="t('bills.removeBearer')"
                  :aria-label="t('bills.removeBearer')"
                  @click="remove(index)"
                >
                  <template #icon><MinusIcon :size="14" /></template>
                </n-button>
                <n-button
                  circle
                  size="small"
                  :disabled="bearers.length >= ledger.members.length"
                  :title="t('bills.addBearer')"
                  :aria-label="t('bills.addBearer')"
                  @click="create(index)"
                >
                  <template #icon><PlusIcon :size="14" /></template>
                </n-button>
              </n-el>
            </template>
          </n-dynamic-input>
        </n-scrollbar>
      </n-el>
    </n-el>

    <template #footer>
      <n-flex class="share-footer" align="center" justify="space-between" :size="8" wrap>
        <n-text depth="3" class="hint-text">
          <template v-if="bearers.length > 1">
            {{ t('bills.bearersHintAll', { n: bearers.length }) }}
          </template>
          <template v-else-if="bearers.length === 1">
            {{ t('bills.bearersHintSelf', { name: bearerNames[0] ?? '' }) }}
          </template>
        </n-text>
        <n-el
          tag="span"
          class="share-sum"
          :class="{ 'is-error': !bearerSumValid }"
        >
          {{
            t('bills.amountShareSum', {
              amount: bearerAmountText,
              percent: bearerPercentText,
            })
          }}
        </n-el>
      </n-flex>
    </template>
  </n-card>
</template>

<style scoped>
.share-card {
  border-radius: 14px;
  width: 100%;
}

.share-card :deep(.n-card-header) {
  padding: 8px 16px;
}

.share-card :deep(.n-card__footer) {
  padding: 6px 16px;
  border-top: 1px solid var(--eb-border-soft);
}

.share-card-label {
  font-size: 14px;
  font-weight: 500;
  width: 100%;
}

.hint-text {
  font-size: 12px;
}

.share-scroll-wrap {
  width: 100%;
}

.share-scroll-wrap :deep(.n-scrollbar-content) {
  padding-right: 6px;
}

.share-editor {
  display: grid;
  gap: 8px;
  width: 100%;
}

.share-head {
  display: grid;
  align-items: center;
  padding: 0 74px 0 0;
  color: var(--eb-text-tertiary);
  font-size: 11px;
}

.share-head span:nth-child(1),
.share-head span:nth-child(2) {
  text-align: right;
  padding-right: 6px;
}

.bearers-card .share-head,
.bearers-card .share-row {
  grid-template-columns: 118px 140px minmax(0, 1fr);
  gap: 10px;
}

.share-actions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: 12px;
  align-self: center;
  flex-shrink: 0;
}

.share-row {
  flex: 1;
  min-width: 0;
  display: grid;
  align-items: center;
}

.share-member-select {
  width: 100%;
}

.share-amount-input,
.share-ratio-input {
  width: 100%;
}

.share-footer {
  width: 100%;
}

.share-sum {
  color: var(--eb-text-tertiary);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.share-sum.is-error {
  color: var(--eb-error);
  font-weight: 600;
}

.share-dynamic :deep(.n-dynamic-input-item) {
  align-items: center;
  margin-bottom: 8px;
}

.share-dynamic :deep(.n-dynamic-input-item:last-child) {
  margin-bottom: 0;
}

.share-dynamic :deep(.n-dynamic-input-item__action) {
  align-self: center;
}

@media (max-width: 760px) {
  .share-head {
    display: none;
  }

  .share-dynamic :deep(.n-dynamic-input-item) {
    flex-direction: column;
    align-items: stretch;
  }

  .bearers-card .share-scroll-wrap :deep(.n-scrollbar) {
    height: 168px !important;
  }

  .bearers-card .share-row {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    width: 100%;
  }

  .bearers-card .share-member-select {
    grid-column: 1 / -1;
  }

  .share-actions {
    margin-left: 0;
    margin-top: 2px;
    align-self: flex-end;
  }
}
</style>

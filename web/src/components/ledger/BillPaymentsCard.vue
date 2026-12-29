<script setup lang="ts">
import { computed, h, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import type {
  SelectOption,
  TreeSelectOption,
  TreeSelectRenderLabel,
  TreeSelectRenderTag,
} from 'naive-ui'
import CategoryMark from './CategoryMark.vue'
import { MinusIcon, PlusIcon } from '@/components/icons'
import { nowDateTime, type Ledger } from '@/mock/ledgers'
import { formatMoney } from '@/utils/format'
import { sumAmountCents, type PaymentRow } from '@/utils/share'

const props = defineProps<{
  ledger: Ledger
  billAmount: number | null
  userId: string | null
}>()

const payments = defineModel<PaymentRow[]>({ required: true })

const { t } = useI18n()

// ---- 下拉选项 ----

interface CategoryTreeOption extends TreeSelectOption {
  key: string
  label: string
  children?: CategoryTreeOption[]
}

function buildCategoryTreeOptions(): CategoryTreeOption[] {
  const build = (parentId: string | null): CategoryTreeOption[] =>
    props.ledger.categories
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
}

const categoryTreeOptions = computed<CategoryTreeOption[]>(() =>
  buildCategoryTreeOptions(),
)

const allMemberOptions = computed<SelectOption[]>(() =>
  props.ledger.members.map((m) => ({ label: m.name, value: m.id })),
)

function renderCategoryOption(option: TreeSelectOption, size: number) {
  const category = props.ledger.categories.find((c) => c.id === option.key)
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

// ---- 付款明细 ----

const paymentAmountCents = computed(() => sumAmountCents(payments.value))
const paymentAmountText = computed(() => formatMoney(paymentAmountCents.value / 100))
const billAmountCents = computed(() =>
  props.billAmount != null ? Math.round(props.billAmount * 100) : 0,
)
const paymentSumValid = computed(
  () =>
    billAmountCents.value > 0 &&
    paymentAmountCents.value === billAmountCents.value,
)
const paidPaymentCount = computed(
  () => payments.value.filter((row) => row.memberId !== null).length,
)

function updatePaymentAmount(row: PaymentRow, amount: number | null) {
  row.amount = amount
}

function updatePaymentMember(row: PaymentRow, id: string | number | null) {
  row.memberId = id == null || id === '' ? null : String(id)
  if (row.memberId) {
    if (!row.paidAt) row.paidAt = nowDateTime()
  } else {
    row.paidAt = null
  }
}

function createPaymentRow(insertIndex: number): PaymentRow {
  void insertIndex
  const me = props.ledger.members.find((m) => m.userId === props.userId)
  const last = payments.value[payments.value.length - 1]
  const memberId = last?.memberId ?? me?.id ?? null
  return {
    amount: null,
    categoryId: last?.categoryId ?? null,
    memberId,
    paidAt: memberId ? nowDateTime() : null,
  }
}

/** 均分总额到各付款明细（按分取整，余数从第一行开始 +1 分） */
function splitPaymentsEvenly() {
  const totalCents = props.billAmount != null ? Math.round(props.billAmount * 100) : 0
  if (totalCents <= 0 || payments.value.length === 0) return
  const base = Math.floor(totalCents / payments.value.length)
  const remainder = totalCents - base * payments.value.length
  payments.value = payments.value.map((row, index) => ({
    ...row,
    amount: (base + (index < remainder ? 1 : 0)) / 100,
  }))
}

// 账目金额变化时：单条付款明细直接同步金额
watch(
  () => props.billAmount,
  (amount) => {
    if (payments.value.length === 1) {
      payments.value[0]!.amount = amount
    }
  },
)
</script>

<template>
  <n-card
    size="small"
    class="share-card payments-card"
    content-style="padding: 8px 16px 10px;"
  >
    <template #header>
      <n-flex class="share-card-label" align="center" :size="10" wrap>
        <n-el tag="span">{{ t('bills.paymentDetails') }}</n-el>
      </n-flex>
    </template>
    <template #header-extra>
      <n-button
        text
        type="primary"
        size="tiny"
        :disabled="payments.length < 2"
        @click="splitPaymentsEvenly"
      >
        {{ t('bills.shareEven') }}
      </n-button>
    </template>

    <n-el class="share-editor">
      <n-el class="share-head payer-head">
        <n-el tag="span">{{ t('bills.paymentDetailAmount') }}</n-el>
        <n-el tag="span">{{ t('bills.paymentDetailCategory') }}</n-el>
        <n-el tag="span">{{ t('bills.paymentDetailPayer') }}</n-el>
        <n-el tag="span">{{ t('bills.paymentDetailPaidAt') }}</n-el>
      </n-el>
      <n-el class="share-scroll-wrap">
        <n-scrollbar style="height: 120px">
          <n-dynamic-input
            v-model:value="payments"
            class="share-dynamic"
            :min="1"
            :max="50"
            :on-create="createPaymentRow"
          >
            <template #create-button-default>
              {{ t('bills.addPaymentDetail') }}
            </template>
            <template #default="{ value }">
              <n-el class="share-row payer-row">
                <n-input-number
                  :value="value.amount"
                  class="share-amount-input"
                  :min="0"
                  :precision="2"
                  :show-button="false"
                  placeholder="0.00"
                  @update:value="(v: number | null) => updatePaymentAmount(value, v)"
                >
                  <template #prefix>¥</template>
                </n-input-number>
                <n-tree-select
                  :value="value.categoryId"
                  class="share-category-select"
                  :options="categoryTreeOptions"
                  :render-label="renderCategoryTreeLabel"
                  :render-tag="renderCategoryTag"
                  :show-path="false"
                  :default-expand-all="true"
                  :placeholder="t('bills.reqCategory')"
                  @update:value="(id: string | number | null) => (value.categoryId = id ? String(id) : null)"
                />
                <n-select
                  :value="value.memberId"
                  class="share-payer-select"
                  :options="allMemberOptions"
                  clearable
                  :placeholder="t('bills.unpaid')"
                  @update:value="(id: string | number | null) => updatePaymentMember(value, id)"
                />
                <n-date-picker
                  :formatted-value="value.paidAt"
                  class="payer-date-picker"
                  format="yyyy-MM-dd HH:mm"
                  value-format="yyyy-MM-dd HH:mm"
                  type="datetime"
                  :clearable="false"
                  :disabled="!value.memberId"
                  :placeholder="t('bills.paidAtPh')"
                  @update:formatted-value="
                    (v: string | null) => (value.paidAt = value.memberId ? v || null : null)
                  "
                />
              </n-el>
            </template>
            <template #action="{ index, create, remove }">
              <n-el class="share-actions">
                <n-button
                  circle
                  size="small"
                  :disabled="payments.length <= 1"
                  :title="t('bills.removePaymentDetail')"
                  :aria-label="t('bills.removePaymentDetail')"
                  @click="remove(index)"
                >
                  <template #icon><MinusIcon :size="14" /></template>
                </n-button>
                <n-button
                  circle
                  size="small"
                  :disabled="payments.length >= 50"
                  :title="t('bills.addPaymentDetail')"
                  :aria-label="t('bills.addPaymentDetail')"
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
          {{ t('bills.paymentDetailsHint', { n: payments.length }) }}
          <template v-if="payments.length - paidPaymentCount > 0">
            · {{ t('bills.unpaidDetailCount', { n: payments.length - paidPaymentCount }) }}
          </template>
        </n-text>
        <n-el
          tag="span"
          class="share-sum"
          :class="{ 'is-error': !paymentSumValid }"
        >
          {{ t('bills.paymentAmountSum', { amount: paymentAmountText }) }}
        </n-el>
      </n-flex>
    </template>
  </n-card>
</template>

<style scoped>
.cat-option {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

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

.payments-card .share-head span:nth-child(2) {
  text-align: left;
  padding-right: 0;
}

.payments-card .share-head,
.payments-card .share-row.payer-row {
  grid-template-columns: 132px minmax(0, 1fr) 104px 176px;
  gap: 8px;
}

.payer-date-picker {
  width: 100%;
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

.share-category-select,
.share-payer-select {
  width: 100%;
}

.share-amount-input {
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

  .payments-card .share-scroll-wrap :deep(.n-scrollbar) {
    height: 196px !important;
  }

  .payments-card .share-row.payer-row {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    width: 100%;
  }

  .payments-card .share-amount-input,
  .payments-card .share-category-select,
  .payments-card .share-payer-select,
  .payments-card .payer-date-picker {
    grid-column: 1 / -1;
  }

  .share-actions {
    margin-left: 0;
    margin-top: 2px;
    align-self: flex-end;
  }
}
</style>

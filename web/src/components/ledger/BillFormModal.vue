<script setup lang="ts">
import { computed, h, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import {
  useMessage,
  type FormInst,
  type FormRules,
  type SelectOption,
  type TreeSelectOption,
  type TreeSelectRenderLabel,
  type TreeSelectRenderTag,
} from 'naive-ui'
import AttachmentField from './AttachmentField.vue'
import CategoryMark from './CategoryMark.vue'
import { MinusIcon, PlusIcon } from '@/components/icons'
import {
  memberOf,
  nowDateTime,
  permissionsFor,
  type Bill,
  type BillAttachment,
  type Ledger,
} from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore, type BillInput } from '@/stores/ledgers'
import { formatMoney, todayISO } from '@/utils/format'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  bill: Bill | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const auth = useAuthStore()
const store = useLedgerStore()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const uploading = ref(false)

/** 付款明细行：金额、分类、付款人（null = 未付款）、付款日期 */
interface PaymentRow {
  amount: number | null
  categoryId: string | null
  memberId: string | null
  paidAt: string | null
}

/** 承担明细行：金额、比例、承担人 */
interface BearerRow {
  amount: number | null
  percent: number | null
  memberId: string
}

const form = reactive({
  title: '',
  amount: null as number | null,
  date: null as string | null,
  payments: [] as PaymentRow[],
  bearers: [] as BearerRow[],
  note: '',
  attachments: [] as BillAttachment[],
})

const canUploadAttachments = computed(
  () => permissionsFor(props.ledger, auth.user?.id).canWrite,
)
const canManageAttachments = computed(() =>
  permissionsFor(props.ledger, auth.user?.id).canManageAttachments,
)
const isEdit = computed(() => props.bill !== null)
const title = computed(() =>
  isEdit.value ? t('bills.editTitle') : t('bills.createTitle'),
)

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

// ---- 金额 / 比例换算 ----

interface PercentRow {
  percent: number | null
}

function sumPercentCents(rows: PercentRow[]): number {
  return rows.reduce((sum, row) => sum + Math.round((row.percent ?? 0) * 100), 0)
}

function sumAmountCents(rows: Array<{ amount: number | null }>): number {
  return rows.reduce(
    (sum, row) => sum + (row.amount == null ? 0 : Math.round(row.amount * 100)),
    0,
  )
}

function splitEvenlyPercents(count: number): number[] {
  if (count <= 0) return []
  const base = Math.floor(10000 / count)
  const remainder = 10000 - base * count
  return Array.from(
    { length: count },
    (_, index) => (base + (index < remainder ? 1 : 0)) / 100,
  )
}

/** 将任意正比例归一化为合计 100.00%（0.01% 精度，最大余数法） */
function normalizeRows<T extends PercentRow>(rows: T[]): T[] {
  if (rows.length === 0) return []
  const weights = rows.map((row) => Math.max(0, row.percent ?? 0))
  const total = weights.reduce((sum, weight) => sum + weight, 0)
  if (total <= 0) {
    const even = splitEvenlyPercents(rows.length)
    return rows.map((row, index) => ({ ...row, percent: even[index] ?? null }))
  }
  const raw = weights.map((weight) => (weight / total) * 10000)
  const floors = raw.map((value) => Math.floor(value + 1e-9))
  const remainder = 10000 - floors.reduce((sum, value) => sum + value, 0)
  const order = raw
    .map((value, index) => ({ index, frac: value - (floors[index] ?? 0) }))
    .sort((a, b) => b.frac - a.frac || a.index - b.index)
  const bp = [...floors]
  for (let i = 0; i < remainder; i += 1) {
    const target = order[i % order.length]
    if (target) bp[target.index] = (bp[target.index] ?? 0) + 1
  }
  return rows.map((row, index) => ({
    ...row,
    percent: (bp[index] ?? 0) / 100,
  }))
}

function percentToAmount(total: number | null, percent: number | null): number | null {
  if (total == null || percent == null) return null
  return Math.round(total * percent) / 100
}

/** 按比例重算各行金额，并把最后一行调整为余额，保证金额合计精确等于账目总额 */
function applyPercentsToAmounts<T extends PercentRow>(
  rows: T[],
  total: number | null,
): Array<T & { amount: number | null }> {
  const result = rows.map((row) => ({
    ...row,
    amount: percentToAmount(total, row.percent),
  }))
  if (total == null) return result
  const totalCents = Math.round(total * 100)
  const withPercent = result
    .map((row, index) => ({ row, index }))
    .filter((item) => item.row.percent != null)
  if (withPercent.length > 0) {
    const last = withPercent[withPercent.length - 1]!
    const othersCents = withPercent
      .slice(0, -1)
      .reduce((sum, item) => sum + Math.round((item.row.amount ?? 0) * 100), 0)
    last.row.amount = Math.max(0, totalCents - othersCents) / 100
  }
  return result
}

// ---- 付款明细 ----

const paymentAmountCents = computed(() => sumAmountCents(form.payments))
const paymentAmountText = computed(() => formatMoney(paymentAmountCents.value / 100))
const billAmountCents = computed(() =>
  form.amount != null ? Math.round(form.amount * 100) : 0,
)
const paymentSumValid = computed(
  () =>
    billAmountCents.value > 0 &&
    paymentAmountCents.value === billAmountCents.value,
)
const paidPaymentCount = computed(
  () => form.payments.filter((row) => row.memberId !== null).length,
)
const hasPaidPayer = computed(() => paidPaymentCount.value > 0)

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
  const me = props.ledger.members.find((m) => m.userId === auth.user?.id)
  const last = form.payments[form.payments.length - 1]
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
  const totalCents = form.amount != null ? Math.round(form.amount * 100) : 0
  if (totalCents <= 0 || form.payments.length === 0) return
  const base = Math.floor(totalCents / form.payments.length)
  const remainder = totalCents - base * form.payments.length
  form.payments = form.payments.map((row, index) => ({
    ...row,
    amount: (base + (index < remainder ? 1 : 0)) / 100,
  }))
}

// ---- 承担明细 ----

const bearerPercentSumCents = computed(() => sumPercentCents(form.bearers))
const bearerPercentText = computed(() => (bearerPercentSumCents.value / 100).toFixed(2))
const bearerAmountCents = computed(() => sumAmountCents(form.bearers))
const bearerAmountText = computed(() => formatMoney(bearerAmountCents.value / 100))
const bearerSumValid = computed(
  () => billAmountCents.value > 0 && bearerAmountCents.value === billAmountCents.value,
)

const bearerNames = computed<string[]>(() =>
  form.bearers
    .map((bearer) => memberOf(props.ledger, bearer.memberId)?.name)
    .filter((name): name is string => !!name),
)

function updateBearerPercent(row: BearerRow, percent: number | null) {
  row.percent = percent
  row.amount = percentToAmount(form.amount, percent)
}

function updateBearerAmount(row: BearerRow, amount: number | null) {
  row.amount = amount
  const total = form.amount ?? 0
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
    (m) => !form.bearers.some((row) => row.memberId === m.id),
  )
  const count = form.bearers.length
  const sum = bearerPercentSumCents.value
  const percent = count > 0 && sum > 0 ? sum / 100 / count : 100
  return {
    amount: percentToAmount(form.amount, percent),
    percent,
    memberId: next?.id ?? '',
  }
}

function normalizeBearerRows() {
  if (form.bearers.length === 0) return
  const sum = sumPercentCents(form.bearers)
  if (sum > 0 && Math.abs(sum - 10000) > 10) {
    form.bearers = applyPercentsToAmounts(
      normalizeRows(
        form.bearers.map((row) => ({ ...row, percent: row.percent ?? 0 })),
      ),
      form.amount,
    )
  }
}

function splitBearersEvenly() {
  const percents = splitEvenlyPercents(form.bearers.length)
  form.bearers = applyPercentsToAmounts(
    form.bearers.map((row, index) => ({
      ...row,
      percent: percents[index] ?? null,
    })),
    form.amount,
  )
}

function selectAllBearers() {
  const percents = splitEvenlyPercents(props.ledger.members.length)
  form.bearers = props.ledger.members.map((member, index) => {
    const percent = percents[index] ?? 100
    return {
      amount: percentToAmount(form.amount, percent),
      percent,
      memberId: member.id,
    }
  })
  // 确保金额合计精确等于账目总额
  form.bearers = applyPercentsToAmounts(form.bearers, form.amount)
}

function selectPayerBearer() {
  const payerIds = Array.from(
    new Set(
      form.payments
        .map((row) => row.memberId)
        .filter((id): id is string => id !== null),
    ),
  )
  if (payerIds.length === 0) return
  const percents = splitEvenlyPercents(payerIds.length)
  form.bearers = applyPercentsToAmounts(
    payerIds.map((memberId, index) => ({
      amount: null as number | null,
      percent: percents[index] ?? 100,
      memberId,
    })),
    form.amount,
  )
}

// 账目金额变化时：单条付款明细直接同步金额；承担明细按现有比例重算金额
watch(
  () => form.amount,
  (amount) => {
    if (form.payments.length === 1) {
      form.payments[0]!.amount = amount
    }
    if (form.bearers.length > 0) {
      form.bearers = applyPercentsToAmounts(form.bearers, amount)
    }
  },
)

// 新增 / 移除 / 更换承担人后：按现有比例权重自动归一化到 100%，并重算金额
watch(
  () => [form.bearers.length, ...form.bearers.map((row) => row.memberId)],
  () => normalizeBearerRows(),
)

// ---- 校验 ----

const rules = computed<FormRules>(() => ({
  title: [
    {
      required: true,
      validator: () =>
        form.title.trim().length > 0 || new Error(t('bills.reqTitle')),
      trigger: ['input', 'blur'],
    },
  ],
  amount: [
    {
      required: true,
      validator: () => {
        if (form.amount == null) return new Error(t('bills.reqAmount'))
        if (form.amount <= 0) return new Error(t('bills.reqAmountPositive'))
        return true
      },
      trigger: ['input', 'blur'],
    },
  ],
  date: [
    {
      required: true,
      message: t('bills.reqDate'),
      trigger: ['change', 'blur'],
    },
  ],
  payments: [
    {
      validator: () => {
        if (form.payments.length === 0) {
          return new Error(t('bills.paymentDetailsRequired'))
        }
        if (form.payments.some((row) => !row.categoryId)) {
          return new Error(t('bills.paymentDetailsCategoryRequired'))
        }
        if (form.payments.some((row) => row.amount == null || row.amount <= 0)) {
          return new Error(t('bills.paymentDetailsAmountRequired'))
        }
        if (form.payments.some((row) => row.memberId !== null && !row.paidAt)) {
          return new Error(t('bills.paymentDetailsPaidAtRequired'))
        }
        if (!paymentSumValid.value) {
          return new Error(
            t('bills.paymentDetailsAmountError', { sum: paymentAmountText.value }),
          )
        }
        return true
      },
      trigger: ['change', 'blur'],
    },
  ],
  bearers: [
    {
      validator: () => {
        if (form.bearers.length === 0) {
          return new Error(t('bills.bearersRequired'))
        }
        if (form.bearers.some((row) => !row.memberId)) {
          return new Error(t('bills.bearerMemberRequired'))
        }
        if (form.bearers.some((row) => row.amount == null || row.amount <= 0)) {
          return new Error(t('bills.bearerDetailsAmountRequired'))
        }
        if (!bearerSumValid.value) {
          return new Error(
            t('bills.bearerDetailsAmountError', { sum: bearerAmountText.value }),
          )
        }
        return true
      },
      trigger: ['change', 'blur'],
    },
  ],
}))

// ---- 初始化 / 重置 ----

function hydrateBill(bill: Bill) {
  form.title = bill.title
  form.amount = bill.amount
  form.date = bill.date
  form.payments = bill.paymentDetails.map((detail) => ({
    amount: detail.amount,
    categoryId: detail.categoryId,
    memberId: detail.memberId,
    paidAt: detail.paidAt,
  }))
  if (form.payments.length === 0) {
    form.payments = [
      {
        amount: bill.amount,
        categoryId: null,
        memberId: null,
        paidAt: null,
      },
    ]
  }
  form.bearers = bill.bearerDetails.map((detail) => ({
    amount: detail.amount,
    percent:
      bill.amount > 0
        ? Math.round((detail.amount / bill.amount) * 10000) / 100
        : null,
    memberId: detail.memberId,
  }))
  if (form.bearers.length === 0) {
    const fallbackId = props.ledger.members[0]?.id ?? ''
    form.bearers = [
      { amount: bill.amount, percent: 100, memberId: fallbackId },
    ]
  }
  form.note = bill.note
  form.attachments = bill.attachments.map((attachment) => ({ ...attachment }))
}

watch(
  () => props.show,
  (show) => {
    if (!show) return
    if (props.bill) {
      hydrateBill(props.bill)
      return
    }
    const me = props.ledger.members.find((m) => m.userId === auth.user?.id)
    const defaultPayerId = me?.id ?? props.ledger.members[0]?.id ?? null
    form.title = ''
    form.amount = null
    form.date = todayISO()
    form.payments = [
      {
        amount: null,
        categoryId: null,
        memberId: defaultPayerId,
        paidAt: defaultPayerId ? nowDateTime() : null,
      },
    ]
    form.bearers = [
      {
        amount: null,
        percent: 100,
        memberId: defaultPayerId ?? props.ledger.members[0]?.id ?? '',
      },
    ]
    form.note = ''
    form.attachments = []
  },
)

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

function handleEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  // 备注是 textarea，回车保留换行
  if ((event.target as HTMLElement | null)?.tagName === 'TEXTAREA') return
  event.preventDefault()
  void handleSubmit()
}

// ---- 提交 ----

async function handleSubmit() {
  try {
    await formRef.value?.validate()
  } catch {
    return
  }

  if (uploading.value) {
    message.warning(t('bills.attachmentUploading'))
    return
  }

  submitting.value = true
  try {
    const input: BillInput = {
      title: form.title.trim(),
      amount: form.amount ?? 0,
      date: form.date!,
      paymentDetails: form.payments.map((row) => ({
        categoryId: row.categoryId!,
        memberId: row.memberId,
        amount: row.amount ?? 0,
        paidAt: row.memberId ? (row.paidAt ?? null) : null,
      })),
      bearerDetails: form.bearers.map((row) => ({
        memberId: row.memberId,
        amount: row.amount ?? 0,
      })),
      note: form.note,
      attachments: form.attachments.map((attachment) => ({ ...attachment })),
    }
    try {
      if (props.bill) {
        await store.updateBill(props.ledger.id, props.bill.id, input)
        message.success(t('bills.msgUpdated'))
      } else {
        await store.addBill(props.ledger.id, input)
        message.success(t('bills.msgCreated'))
      }
      emit('saved')
      emit('update:show', false)
    } catch (error) {
      message.error(getApiErrorMessage(error, t('common.errRequest')))
    }
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="title"
    :style="{ width: 'min(900px, calc(100vw - 32px))' }"
    :content-style="{ maxHeight: 'calc(100vh - 200px)', overflowY: 'auto' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-form
      ref="formRef"
      class="bill-form"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <!-- 名称 -->
      <n-form-item :label="t('bills.titleLabel')" path="title" required>
        <n-input
          v-model:value="form.title"
          :placeholder="t('bills.titlePh')"
          :maxlength="60"
        />
      </n-form-item>

      <!-- 金额 | 日期 -->
      <n-el class="form-grid cols-2">
        <n-form-item :label="t('bills.amount')" path="amount">
          <n-input-number
            v-model:value="form.amount"
            class="full-width amount-input"
            :min="0"
            :precision="2"
            :step="10"
            :show-button="false"
            :placeholder="t('bills.reqAmount')"
          >
            <template #prefix>¥</template>
          </n-input-number>
        </n-form-item>

        <n-form-item :label="t('bills.date')" path="date">
          <n-date-picker
            v-model:formatted-value="form.date"
            class="full-width"
            value-format="yyyy-MM-dd"
            type="date"
            :clearable="false"
            :placeholder="t('bills.reqDate')"
          />
        </n-form-item>
      </n-el>

      <!-- 付款明细：金额、比例、分类、付款人（可空=未付款）、付款日期 -->
      <n-form-item path="payments" :show-label="false">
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
              :disabled="form.payments.length < 2"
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
                  v-model:value="form.payments"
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
                        @update:value="(id) => (value.categoryId = id ? String(id) : null)"
                      />
                      <n-select
                        :value="value.memberId"
                        class="share-payer-select"
                        :options="allMemberOptions"
                        clearable
                        :placeholder="t('bills.unpaid')"
                        @update:value="(id) => updatePaymentMember(value, id)"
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
                        :disabled="form.payments.length <= 1"
                        :title="t('bills.removePaymentDetail')"
                        :aria-label="t('bills.removePaymentDetail')"
                        @click="remove(index)"
                      >
                        <template #icon><MinusIcon :size="14" /></template>
                      </n-button>
                      <n-button
                        circle
                        size="small"
                        :disabled="form.payments.length >= 50"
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
                {{ t('bills.paymentDetailsHint', { n: form.payments.length }) }}
                <template v-if="form.payments.length - paidPaymentCount > 0">
                  · {{ t('bills.unpaidDetailCount', { n: form.payments.length - paidPaymentCount }) }}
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
      </n-form-item>

      <!-- 承担明细：金额、比例、承担人 -->
      <n-form-item path="bearers" :show-label="false">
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
              :disabled="form.bearers.length < 2"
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
                  v-model:value="form.bearers"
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
                        :options="shareMemberOptions(form.bearers, value.memberId)"
                        @update:value="(id) => changeBearerMember(form.bearers, value, id)"
                      />
                    </n-el>
                  </template>
                  <template #action="{ index, create, remove }">
                    <n-el class="share-actions">
                      <n-button
                        circle
                        size="small"
                        :disabled="form.bearers.length <= 1"
                        :title="t('bills.removeBearer')"
                        :aria-label="t('bills.removeBearer')"
                        @click="remove(index)"
                      >
                        <template #icon><MinusIcon :size="14" /></template>
                      </n-button>
                      <n-button
                        circle
                        size="small"
                        :disabled="form.bearers.length >= ledger.members.length"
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
                <template v-if="form.bearers.length > 1">
                  {{ t('bills.bearersHintAll', { n: form.bearers.length }) }}
                </template>
                <template v-else-if="form.bearers.length === 1">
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
      </n-form-item>

      <n-form-item :label="t('bills.note')" path="note">
        <n-input
          v-model:value="form.note"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 6 }"
          :placeholder="t('bills.notePh')"
          :maxlength="500"
        />
      </n-form-item>

      <n-form-item :label="t('bills.attachments')">
        <AttachmentField v-model="form.attachments" :ledger-id="ledger.id" :can-upload="canUploadAttachments" :can-manage-attachments="canManageAttachments" @uploading="uploading = $event" />
      </n-form-item>
    </n-form>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ t('common.save') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.full-width {
  width: 100%;
}

.bill-form :deep(.n-form-item) {
  margin-bottom: 12px;
}

.amount-input :deep(.n-input__input-el) {
  font-size: 18px;
  font-weight: 600;
}

.form-grid {
  display: grid;
  gap: 0 14px;
}

.form-grid.cols-2 {
  grid-template-columns: 1fr 1fr;
}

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

.share-card-sub {
  font-size: 12px;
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

/* 付款明细 / 承担明细动态列表 */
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

.bearers-card .share-head,
.bearers-card .share-row {
  grid-template-columns: 118px 140px minmax(0, 1fr);
  gap: 10px;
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
.share-member-select,
.share-payer-select {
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
  .form-grid.cols-2 {
    grid-template-columns: 1fr;
  }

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

  .bearers-card .share-scroll-wrap :deep(.n-scrollbar) {
    height: 168px !important;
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

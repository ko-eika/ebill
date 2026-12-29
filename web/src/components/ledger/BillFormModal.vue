<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules } from 'naive-ui'
import AttachmentField from './AttachmentField.vue'
import BillBearersCard from './BillBearersCard.vue'
import BillPaymentsCard from './BillPaymentsCard.vue'
import {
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
import { sumAmountCents, type BearerRow, type BillPreset, type PaymentRow } from '@/utils/share'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  bill: Bill | null
  /** 新建账目时的预填数据（例如 AI 草稿卡片确认入账） */
  preset?: BillPreset | null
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

// ---- 合计校验（明细卡片的增删改在子组件内，这里只按总额做表单校验） ----

const billAmountCents = computed(() =>
  form.amount != null ? Math.round(form.amount * 100) : 0,
)

const paymentAmountCents = computed(() => sumAmountCents(form.payments))
const paymentAmountText = computed(() => formatMoney(paymentAmountCents.value / 100))
const paymentSumValid = computed(
  () =>
    billAmountCents.value > 0 &&
    paymentAmountCents.value === billAmountCents.value,
)

const bearerAmountCents = computed(() => sumAmountCents(form.bearers))
const bearerAmountText = computed(() => formatMoney(bearerAmountCents.value / 100))
const bearerSumValid = computed(
  () => billAmountCents.value > 0 && bearerAmountCents.value === billAmountCents.value,
)

const payerIds = computed<string[]>(() =>
  Array.from(
    new Set(
      form.payments
        .map((row) => row.memberId)
        .filter((id): id is string => id !== null),
    ),
  ),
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

function applyPreset(preset: BillPreset) {
  const memberIds = new Set(props.ledger.members.map((member) => member.id))
  const me = props.ledger.members.find((m) => m.userId === auth.user?.id)
  const fallbackId = me?.id ?? props.ledger.members[0]?.id ?? ''
  const payerId =
    preset.payerMemberId && memberIds.has(preset.payerMemberId)
      ? preset.payerMemberId
      : fallbackId || null
  const categoryId =
    preset.categoryId &&
    props.ledger.categories.some((category) => category.id === preset.categoryId)
      ? preset.categoryId
      : null
  form.title = preset.title
  form.amount = preset.amount
  form.date = preset.date
  form.payments = [
    {
      amount: preset.paymentAmount > 0 ? preset.paymentAmount : preset.amount,
      categoryId,
      memberId: payerId,
      paidAt: payerId ? (preset.paidAt ?? nowDateTime()) : null,
    },
  ]
  const bearers = preset.bearers
    .filter((item) => memberIds.has(item.memberId) && item.amount > 0)
    .map((item) => ({
      amount: item.amount,
      percent:
        preset.amount > 0
          ? Math.round((item.amount / preset.amount) * 10000) / 100
          : null,
      memberId: item.memberId,
    }))
  form.bearers = bearers.length
    ? bearers
    : [{ amount: preset.amount, percent: 100, memberId: fallbackId }]
  form.note = preset.note
  form.attachments = []
}

watch(
  () => props.show,
  (show) => {
    if (!show) return
    if (props.bill) {
      hydrateBill(props.bill)
      return
    }
    if (props.preset) {
      applyPreset(props.preset)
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
  // 组件可能带着 show=true 挂载（例如带预填草稿打开），挂载时也要初始化表单
  { immediate: true },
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
        <BillPaymentsCard
          v-model="form.payments"
          :ledger="ledger"
          :bill-amount="form.amount"
          :user-id="auth.user?.id ?? null"
        />
      </n-form-item>

      <!-- 承担明细：金额、比例、承担人 -->
      <n-form-item path="bearers" :show-label="false">
        <BillBearersCard
          v-model="form.bearers"
          :ledger="ledger"
          :bill-amount="form.amount"
          :payer-ids="payerIds"
        />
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

@media (max-width: 760px) {
  .form-grid.cols-2 {
    grid-template-columns: 1fr;
  }
}
</style>

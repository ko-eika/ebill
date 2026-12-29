<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules, type SelectOption } from 'naive-ui'
import AttachmentField from './AttachmentField.vue'
import {
  permissionsFor,
  type BillAttachment,
  type Ledger,
  type Settlement,
} from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore, type SettlementInput } from '@/stores/ledgers'
import { todayISO } from '@/utils/format'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  settlement: Settlement | null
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
  fromMemberId: null as string | null,
  toMemberId: null as string | null,
  amount: null as number | null,
  date: null as string | null,
  note: '',
  attachments: [] as BillAttachment[],
})

const canUploadAttachments = computed(
  () => permissionsFor(props.ledger, auth.user?.id).canWrite,
)
const canManageAttachments = computed(() =>
  permissionsFor(props.ledger, auth.user?.id).canManageAttachments,
)
const isEdit = computed(() => props.settlement !== null)
const title = computed(() =>
  isEdit.value ? t('settlements.editTitle') : t('settlements.createTitle'),
)

const memberOptions = computed<SelectOption[]>(() =>
  props.ledger.members.map((m) => ({
    label: m.name,
    value: m.id,
  })),
)

const rules = computed<FormRules>(() => ({
  fromMemberId: [
    {
      required: true,
      message: t('settlements.reqFrom'),
      trigger: ['change', 'blur'],
    },
  ],
  toMemberId: [
    {
      required: true,
      validator: () => {
        if (!form.toMemberId) return new Error(t('settlements.reqTo'))
        if (form.toMemberId === form.fromMemberId) {
          return new Error(t('settlements.reqSame'))
        }
        return true
      },
      trigger: ['change', 'blur'],
    },
  ],
  amount: [
    {
      required: true,
      validator: () => {
        if (form.amount == null) return new Error(t('settlements.reqAmount'))
        if (form.amount <= 0) return new Error(t('settlements.reqAmountPositive'))
        return true
      },
      trigger: ['input', 'blur'],
    },
  ],
  date: [
    {
      required: true,
      message: t('settlements.reqDate'),
      trigger: ['change', 'blur'],
    },
  ],
}))

watch(
  () => props.show,
  (show) => {
    if (!show) return
    const settlement = props.settlement
    if (settlement) {
      form.fromMemberId = settlement.fromMemberId
      form.toMemberId = settlement.toMemberId
      form.amount = settlement.amount
      form.date = settlement.date
      form.note = settlement.note
      form.attachments = settlement.attachments.map((a) => ({ ...a }))
      return
    }
    const me = props.ledger.members.find((m) => m.userId === auth.user?.id)
    form.fromMemberId = me?.id ?? null
    form.toMemberId = null
    form.amount = null
    form.date = todayISO()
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
  if ((event.target as HTMLElement | null)?.tagName === 'TEXTAREA') return
  event.preventDefault()
  void handleSubmit()
}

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
    const input: SettlementInput = {
      fromMemberId: form.fromMemberId!,
      toMemberId: form.toMemberId!,
      amount: form.amount ?? 0,
      date: form.date!,
      note: form.note,
      attachments: form.attachments.map((a) => ({ ...a })),
    }
    try {
      if (props.settlement) {
        await store.updateSettlement(props.ledger.id, props.settlement.id, input)
        message.success(t('settlements.msgUpdated'))
      } else {
        await store.addSettlement(props.ledger.id, input)
        message.success(t('settlements.msgCreated'))
      }
      emit('saved')
      emit('update:show', false)
    } catch (error) {
      message.error(getApiErrorMessage(error, t('settlements.errSave')))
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
    :style="{ width: 'min(560px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <n-el class="form-grid">
        <n-form-item :label="t('settlements.from')" path="fromMemberId">
          <n-select
            v-model:value="form.fromMemberId"
            class="full-width"
            :options="memberOptions"
            :placeholder="t('settlements.fromPh')"
          />
        </n-form-item>

        <n-form-item :label="t('settlements.to')" path="toMemberId">
          <n-select
            v-model:value="form.toMemberId"
            class="full-width"
            :options="memberOptions"
            :placeholder="t('settlements.toPh')"
          />
        </n-form-item>
      </n-el>

      <n-el class="form-grid">
        <n-form-item :label="t('settlements.amount')" path="amount">
          <n-input-number
            v-model:value="form.amount"
            class="full-width amount-input"
            :min="0"
            :precision="2"
            :show-button="false"
            :placeholder="t('settlements.reqAmount')"
          >
            <template #prefix>¥</template>
          </n-input-number>
        </n-form-item>

        <n-form-item :label="t('settlements.date')" path="date">
          <n-date-picker
            v-model:formatted-value="form.date"
            class="full-width"
            value-format="yyyy-MM-dd"
            type="date"
            :clearable="false"
            :placeholder="t('settlements.reqDate')"
          />
        </n-form-item>
      </n-el>

      <n-form-item :label="t('settlements.note')" path="note">
        <n-input
          v-model:value="form.note"
          type="textarea"
          :autosize="{ minRows: 3, maxRows: 8 }"
          :placeholder="t('settlements.notePh')"
          :maxlength="500"
        />
      </n-form-item>

      <n-form-item :label="t('settlements.attachments')">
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

.amount-input :deep(.n-input__input-el) {
  font-size: 16px;
  font-weight: 600;
}

.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0 14px;
}

@media (max-width: 520px) {
  .form-grid {
    grid-template-columns: 1fr;
  }
}

</style>

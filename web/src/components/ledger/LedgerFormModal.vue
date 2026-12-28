<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules } from 'naive-ui'
import { getApiErrorMessage } from '@/api/http'
import { LEDGER_COLORS, type Ledger } from '@/mock/ledgers'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  ledger: Ledger | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: [ledger: Ledger]
}>()

const { t } = useI18n()
const message = useMessage()
const store = useLedgerStore()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)

const form = reactive({
  name: '',
  description: '',
  color: LEDGER_COLORS[0],
})

const isEdit = computed(() => props.ledger !== null)
const title = computed(() =>
  isEdit.value ? t('ledgers.formEditTitle') : t('ledgers.formCreateTitle'),
)

const rules = computed<FormRules>(() => ({
  name: [
    {
      validator: () =>
        form.name.trim().length > 0 || new Error(t('ledgers.reqName')),
      trigger: ['input', 'blur'],
    },
  ],
}))

watch(
  () => props.show,
  (show) => {
    if (!show) return
    const ledger = props.ledger
    form.name = ledger?.name ?? ''
    form.description = ledger?.description ?? ''
    form.color =
      ledger?.color ??
      LEDGER_COLORS[store.ledgers.length % LEDGER_COLORS.length]!
  },
)

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

function handleEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  // 说明是 textarea，回车保留换行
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

  submitting.value = true
  try {
    const input = {
      name: form.name.trim(),
      description: form.description.trim(),
      color: form.color,
    }
    try {
      if (props.ledger) {
        const updated = await store.updateLedger(props.ledger.id, input)
        message.success(t('ledgers.msgUpdated'))
        emit('saved', updated)
      } else {
        const created = await store.createLedger(input)
        message.success(t('ledgers.msgCreated'))
        emit('saved', created)
      }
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
    :style="{ width: 'min(460px, calc(100vw - 32px))' }"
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
      <n-form-item :label="t('ledgers.formName')" path="name">
        <n-input
          v-model:value="form.name"
          :placeholder="t('ledgers.formNamePh')"
          :maxlength="30"
        />
      </n-form-item>

      <n-form-item :label="t('ledgers.formDescription')" path="description">
        <n-input
          v-model:value="form.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
          :placeholder="t('ledgers.formDescriptionPh')"
          :maxlength="120"
        />
      </n-form-item>

      <n-form-item :label="t('ledgers.formColor')">
        <n-el class="color-swatches">
          <n-button
            v-for="color in LEDGER_COLORS"
            :key="color"
            circle
            class="color-swatch"
            :class="{ 'is-active': form.color === color }"
            :style="{ background: color }"
            :aria-label="color"
            :aria-pressed="form.color === color"
            @click="form.color = color"
          />
        </n-el>
      </n-form-item>
    </n-form>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ isEdit ? t('common.save') : t('common.create') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.color-swatches {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}

.color-swatch {
  width: 26px;
  height: 26px;
  padding: 0;
  border: 2px solid transparent;
  border-radius: 8px;
  cursor: pointer;
  transition:
    transform 0.15s ease,
    box-shadow 0.15s ease;
}

.color-swatch:hover {
  transform: scale(1.1);
}

.color-swatch.is-active {
  box-shadow:
    0 0 0 2px var(--eb-surface),
    0 0 0 4px var(--eb-primary);
}

</style>

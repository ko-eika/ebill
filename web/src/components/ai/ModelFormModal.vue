<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import {
  useMessage,
  type FormInst,
  type FormRules,
  type SelectOption,
} from 'naive-ui'
import type {
  AiModel,
  AiModelVisibility,
  AiModelWritePayload,
  AiTestResult,
} from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { useAiModelsStore } from '@/stores/ai'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  model: AiModel | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const aiStore = useAiModelsStore()
const ledgerStore = useLedgerStore()
const auth = useAuthStore()

const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const testing = ref(false)
const errorMessage = ref('')
const testResult = ref<AiTestResult | null>(null)
const testError = ref('')

const form = reactive({
  name: '',
  baseUrl: '',
  apiKey: '',
  clearApiKey: false,
  model: '',
  temperature: 0.2 as number | null,
  maxTokens: 1024 as number | null,
  reasoning: false,
  supportsTools: true,
  supportsVision: true,
  extraBody: '',
  enabled: true,
  visibility: 'private' as AiModelVisibility,
  sharedUserIds: [] as string[],
})

const isEdit = computed(() => props.model !== null)
const title = computed(() =>
  isEdit.value ? t('aiModels.formEditTitle') : t('aiModels.formCreateTitle'),
)
const hasStoredKey = computed(() => props.model?.hasApiKey === true)

const apiKeyPlaceholder = computed(() => {
  if (!isEdit.value) return t('aiModels.fieldApiKeyPhNew')
  return hasStoredKey.value
    ? t('aiModels.fieldApiKeyPhEdit')
    : t('aiModels.fieldApiKeyPhEditNoKey')
})

const visibilityOptions = computed<
  Array<{ value: AiModelVisibility; label: string }>
>(() => [
  { value: 'private', label: t('aiModels.visibilityPrivate') },
  { value: 'shared', label: t('aiModels.visibilityShared') },
  { value: 'public', label: t('aiModels.visibilityPublic') },
])

const sharedUserOptions = computed<SelectOption[]>(() =>
  ledgerStore.directory
    .filter((user) => user.id !== auth.user?.id)
    .map((user) => ({
      label: `${user.displayName} (@${user.username})`,
      value: user.id,
    })),
)

const rules = computed<FormRules>(() => ({
  name: [
    {
      required: true,
      validator: () =>
        form.name.trim().length > 0 || new Error(t('aiModels.reqName')),
      trigger: ['input', 'blur'],
    },
  ],
  model: [
    {
      required: true,
      validator: () =>
        form.model.trim().length > 0 || new Error(t('aiModels.reqModel')),
      trigger: ['input', 'blur'],
    },
  ],
  baseUrl: [
    {
      required: true,
      validator: () => {
        const value = form.baseUrl.trim()
        if (!value) return new Error(t('aiModels.reqBaseUrl'))
        if (!/^https?:\/\/\S+/i.test(value)) {
          return new Error(t('aiModels.errBaseUrl'))
        }
        return true
      },
      trigger: ['input', 'blur'],
    },
  ],
}))

function resetTestState() {
  testResult.value = null
  testError.value = ''
}

watch(
  () => props.show,
  (show) => {
    if (!show) return
    errorMessage.value = ''
    resetTestState()
    if (props.model) {
      const model = props.model
      form.name = model.name
      form.baseUrl = model.baseUrl ?? ''
      form.apiKey = ''
      form.clearApiKey = false
      form.model = model.model
      form.temperature = model.temperature
      form.maxTokens = model.maxTokens
      form.reasoning = model.reasoning
      form.supportsTools = model.supportsTools
      form.supportsVision = model.supportsVision
      form.extraBody = model.extraBody ?? ''
      form.enabled = model.enabled
      form.visibility = model.visibility
      form.sharedUserIds = [...model.sharedUserIds]
    } else {
      form.name = ''
      form.baseUrl = ''
      form.apiKey = ''
      form.clearApiKey = false
      form.model = ''
      form.temperature = 0.2
      form.maxTokens = 1024
      form.reasoning = false
      form.supportsTools = true
      form.supportsVision = true
      form.extraBody = ''
      form.enabled = true
      form.visibility = 'private'
      form.sharedUserIds = []
    }
    if (form.visibility === 'shared') {
      void ledgerStore.ensureDirectory().catch(() => undefined)
    }
  },
)

watch(
  () => form.visibility,
  (visibility) => {
    if (visibility === 'shared') {
      void ledgerStore.ensureDirectory().catch(() => undefined)
    }
  },
)

watch(
  () => form.clearApiKey,
  (clear) => {
    if (clear) form.apiKey = ''
  },
)

function buildPayload(): AiModelWritePayload {
  const payload: AiModelWritePayload = {
    name: form.name.trim(),
    baseUrl: form.baseUrl.trim(),
    model: form.model.trim(),
    temperature: form.temperature ?? 0.2,
    maxTokens: form.maxTokens ?? 1024,
    reasoning: form.reasoning,
    supportsTools: form.supportsTools,
    supportsVision: form.supportsVision,
    extraBody: form.extraBody.trim(),
    enabled: form.enabled,
    visibility: form.visibility,
    sharedUserIds: form.visibility === 'shared' ? [...form.sharedUserIds] : [],
  }
  const key = form.apiKey.trim()
  if (key) payload.apiKey = key
  if (form.clearApiKey) payload.clearApiKey = true
  return payload
}

async function handleTest() {
  testError.value = ''
  testResult.value = null
  if (!form.baseUrl.trim() || !form.model.trim()) {
    message.warning(t('aiModels.testNeedUrl'))
    return
  }
  testing.value = true
  try {
    const result = await aiStore.testModel({
      id: props.model?.id,
      baseUrl: form.baseUrl.trim(),
      apiKey: form.apiKey.trim() || undefined,
      model: form.model.trim(),
      reasoning: form.reasoning,
      supportsTools: form.supportsTools,
      extraBody: form.extraBody.trim(),
      maxTokens: form.maxTokens ?? 1024,
    })
    testResult.value = result
    if (result.ok) {
      message.success(t('aiModels.testOk', { ms: result.latencyMs }))
    } else {
      message.warning(result.message || t('aiModels.testFail'))
    }
    if (props.model) await aiStore.refreshModel(props.model.id)
  } catch (error) {
    testError.value = getApiErrorMessage(error, t('aiModels.testFailed'))
  } finally {
    testing.value = false
  }
}

async function handleSubmit() {
  errorMessage.value = ''
  try {
    await formRef.value?.validate()
  } catch {
    return
  }
  submitting.value = true
  try {
    const payload = buildPayload()
    if (props.model) {
      await aiStore.updateModel(props.model.id, payload)
      message.success(t('aiModels.msgUpdated'))
    } else {
      await aiStore.createModel(payload)
      message.success(t('aiModels.msgCreated'))
    }
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('aiModels.errSave'))
  } finally {
    submitting.value = false
  }
}

function close() {
  if (!submitting.value) emit('update:show', false)
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="title"
    :style="{ width: 'min(720px, calc(100vw - 32px))' }"
    :content-style="{ maxHeight: 'calc(100vh - 200px)', overflowY: 'auto' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-alert v-if="errorMessage" type="error" :bordered="false" class="block">
      {{ errorMessage }}
    </n-alert>

    <n-el class="form-hint">{{ t('aiModels.formHint') }}</n-el>

    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="top"
      class="model-form"
    >
      <n-el class="form-grid cols-2">
        <n-form-item :label="t('aiModels.fieldName')" path="name">
          <n-input
            v-model:value="form.name"
            :placeholder="t('aiModels.fieldNamePh')"
            :maxlength="40"
          />
        </n-form-item>
        <n-form-item :label="t('aiModels.fieldModel')" path="model">
          <n-input
            v-model:value="form.model"
            :placeholder="t('aiModels.fieldModelPh')"
            :maxlength="120"
          />
        </n-form-item>
      </n-el>

      <n-form-item :label="t('aiModels.fieldBaseUrl')" path="baseUrl">
        <n-input
          v-model:value="form.baseUrl"
          :placeholder="t('aiModels.fieldBaseUrlPh')"
          :maxlength="300"
        />
        <template #feedback>
          <n-el class="field-hint">{{ t('aiModels.fieldBaseUrlHint') }}</n-el>
        </template>
      </n-form-item>

      <n-form-item :label="t('aiModels.fieldApiKey')">
        <n-el class="stack">
          <n-input
            v-model:value="form.apiKey"
            type="password"
            show-password-on="click"
            :disabled="form.clearApiKey"
            :placeholder="apiKeyPlaceholder"
            :maxlength="500"
            autocomplete="new-password"
          />
          <n-checkbox v-if="hasStoredKey" v-model:checked="form.clearApiKey">
            {{ t('aiModels.clearApiKey') }}
          </n-checkbox>
        </n-el>
      </n-form-item>

      <n-form-item :label="t('aiModels.fieldVisibility')">
        <n-el class="stack">
          <n-radio-group v-model:value="form.visibility" size="small">
            <n-radio-button
              v-for="option in visibilityOptions"
              :key="option.value"
              :value="option.value"
            >
              {{ option.label }}
            </n-radio-button>
          </n-radio-group>
          <n-el class="field-hint">{{ t('aiModels.fieldVisibilityHint') }}</n-el>
        </n-el>
      </n-form-item>

      <n-form-item
        v-if="form.visibility === 'shared'"
        :label="t('aiModels.fieldSharedUsers')"
      >
        <n-select
          v-model:value="form.sharedUserIds"
          multiple
          filterable
          :options="sharedUserOptions"
          :placeholder="t('aiModels.fieldSharedUsersPh')"
          :max-tag-count="4"
        />
        <template #feedback>
          <n-el v-if="sharedUserOptions.length === 0" class="field-hint">
            {{ t('aiModels.fieldSharedUsersEmpty') }}
          </n-el>
        </template>
      </n-form-item>

      <n-el class="section-title">{{ t('aiModels.fieldCapabilities') }}</n-el>
      <n-el class="switch-list">
        <n-el class="switch-row">
          <n-el class="switch-copy">
            <n-el tag="strong">{{ t('aiModels.fieldSupportsTools') }}</n-el>
            <n-el tag="span">{{ t('aiModels.fieldSupportsToolsHint') }}</n-el>
          </n-el>
          <n-switch v-model:value="form.supportsTools" />
        </n-el>
        <n-el class="switch-row">
          <n-el class="switch-copy">
            <n-el tag="strong">{{ t('aiModels.fieldSupportsVision') }}</n-el>
            <n-el tag="span">{{ t('aiModels.fieldSupportsVisionHint') }}</n-el>
          </n-el>
          <n-switch v-model:value="form.supportsVision" />
        </n-el>
        <n-el class="switch-row">
          <n-el class="switch-copy">
            <n-el tag="strong">{{ t('aiModels.fieldReasoning') }}</n-el>
            <n-el tag="span">{{ t('aiModels.fieldReasoningHint') }}</n-el>
          </n-el>
          <n-switch v-model:value="form.reasoning" />
        </n-el>
        <n-el class="switch-row">
          <n-el class="switch-copy">
            <n-el tag="strong">{{ t('aiModels.fieldEnabled') }}</n-el>
            <n-el tag="span">{{ t('aiModels.fieldEnabledHint') }}</n-el>
          </n-el>
          <n-switch v-model:value="form.enabled" />
        </n-el>
      </n-el>

      <n-el class="section-title">{{ t('aiModels.fieldAdvanced') }}</n-el>
      <n-el class="form-grid cols-2">
        <n-form-item :label="t('aiModels.fieldTemperature')">
          <n-el class="stack">
            <n-input-number
              v-model:value="form.temperature"
              class="full-width"
              :min="0"
              :max="2"
              :step="0.1"
              :precision="2"
            />
            <n-el class="field-hint">{{ t('aiModels.fieldTemperatureHint') }}</n-el>
          </n-el>
        </n-form-item>
        <n-form-item :label="t('aiModels.fieldMaxTokens')">
          <n-input-number
            v-model:value="form.maxTokens"
            class="full-width"
            :min="64"
            :max="8192"
            :step="128"
            :precision="0"
          />
        </n-form-item>
      </n-el>

      <n-form-item :label="t('aiModels.fieldExtraBody')">
        <n-input
          v-model:value="form.extraBody"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
          :placeholder="t('aiModels.fieldExtraBodyPh')"
          :maxlength="4000"
        />
        <template #feedback>
          <n-el class="field-hint">{{ t('aiModels.fieldExtraBodyHint') }}</n-el>
        </template>
      </n-form-item>
    </n-form>

    <n-el v-if="testError" class="test-block">
      <n-alert type="error" :bordered="false">{{ testError }}</n-alert>
    </n-el>

    <n-el v-if="testResult" class="test-block">
      <n-alert
        :type="testResult.ok ? 'success' : 'error'"
        :bordered="false"
        :title="
          testResult.ok
            ? t('aiModels.testOk', { ms: testResult.latencyMs })
            : t('aiModels.testFail')
        "
      >
        <n-el class="test-summary">{{ testResult.message }}</n-el>
        <n-el v-if="testResult.checks.length" class="test-checks">
          <n-el
            v-for="check in testResult.checks"
            :key="check.key"
            class="test-check"
          >
            <n-tag
              size="small"
              round
              :type="check.ok ? 'success' : 'error'"
              :bordered="false"
            >
              {{ check.ok ? t('aiModels.testCheckOk') : t('aiModels.testCheckFail') }}
            </n-tag>
            <n-el tag="span" class="test-check-name">
              {{
                check.key === 'tools'
                  ? t('aiModels.testCheckTools')
                  : t('aiModels.testCheckChat')
              }}
            </n-el>
            <n-el tag="span" class="test-check-msg">{{ check.message }}</n-el>
            <n-el tag="span" class="test-check-ms">{{ check.ms }} ms</n-el>
          </n-el>
        </n-el>
      </n-alert>
    </n-el>

    <template #footer>
      <n-el class="modal-footer">
        <n-button :loading="testing" :disabled="submitting" @click="handleTest">
          {{ testing ? t('aiModels.testing') : t('aiModels.test') }}
        </n-button>
        <n-space :size="12">
          <n-button :disabled="submitting" @click="close">
            {{ t('common.cancel') }}
          </n-button>
          <n-button type="primary" :loading="submitting" @click="handleSubmit">
            {{ isEdit ? t('common.save') : t('common.create') }}
          </n-button>
        </n-space>
      </n-el>
    </template>
  </n-modal>
</template>

<style scoped>
.block {
  margin-bottom: 14px;
}

.form-hint {
  margin-bottom: 14px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  line-height: 1.6;
}

.form-grid {
  display: grid;
  gap: 0 14px;
}

.form-grid.cols-2 {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

@media (max-width: 560px) {
  .form-grid.cols-2 {
    grid-template-columns: minmax(0, 1fr);
  }
}

.stack {
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: 100%;
}

.full-width {
  width: 100%;
}

.field-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.5;
}

.section-title {
  margin: 6px 0 10px;
  color: var(--eb-text-strong);
  font-size: 13px;
  font-weight: 600;
}

.switch-list {
  display: grid;
  gap: 10px;
  margin-bottom: 18px;
}

.switch-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 10px 12px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.switch-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.switch-copy strong {
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
}

.switch-copy span {
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.5;
}

.test-block {
  margin-top: 12px;
}

.test-summary {
  font-size: 12px;
  line-height: 1.6;
  word-break: break-word;
}

.test-checks {
  display: grid;
  gap: 6px;
  margin-top: 8px;
}

.test-check {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.test-check-name {
  font-weight: 600;
}

.test-check-msg {
  flex: 1;
  min-width: 0;
  word-break: break-word;
}

.test-check-ms {
  color: var(--eb-text-tertiary);
  font-variant-numeric: tabular-nums;
}

.modal-footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
</style>

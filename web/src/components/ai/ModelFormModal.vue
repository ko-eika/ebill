<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules } from 'naive-ui'
import type {
  AiInputType,
  AiModel,
  AiModelWritePayload,
  AiReasoningMapping,
  AiTestResult,
} from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { useAiModelsStore } from '@/stores/ai'
import { CpuIcon } from '@/components/icons'
import FieldLabel from './FieldLabel.vue'
import HintTip from './HintTip.vue'
import SettingsModal from './SettingsModal.vue'
import './ai-form.css'

const INPUT_TYPES: AiInputType[] = ['text', 'image', 'audio', 'video']
const MAX_LEVELS = 12
const MAX_LEVEL_CHARS = 24

const props = defineProps<{
  show: boolean
  model: AiModel | null
  providerId: string
  providerName?: string
  providerDisabled?: boolean
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t, te } = useI18n()
const message = useMessage()
const aiStore = useAiModelsStore()

const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const testing = ref(false)
const errorMessage = ref('')
const testResult = ref<AiTestResult | null>(null)
const testError = ref('')

const form = reactive({
  name: '',
  model: '',
  contextWindow: 32768 as number | null,
  maxOutputTokens: 4096 as number | null,
  inputTypes: ['text'] as AiInputType[],
  supportsTools: true,
  temperature: 0.2 as number | null,
  extraBody: '',
  enabled: true,
  reasoningLevels: [] as string[],
  reasoningMappingText: {} as Record<string, string>,
})

const isEdit = computed(() => props.model !== null)
const title = computed(() =>
  isEdit.value
    ? t('aiModels.modelFormEditTitle')
    : t('aiModels.modelFormCreateTitle'),
)
const submitLabel = computed(() =>
  isEdit.value ? t('common.save') : t('common.create'),
)
const providerLabel = computed(
  () => props.providerName ?? props.model?.providerName ?? '',
)
const formHint = computed(() =>
  t(isEdit.value ? 'aiModels.modelFormEditHint' : 'aiModels.modelFormHint', {
    provider: providerLabel.value,
  }),
)

const inputTypeOptions = computed(() =>
  INPUT_TYPES.map((type) => ({
    value: type,
    label: t(`aiModels.inputTypes.${type}`),
  })),
)

const maxOutputTooLarge = computed(
  () =>
    form.contextWindow !== null &&
    form.contextWindow > 0 &&
    (form.maxOutputTokens ?? 0) > form.contextWindow,
)

function friendlyLevel(level: string): string {
  const key = `aiModels.reasoning.${level}`
  return te(key) ? t(key) : ''
}

function isOffLevel(level: string): boolean {
  const lower = level.toLowerCase()
  return lower === 'off' || lower === 'none'
}

function defaultMappingText(level: string): string {
  const effort = isOffLevel(level) ? 'none' : level
  return JSON.stringify({ reasoning_effort: effort }, null, 2)
}

function prettyJsonOrRaw(raw: string): string {
  const trimmed = raw.trim()
  if (!trimmed) return ''
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2)
  } catch {
    return trimmed
  }
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value)
}

const extraBodyError = computed(() => {
  const raw = form.extraBody.trim()
  if (!raw) return ''
  try {
    return isPlainObject(JSON.parse(raw)) ? '' : t('aiModels.errExtraBody')
  } catch {
    return t('aiModels.errExtraBody')
  }
})

const mappingErrors = computed<Record<string, string>>(() => {
  const errors: Record<string, string> = {}
  for (const level of form.reasoningLevels) {
    const raw = (form.reasoningMappingText[level] ?? '').trim()
    if (!raw) continue
    try {
      if (!isPlainObject(JSON.parse(raw))) {
        errors[level] = t('aiModels.errReasoningMapping')
      }
    } catch {
      errors[level] = t('aiModels.errReasoningMapping')
    }
  }
  return errors
})

const hasMappingErrors = computed(
  () => Object.keys(mappingErrors.value).length > 0,
)

const rules = computed<FormRules>(() => ({
  name: [
    {
      required: true,
      validator: () =>
        form.name.trim().length > 0 || new Error(t('aiModels.reqModelName')),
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
  contextWindow: [
    {
      required: true,
      validator: () => {
        const value = form.contextWindow ?? 0
        if (value < 1024 || value > 4_000_000) {
          return new Error(t('aiModels.errContextWindow'))
        }
        return true
      },
      trigger: ['change', 'blur'],
    },
  ],
  maxOutputTokens: [
    {
      required: true,
      validator: () => {
        const value = form.maxOutputTokens ?? 0
        if (value < 64 || value > 131_072) {
          return new Error(t('aiModels.errMaxOutputRange'))
        }
        return true
      },
      trigger: ['change', 'blur'],
    },
  ],
  inputTypes: [
    {
      required: true,
      validator: () =>
        form.inputTypes.includes('text') || new Error(t('aiModels.errInputTypes')),
      trigger: ['change'],
    },
  ],
}))

function resetTestState() {
  testResult.value = null
  testError.value = ''
}

function applyReasoningLevels(next: string[]) {
  const mappingText = { ...form.reasoningMappingText }
  for (const level of next) {
    if (!(level in mappingText)) {
      mappingText[level] = defaultMappingText(level)
    }
  }
  for (const key of Object.keys(mappingText)) {
    if (!next.includes(key)) delete mappingText[key]
  }
  form.reasoningLevels = next
  form.reasoningMappingText = mappingText
}

/** 推理等级为动态标签：过滤空白 / 超长 / 含空白与控制字符的标签并去重 */
function handleLevelsUpdate(values: Array<string | { label?: string }>) {
  const next: string[] = []
  let invalid = false
  for (const item of values) {
    const raw = typeof item === 'string' ? item : (item.label ?? '')
    const level = raw.trim()
    if (!level) continue
    if (
      level.length > MAX_LEVEL_CHARS ||
      /[\s\u0000-\u001f]/.test(level) ||
      Array.from(level).length > MAX_LEVEL_CHARS
    ) {
      invalid = true
      continue
    }
    if (!next.includes(level)) next.push(level)
  }
  if (next.length > MAX_LEVELS) {
    invalid = true
    next.length = MAX_LEVELS
  }
  if (invalid) message.warning(t('aiModels.errReasoningLevel'))
  applyReasoningLevels(next)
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
      form.model = model.model
      form.contextWindow = model.contextWindow
      form.maxOutputTokens = model.maxOutputTokens
      form.inputTypes = model.inputTypes.includes('text')
        ? [...model.inputTypes]
        : (['text', ...model.inputTypes] as AiInputType[])
      form.supportsTools = model.supportsTools
      form.temperature = model.temperature
      form.extraBody = prettyJsonOrRaw(model.extraBody ?? '')
      form.enabled = model.modelEnabled
      form.reasoningLevels = [...model.reasoningLevels]
      const mappingText: Record<string, string> = {}
      for (const level of model.reasoningLevels) {
        const patch = model.reasoningMapping?.[level]
        mappingText[level] = patch
          ? JSON.stringify(patch, null, 2)
          : defaultMappingText(level)
      }
      form.reasoningMappingText = mappingText
    } else {
      form.name = ''
      form.model = ''
      form.contextWindow = 32768
      form.maxOutputTokens = 4096
      form.inputTypes = ['text']
      form.supportsTools = true
      form.temperature = 0.2
      form.extraBody = ''
      form.enabled = true
      form.reasoningLevels = []
      form.reasoningMappingText = {}
    }
    // 清理上一次打开时可能残留的校验状态
    void formRef.value?.restoreValidation()
  },
  { immediate: true },
)

function resetMapping(level: string) {
  form.reasoningMappingText[level] = defaultMappingText(level)
}

function formatMapping(level: string) {
  const raw = (form.reasoningMappingText[level] ?? '').trim()
  if (!raw) return
  try {
    const parsed: unknown = JSON.parse(raw)
    if (!isPlainObject(parsed)) {
      message.warning(t('aiModels.errReasoningMapping'))
      return
    }
    form.reasoningMappingText[level] = JSON.stringify(parsed, null, 2)
  } catch {
    message.warning(t('aiModels.errReasoningMapping'))
  }
}

function formatExtraBody() {
  const raw = form.extraBody.trim()
  if (!raw) return
  try {
    const parsed: unknown = JSON.parse(raw)
    if (!isPlainObject(parsed)) {
      message.warning(t('aiModels.errExtraBody'))
      return
    }
    form.extraBody = JSON.stringify(parsed, null, 2)
  } catch {
    message.warning(t('aiModels.errExtraBody'))
  }
}

function collectMapping(): AiReasoningMapping | null {
  if (form.reasoningLevels.length === 0) return {}
  const mapping: AiReasoningMapping = {}
  try {
    for (const level of form.reasoningLevels) {
      const raw = (form.reasoningMappingText[level] ?? '').trim()
      const parsed = raw ? JSON.parse(raw) : {}
      if (!isPlainObject(parsed)) return null
      mapping[level] = parsed
    }
  } catch {
    return null
  }
  return mapping
}

function buildPayload(mapping: AiReasoningMapping): AiModelWritePayload {
  return {
    name: form.name.trim(),
    model: form.model.trim(),
    contextWindow: form.contextWindow ?? 32768,
    maxOutputTokens: form.maxOutputTokens ?? 4096,
    inputTypes: [...form.inputTypes],
    supportsTools: form.supportsTools,
    temperature: form.temperature ?? 0.2,
    extraBody: form.extraBody.trim(),
    enabled: form.enabled,
    reasoningLevels: [...form.reasoningLevels],
    reasoningMapping: mapping,
  }
}

/** 校验与表单控件无关的配置项，返回错误文案（合法时为空串） */
function localConfigError(): string {
  if (maxOutputTooLarge.value) return t('aiModels.errMaxOutputTooLarge')
  if (extraBodyError.value) return extraBodyError.value
  if (hasMappingErrors.value) return t('aiModels.errReasoningMapping')
  if (collectMapping() === null) return t('aiModels.errReasoningMapping')
  return ''
}

async function handleTest() {
  if (testing.value) return
  errorMessage.value = ''
  resetTestState()
  if (!form.model.trim()) {
    errorMessage.value = t('aiModels.testNeedModel')
    return
  }
  const configError = localConfigError()
  if (configError) {
    errorMessage.value = configError
    return
  }
  const mapping = collectMapping() ?? {}
  testing.value = true
  try {
    const result = await aiStore.testModel({
      id: props.model?.id,
      providerId: props.providerId,
      model: form.model.trim(),
      supportsTools: form.supportsTools,
      maxOutputTokens: form.maxOutputTokens ?? 4096,
      temperature: form.temperature ?? 0.2,
      extraBody: form.extraBody.trim(),
      reasoningLevels: [...form.reasoningLevels],
      reasoningMapping: mapping,
    })
    testResult.value = result
    if (result.ok) {
      message.success(t('aiModels.testOk', { ms: result.latencyMs }))
    } else {
      message.warning(result.message || t('aiModels.testFail'))
    }
    if (props.model) {
      void aiStore.refreshModel(props.model.id).catch(() => undefined)
    }
  } catch (error) {
    testError.value = getApiErrorMessage(error, t('aiModels.testFailed'))
  } finally {
    testing.value = false
  }
}

async function handleSubmit() {
  if (submitting.value) return
  errorMessage.value = ''
  try {
    await formRef.value?.validate()
  } catch {
    errorMessage.value = t('aiModels.errFormCheck')
    return
  }
  const configError = localConfigError()
  if (configError) {
    errorMessage.value = configError
    return
  }
  const mapping = collectMapping() ?? {}
  const payload = buildPayload(mapping)
  submitting.value = true
  try {
    if (props.model) {
      await aiStore.updateModel(props.model.id, payload)
      message.success(t('aiModels.msgModelUpdated'))
    } else {
      await aiStore.createModel(props.providerId, payload)
      message.success(t('aiModels.msgModelCreated'))
    }
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('aiModels.errSaveModel'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <SettingsModal
    :show="show"
    :title="title"
    :hint="formHint"
    width="720px"
    :error="errorMessage"
    :submitting="submitting"
    :submit-label="submitLabel"
    @update:show="emit('update:show', $event)"
    @submit="handleSubmit"
  >
    <template #subtitle>
      <n-el class="provider-chip">
        <CpuIcon :size="13" />
        <n-el tag="span">{{ providerLabel }}</n-el>
      </n-el>
    </template>
    <template #header-extra>
      <n-el class="ai-enable-toggle">
        <n-el tag="span">{{ t('aiModels.fieldModelEnabled') }}</n-el>
        <HintTip :text="t('aiModels.fieldModelEnabledHint')" />
        <n-switch v-model:value="form.enabled" size="small" />
      </n-el>
    </template>

    <n-alert
      v-if="providerDisabled"
      type="warning"
      :bordered="false"
      class="ai-form-alert"
    >
      {{ t('aiModels.modelFormProviderDisabled') }}
    </n-alert>

    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="left"
      label-align="left"
      :label-width="124"
      :show-require-mark="false"
      class="ai-form"
    >
      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.sectionBasic') }}
          </n-el>
        </n-el>

        <n-form-item path="name">
          <template #label>
            <FieldLabel :label="t('aiModels.fieldModelName')" :required="true" />
          </template>
          <n-input
            v-model:value="form.name"
            :placeholder="t('aiModels.fieldModelNamePh')"
            :maxlength="40"
          />
        </n-form-item>

        <n-form-item path="model">
          <template #label>
            <FieldLabel :label="t('aiModels.fieldModel')" :required="true" />
          </template>
          <n-input
            v-model:value="form.model"
            :placeholder="t('aiModels.fieldModelPh')"
            :maxlength="120"
          />
        </n-form-item>
      </n-el>

      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.sectionLimits') }}
          </n-el>
        </n-el>

        <n-form-item path="contextWindow">
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldContextWindow')"
              :hint="t('aiModels.fieldContextWindowHint')"
              :required="true"
            />
          </template>
          <n-el class="ai-field">
            <n-input-number
              v-model:value="form.contextWindow"
              :min="1024"
              :max="4000000"
              :step="1024"
              :precision="0"
              :show-button="false"
            >
              <template #suffix>tokens</template>
            </n-input-number>
          </n-el>
        </n-form-item>

        <n-form-item path="maxOutputTokens">
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldMaxOutput')"
              :hint="t('aiModels.fieldMaxOutputHint')"
              :required="true"
            />
          </template>
          <n-el class="ai-field">
            <n-input-number
              v-model:value="form.maxOutputTokens"
              :min="64"
              :max="131072"
              :step="256"
              :precision="0"
              :show-button="false"
              :status="maxOutputTooLarge ? 'error' : undefined"
            >
              <template #suffix>tokens</template>
            </n-input-number>
            <n-el v-if="maxOutputTooLarge" class="ai-field-error">
              {{ t('aiModels.errMaxOutputTooLarge') }}
            </n-el>
          </n-el>
        </n-form-item>

        <n-form-item path="inputTypes">
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldInputTypes')"
              :hint="t('aiModels.fieldInputTypesHint')"
              :required="true"
            />
          </template>
          <n-checkbox-group v-model:value="form.inputTypes">
            <n-el class="ai-choice-grid">
              <n-checkbox
                v-for="option in inputTypeOptions"
                :key="option.value"
                :value="option.value"
                :disabled="option.value === 'text'"
              >
                {{ option.label }}
              </n-checkbox>
            </n-el>
          </n-checkbox-group>
        </n-form-item>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldSupportsTools')"
              :hint="t('aiModels.fieldSupportsToolsHint')"
            />
          </template>
          <n-el class="ai-switch-row">
            <n-switch v-model:value="form.supportsTools" />
          </n-el>
        </n-form-item>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldTemperature')"
              :hint="t('aiModels.fieldTemperatureHint')"
            />
          </template>
          <n-el class="ai-field">
            <n-input-number
              v-model:value="form.temperature"
              :min="0"
              :max="2"
              :step="0.1"
              :precision="2"
              :show-button="false"
            />
          </n-el>
        </n-form-item>
      </n-el>

      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.fieldReasoningSection') }}
          </n-el>
          <HintTip :text="t('aiModels.fieldReasoningHint')" />
        </n-el>

        <n-form-item>
          <template #label>
            <FieldLabel :label="t('aiModels.fieldReasoningLevels')" />
          </template>
          <n-el class="ai-tags-field">
            <n-dynamic-tags
              :value="form.reasoningLevels"
              :max="MAX_LEVELS"
              :input-props="{
                placeholder: t('aiModels.fieldReasoningLevelsPh'),
                maxlength: 24,
              }"
              :theme-overrides="{ inputWidth: '160px' }"
              class="level-tags"
              @update:value="handleLevelsUpdate"
            />
          </n-el>
        </n-form-item>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldReasoningMapping')"
              :hint="t('aiModels.fieldReasoningMappingHint')"
            />
          </template>
          <n-el v-if="form.reasoningLevels.length > 0" class="mapping-list">
            <n-el
              v-for="level in form.reasoningLevels"
              :key="level"
              class="mapping-card"
            >
              <n-el class="mapping-head">
                <n-el class="mapping-badges">
                  <n-tag size="small" :bordered="false" type="info">
                    {{ level }}
                  </n-tag>
                  <n-el
                    v-if="friendlyLevel(level)"
                    tag="span"
                    class="mapping-name"
                  >
                    {{ friendlyLevel(level) }}
                  </n-el>
                </n-el>
                <n-el class="mapping-actions">
                  <n-button
                    text
                    size="tiny"
                    :disabled="!form.reasoningMappingText[level]?.trim()"
                    @click="formatMapping(level)"
                  >
                    {{ t('aiModels.mappingFormat') }}
                  </n-button>
                  <n-button
                    text
                    size="tiny"
                    :disabled="
                      form.reasoningMappingText[level] === defaultMappingText(level)
                    "
                    @click="resetMapping(level)"
                  >
                    {{ t('aiModels.mappingReset') }}
                  </n-button>
                </n-el>
              </n-el>
              <n-input
                v-model:value="form.reasoningMappingText[level]"
                type="textarea"
                class="ai-json"
                :status="mappingErrors[level] ? 'error' : undefined"
                :autosize="{ minRows: 2, maxRows: 6 }"
                :placeholder="defaultMappingText(level)"
                :maxlength="2000"
                :input-props="{ spellcheck: 'false', autocomplete: 'off' }"
              />
              <n-el v-if="mappingErrors[level]" class="ai-field-error">
                {{ mappingErrors[level] }}
              </n-el>
            </n-el>
          </n-el>
          <n-el v-else class="mapping-empty">
            {{ t('aiModels.mappingEmptyHint') }}
          </n-el>
        </n-form-item>
      </n-el>

      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.fieldAdvanced') }}
          </n-el>
        </n-el>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldExtraBody')"
              :hint="t('aiModels.fieldExtraBodyHint')"
            />
          </template>
          <n-el class="ai-field">
            <n-input
              v-model:value="form.extraBody"
              type="textarea"
              class="ai-json"
              :status="extraBodyError ? 'error' : undefined"
              :autosize="{ minRows: 2, maxRows: 6 }"
              :placeholder="t('aiModels.fieldExtraBodyPh')"
              :maxlength="4000"
              :input-props="{ spellcheck: 'false', autocomplete: 'off' }"
            />
            <n-el class="ai-json-foot">
              <n-el v-if="extraBodyError" class="ai-field-error">
                {{ extraBodyError }}
              </n-el>
              <n-el v-else />
              <n-button
                text
                size="tiny"
                :disabled="!form.extraBody.trim()"
                @click="formatExtraBody"
              >
                {{ t('aiModels.mappingFormat') }}
              </n-button>
            </n-el>
          </n-el>
        </n-form-item>
      </n-el>

      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.testTitle') }}
          </n-el>
        </n-el>

        <n-el class="test-panel">
          <n-el class="test-head">
            <n-el tag="span" class="test-hint">
              {{ t('aiModels.testSectionHint') }}
            </n-el>
            <n-button
              :loading="testing"
              :disabled="submitting"
              @click="handleTest"
            >
              {{ testing ? t('aiModels.testing') : t('aiModels.test') }}
            </n-button>
          </n-el>

          <n-alert v-if="testError" type="error" :bordered="false">
            {{ testError }}
          </n-alert>

          <n-el
            v-if="testResult"
            class="test-result"
            :class="testResult.ok ? 'is-ok' : 'is-fail'"
          >
            <n-el class="test-summary-row">
              <n-tag
                size="small"
                round
                :bordered="false"
                :type="testResult.ok ? 'success' : 'error'"
              >
                {{
                  testResult.ok
                    ? t('aiModels.testOk', { ms: testResult.latencyMs })
                    : t('aiModels.testFail')
                }}
              </n-tag>
              <n-el tag="span" class="test-summary">
                {{ testResult.message }}
              </n-el>
            </n-el>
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
                  {{
                    check.ok
                      ? t('aiModels.testCheckOk')
                      : t('aiModels.testCheckFail')
                  }}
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
          </n-el>
        </n-el>
      </n-el>
    </n-form>
  </SettingsModal>
</template>

<style scoped>
.provider-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 1px 8px;
  border: 1px solid var(--eb-border);
  border-radius: 6px;
  background: var(--eb-surface-soft);
  color: var(--eb-text-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.level-tags {
  width: 100%;
}

.mapping-list {
  display: grid;
  gap: 8px;
  width: 100%;
}

.mapping-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  padding: 10px 12px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.mapping-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 4px 12px;
}

.mapping-badges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.mapping-name {
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.mapping-actions {
  display: flex;
  align-items: center;
  gap: 4px 10px;
  flex-shrink: 0;
}

.mapping-empty {
  width: 100%;
  min-height: 34px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.6;
  display: flex;
  align-items: center;
}

.test-panel {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}

.test-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 16px;
}

.test-hint {
  flex: 1;
  min-width: 180px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  line-height: 1.6;
}

.test-result {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px solid var(--eb-border-soft);
}

.test-summary-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.test-summary {
  flex: 1;
  min-width: 160px;
  color: var(--eb-text);
  font-size: 12px;
  line-height: 1.6;
  word-break: break-word;
}

.test-checks {
  display: grid;
  gap: 6px;
}

.test-check {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.test-check-name {
  color: var(--eb-text);
  font-weight: 600;
}

.test-check-msg {
  flex: 1;
  min-width: 120px;
  word-break: break-word;
}

.test-check-ms {
  flex-shrink: 0;
  color: var(--eb-text-tertiary);
  font-variant-numeric: tabular-nums;
}
</style>

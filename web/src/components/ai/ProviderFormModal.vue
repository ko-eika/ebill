<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useMessage, type FormInst, type FormRules, type SelectOption } from 'naive-ui'
import type {
  AiModelVisibility,
  AiProvider,
  AiProviderWritePayload,
} from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { useAiModelsStore } from '@/stores/ai'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import FieldLabel from './FieldLabel.vue'
import HintTip from './HintTip.vue'
import SettingsModal from './SettingsModal.vue'
import './ai-form.css'

const props = defineProps<{
  show: boolean
  provider: AiProvider | null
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
const errorMessage = ref('')

const form = reactive({
  name: '',
  protocol: 'openai',
  baseUrl: '',
  apiKey: '',
  clearApiKey: false,
  enabled: true,
  visibility: 'private' as AiModelVisibility,
  sharedUserIds: [] as string[],
})

const isEdit = computed(() => props.provider !== null)
const title = computed(() =>
  isEdit.value
    ? t('aiModels.providerFormEditTitle')
    : t('aiModels.providerFormCreateTitle'),
)
const submitLabel = computed(() =>
  isEdit.value ? t('common.save') : t('common.create'),
)
const hasStoredKey = computed(() => props.provider?.hasApiKey === true)

const apiKeyPlaceholder = computed(() => {
  if (!isEdit.value) return t('aiModels.fieldApiKeyPhNew')
  return hasStoredKey.value
    ? t('aiModels.fieldApiKeyPhEdit')
    : t('aiModels.fieldApiKeyPhEditNoKey')
})

const protocolOptions = computed(() => [
  { value: 'openai', label: t('aiModels.protocolOpenai') },
])

const visibilityOptions = computed<Array<{ value: AiModelVisibility; label: string }>>(
  () => [
    { value: 'private', label: t('aiModels.visibilityPrivate') },
    { value: 'shared', label: t('aiModels.visibilityShared') },
    { value: 'public', label: t('aiModels.visibilityPublic') },
  ],
)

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
        form.name.trim().length > 0 || new Error(t('aiModels.reqProviderName')),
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

watch(
  () => props.show,
  (show) => {
    if (!show) return
    errorMessage.value = ''
    if (props.provider) {
      const provider = props.provider
      form.name = provider.name
      form.protocol = provider.protocol || 'openai'
      form.baseUrl = provider.baseUrl ?? ''
      form.apiKey = ''
      form.clearApiKey = false
      form.enabled = provider.enabled
      form.visibility = provider.visibility
      form.sharedUserIds = [...provider.sharedUserIds]
    } else {
      form.name = ''
      form.protocol = 'openai'
      form.baseUrl = ''
      form.apiKey = ''
      form.clearApiKey = false
      form.enabled = true
      form.visibility = 'private'
      form.sharedUserIds = []
    }
    if (form.visibility === 'shared') {
      void ledgerStore.ensureDirectory().catch(() => undefined)
    }
    void formRef.value?.restoreValidation()
  },
  { immediate: true },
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

function buildPayload(): AiProviderWritePayload {
  const payload: AiProviderWritePayload = {
    name: form.name.trim(),
    protocol: form.protocol,
    baseUrl: form.baseUrl.trim(),
    enabled: form.enabled,
    visibility: form.visibility,
    sharedUserIds: form.visibility === 'shared' ? [...form.sharedUserIds] : [],
  }
  const key = form.apiKey.trim()
  if (key) payload.apiKey = key
  if (form.clearApiKey) payload.clearApiKey = true
  return payload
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
  submitting.value = true
  try {
    const payload = buildPayload()
    if (props.provider) {
      await aiStore.updateProvider(props.provider.id, payload)
      message.success(t('aiModels.msgProviderUpdated'))
    } else {
      await aiStore.createProvider(payload)
      message.success(t('aiModels.msgProviderCreated'))
    }
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('aiModels.errSaveProvider'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <SettingsModal
    :show="show"
    :title="title"
    :hint="t('aiModels.providerFormHint')"
    width="620px"
    :error="errorMessage"
    :submitting="submitting"
    :submit-label="submitLabel"
    @update:show="emit('update:show', $event)"
    @submit="handleSubmit"
  >
    <template #header-extra>
      <n-el class="ai-enable-toggle">
        <n-el tag="span">{{ t('aiModels.fieldProviderEnabled') }}</n-el>
        <HintTip :text="t('aiModels.fieldProviderEnabledHint')" />
        <n-switch v-model:value="form.enabled" size="small" />
      </n-el>
    </template>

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
            {{ t('aiModels.sectionConnection') }}
          </n-el>
        </n-el>

        <n-form-item path="name">
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldProviderName')"
              :required="true"
            />
          </template>
          <n-input
            v-model:value="form.name"
            :placeholder="t('aiModels.fieldProviderNamePh')"
            :maxlength="60"
          />
        </n-form-item>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldProtocol')"
              :hint="t('aiModels.fieldProtocolHint')"
            />
          </template>
          <n-select
            v-model:value="form.protocol"
            :options="protocolOptions"
            :consistent-menu-width="false"
          />
        </n-form-item>

        <n-form-item path="baseUrl">
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldBaseUrl')"
              :hint="t('aiModels.fieldBaseUrlHint')"
              :required="true"
            />
          </template>
          <n-input
            v-model:value="form.baseUrl"
            :placeholder="t('aiModels.fieldBaseUrlPh')"
            :maxlength="300"
          />
        </n-form-item>

        <n-form-item>
          <template #label>
            <FieldLabel
              :label="t('aiModels.fieldApiKey')"
              :hint="t('aiModels.fieldApiKeyHint')"
            />
          </template>
          <n-el class="ai-field">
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
      </n-el>

      <n-el class="ai-section">
        <n-el class="ai-section-head">
          <n-el class="ai-section-bar" />
          <n-el tag="span" class="ai-section-title">
            {{ t('aiModels.sectionAccess') }}
          </n-el>
          <HintTip :text="t('aiModels.providerVisibilityHint')" />
        </n-el>

        <n-form-item>
          <template #label>
            <FieldLabel :label="t('aiModels.fieldVisibility')" />
          </template>
          <n-el class="ai-check-row">
            <n-radio-group v-model:value="form.visibility">
              <n-radio-button
                v-for="option in visibilityOptions"
                :key="option.value"
                :value="option.value"
              >
                {{ option.label }}
              </n-radio-button>
            </n-radio-group>
          </n-el>
        </n-form-item>

        <n-form-item v-if="form.visibility === 'shared'">
          <template #label>
            <FieldLabel :label="t('aiModels.fieldSharedUsers')" />
          </template>
          <n-select
            v-model:value="form.sharedUserIds"
            multiple
            filterable
            :options="sharedUserOptions"
            :placeholder="t('aiModels.fieldSharedUsersPh')"
            :max-tag-count="4"
          />
          <template #feedback>
            <n-el v-if="sharedUserOptions.length === 0" class="ai-field-hint">
              {{ t('aiModels.fieldSharedUsersEmpty') }}
            </n-el>
          </template>
        </n-form-item>
      </n-el>
    </n-form>
  </SettingsModal>
</template>

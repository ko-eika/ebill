<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useDialog, useMessage } from 'naive-ui'
import ModelFormModal from '@/components/ai/ModelFormModal.vue'
import ProviderFormModal from '@/components/ai/ProviderFormModal.vue'
import { CpuIcon, PlusIcon, SparklesIcon } from '@/components/icons'
import type { AiModel, AiProvider } from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { useAiModelsStore } from '@/stores/ai'

const { t, te, locale } = useI18n()
const router = useRouter()
const message = useMessage()
const dialog = useDialog()
const store = useAiModelsStore()

const showProviderForm = ref(false)
const editingProvider = ref<AiProvider | null>(null)

const showModelForm = ref(false)
const editingModel = ref<AiModel | null>(null)
const modelProviderId = ref('')
const modelProviderName = ref('')
const modelProviderDisabled = ref(false)

const testingId = ref<string | null>(null)
const settingDefaultId = ref<string | null>(null)

const mineCount = computed(
  () => store.models.filter((model) => model.isOwner).length,
)
const otherCount = computed(() => store.models.length - mineCount.value)

/** 按供应商分组展示：默认模型所在供应商优先，其次自己的供应商，再按创建时间 */
const providerGroups = computed(() => {
  const byProvider = new Map<string, AiModel[]>()
  for (const model of store.models) {
    const list = byProvider.get(model.providerId)
    if (list) list.push(model)
    else byProvider.set(model.providerId, [model])
  }
  return [...store.providers]
    .sort((a, b) => {
      const aDefault = (byProvider.get(a.id) ?? []).some(
        (model) => model.id === store.effectiveDefaultId,
      )
        ? 1
        : 0
      const bDefault = (byProvider.get(b.id) ?? []).some(
        (model) => model.id === store.effectiveDefaultId,
      )
        ? 1
        : 0
      if (aDefault !== bDefault) return bDefault - aDefault
      const aOwner = a.isOwner ? 1 : 0
      const bOwner = b.isOwner ? 1 : 0
      if (aOwner !== bOwner) return bOwner - aOwner
      return a.createdAt.localeCompare(b.createdAt)
    })
    .map((provider) => ({
      provider,
      models: [...(byProvider.get(provider.id) ?? [])].sort((a, b) => {
        const aDefault = a.id === store.effectiveDefaultId ? 1 : 0
        const bDefault = b.id === store.effectiveDefaultId ? 1 : 0
        if (aDefault !== bDefault) return bDefault - aDefault
        return a.createdAt.localeCompare(b.createdAt)
      }),
    }))
})

function visibilityTagType(
  visibility: AiProvider['visibility'],
): 'default' | 'info' | 'success' {
  if (visibility === 'public') return 'success'
  if (visibility === 'shared') return 'info'
  return 'default'
}

function visibilityLabel(provider: AiProvider): string {
  if (provider.visibility === 'public') return t('aiModels.visibilityPublic')
  if (provider.visibility === 'shared') return t('aiModels.visibilityShared')
  return t('aiModels.visibilityPrivate')
}

function formatNumber(value: number): string {
  return new Intl.NumberFormat(locale.value).format(value)
}

function formatDateTime(value: string | null): string {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return new Intl.DateTimeFormat(locale.value, {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  }).format(date)
}

function inputTypeLabel(type: string): string {
  return t(`aiModels.inputTypes.${type}`)
}

function reasoningLabel(level: string): string {
  const key = `aiModels.reasoning.${level}`
  return te(key) ? t(key) : level
}

function reasoningText(model: AiModel): string {
  if (model.reasoningLevels.length === 0) {
    return t('aiModels.metaReasoningNone')
  }
  return t('aiModels.metaReasoning', {
    levels: model.reasoningLevels.map(reasoningLabel).join(' / '),
  })
}

async function loadModels() {
  await store.ensureLoaded(true)
}

function openCreateProvider() {
  editingProvider.value = null
  showProviderForm.value = true
}

function openEditProvider(provider: AiProvider) {
  editingProvider.value = provider
  showProviderForm.value = true
}

function openCreateModel(provider: AiProvider) {
  editingModel.value = null
  modelProviderId.value = provider.id
  modelProviderName.value = provider.name
  modelProviderDisabled.value = !provider.enabled
  showModelForm.value = true
}

function openEditModel(model: AiModel) {
  editingModel.value = model
  modelProviderId.value = model.providerId
  modelProviderName.value = model.providerName
  modelProviderDisabled.value = !model.providerEnabled
  showModelForm.value = true
}

function protocolLabel(protocol: string): string {
  return protocol === 'openai' ? t('aiModels.protocolOpenaiShort') : protocol
}

async function handleSetDefault(model: AiModel) {
  if (settingDefaultId.value) return
  settingDefaultId.value = model.id
  try {
    await store.setDefaultModel(model.id)
    message.success(t('aiModels.msgDefaultSet'))
  } catch (error) {
    message.error(getApiErrorMessage(error, t('aiModels.errDefault')))
  } finally {
    settingDefaultId.value = null
  }
}

async function handleTest(model: AiModel) {
  if (testingId.value) return
  testingId.value = model.id
  try {
    const result = await store.testModel({ id: model.id })
    await store.refreshModel(model.id)
    if (result.ok) {
      message.success(t('aiModels.testOk', { ms: result.latencyMs }))
    } else {
      message.warning(result.message || t('aiModels.testFail'))
    }
  } catch (error) {
    message.error(getApiErrorMessage(error, t('aiModels.testFailed')))
  } finally {
    testingId.value = null
  }
}

function confirmDeleteModel(model: AiModel) {
  dialog.warning({
    title: t('aiModels.confirmDeleteTitle'),
    content: t('aiModels.confirmDelete', { name: model.name }),
    positiveText: t('aiModels.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await store.deleteModel(model.id)
        message.success(t('aiModels.msgDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('aiModels.errDelete')))
      }
    },
  })
}

function confirmDeleteProvider(provider: AiProvider, count: number) {
  dialog.warning({
    title: t('aiModels.confirmDeleteProviderTitle'),
    content: t('aiModels.confirmDeleteProvider', {
      name: provider.name,
      count,
    }),
    positiveText: t('aiModels.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await store.deleteProvider(provider.id)
        message.success(t('aiModels.msgProviderDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('aiModels.errDeleteProvider')))
      }
    },
  })
}

onMounted(() => {
  void loadModels()
})
</script>

<template>
  <n-el class="models-page">
    <n-el tag="header" class="page-head">
      <n-el>
        <n-el tag="h2">{{ t('aiModels.title') }}</n-el>
        <n-el tag="p">
          {{
            t('aiModels.summary', {
              providers: store.providers.length,
              models: store.models.length,
              mine: mineCount,
              others: otherCount,
            })
          }}
        </n-el>
      </n-el>
      <n-space :size="10" wrap>
        <n-button quaternary @click="router.push('/ai/assistant')">
          <template #icon><SparklesIcon :size="16" /></template>
          {{ t('aiModels.assistant') }}
        </n-button>
        <n-button type="primary" @click="openCreateProvider">
          <template #icon><PlusIcon :size="16" /></template>
          {{ t('aiModels.createProvider') }}
        </n-button>
      </n-space>
    </n-el>

    <n-alert v-if="store.loadError" type="error" :bordered="false">
      <n-flex justify="space-between" align="center">
        <n-el tag="span">{{ store.loadError }}</n-el>
        <n-button text type="error" @click="loadModels">
          {{ t('common.retry') }}
        </n-button>
      </n-flex>
    </n-alert>

    <n-spin :show="store.loading && !store.loaded">
      <n-el
        v-if="store.loaded && store.providers.length === 0"
        class="empty-card"
      >
        <n-el class="empty-icon"><CpuIcon :size="30" /></n-el>
        <n-el tag="h3">{{ t('aiModels.empty') }}</n-el>
        <n-el tag="p">{{ t('aiModels.emptyHint') }}</n-el>
        <n-el tag="code" class="empty-example">{{
          t('aiModels.emptyExample')
        }}</n-el>
        <n-button type="primary" @click="openCreateProvider">
          <template #icon><PlusIcon :size="16" /></template>
          {{ t('aiModels.createProvider') }}
        </n-button>
      </n-el>

      <n-el v-else class="provider-list">
        <n-el
          v-for="group in providerGroups"
          :key="group.provider.id"
          tag="section"
          class="provider-card"
          :class="{ 'is-disabled': !group.provider.enabled }"
        >
          <n-el class="provider-head">
            <n-el class="provider-title">
              <n-el
                class="provider-icon"
                :class="{ 'is-muted': !group.provider.enabled }"
              >
                <CpuIcon :size="18" />
              </n-el>
              <n-el class="provider-copy">
                <n-el class="provider-name-line">
                  <n-el tag="strong">{{ group.provider.name }}</n-el>
                  <n-tag
                    size="small"
                    round
                    :bordered="false"
                    :type="visibilityTagType(group.provider.visibility)"
                  >
                    {{ visibilityLabel(group.provider) }}
                  </n-tag>
                  <n-tag
                    v-if="!group.provider.enabled"
                    size="small"
                    round
                    :bordered="false"
                    type="warning"
                  >
                    {{ t('aiModels.providerDisabledTag') }}
                  </n-tag>
                  <n-tag
                    v-if="group.provider.isOwner && !group.provider.hasApiKey"
                    size="small"
                    round
                    :bordered="false"
                  >
                    {{ t('aiModels.capNoKey') }}
                  </n-tag>
                </n-el>
                <n-el class="provider-meta">
                  <n-el tag="span">
                    {{
                      group.provider.isOwner
                        ? group.provider.ownerName
                        : t('aiModels.sharedFrom', {
                            name: group.provider.ownerName,
                          })
                    }}
                  </n-el>
                  <n-el tag="span" class="meta-dot">·</n-el>
                  <n-el tag="span">{{ protocolLabel(group.provider.protocol) }}</n-el>
                  <n-el tag="span" class="meta-dot">·</n-el>
                  <n-el tag="span">
                    {{
                      t('aiModels.modelCount', { n: group.models.length })
                    }}
                  </n-el>
                  <template
                    v-if="group.provider.isOwner && group.provider.baseUrl"
                  >
                    <n-el tag="span" class="meta-dot">·</n-el>
                    <n-el tag="span" class="provider-url">{{
                      group.provider.baseUrl
                    }}</n-el>
                  </template>
                </n-el>
              </n-el>
            </n-el>
            <n-el v-if="group.provider.isOwner" class="provider-actions">
              <n-button
                size="small"
                type="primary"
                secondary
                @click="openCreateModel(group.provider)"
              >
                <template #icon><PlusIcon :size="14" /></template>
                {{ t('aiModels.createModel') }}
              </n-button>
              <n-button size="small" quaternary @click="openEditProvider(group.provider)">
                {{ t('aiModels.edit') }}
              </n-button>
              <n-button
                size="small"
                quaternary
                type="error"
                @click="confirmDeleteProvider(group.provider, group.models.length)"
              >
                {{ t('aiModels.delete') }}
              </n-button>
            </n-el>
          </n-el>

          <n-el v-if="group.models.length === 0" class="provider-empty">
            {{ t('aiModels.providerModelsEmpty') }}
          </n-el>

          <n-el v-else class="model-list">
            <n-el
              v-for="model in group.models"
              :key="model.id"
              tag="article"
              class="model-row"
              :class="{ 'is-off': !model.enabled }"
            >
              <n-el class="model-main">
                <n-el class="model-head">
                  <n-el tag="strong" class="model-name">{{ model.name }}</n-el>
                  <n-tag
                    v-if="!model.modelEnabled"
                    size="small"
                    round
                    :bordered="false"
                    type="warning"
                  >
                    {{ t('aiModels.modelDisabledTag') }}
                  </n-tag>
                  <n-tag
                    v-if="!model.enabled && model.modelEnabled"
                    size="small"
                    round
                    :bordered="false"
                    type="warning"
                  >
                    {{ t('aiModels.providerDisabledTag') }}
                  </n-tag>
                </n-el>
                <n-el class="model-line">
                  <n-el tag="code" class="model-id">{{ model.model }}</n-el>
                  <n-tag
                    v-for="type in model.inputTypes"
                    :key="type"
                    size="small"
                    :bordered="false"
                  >
                    {{ inputTypeLabel(type) }}
                  </n-tag>
                  <n-tag
                    v-if="model.supportsTools"
                    size="small"
                    :bordered="false"
                    type="info"
                  >
                    {{ t('aiModels.capTools') }}
                  </n-tag>
                </n-el>
                <n-el class="model-meta">
                  <n-el tag="span">
                    {{
                      t('aiModels.metaContext', {
                        context: formatNumber(model.contextWindow),
                        output: formatNumber(model.maxOutputTokens),
                      })
                    }}
                  </n-el>
                  <n-el tag="span" class="meta-dot">·</n-el>
                  <n-el tag="span">{{ reasoningText(model) }}</n-el>
                </n-el>
                <n-el class="test-line">
                  <n-el
                    tag="span"
                    class="test-dot"
                    :class="
                      model.lastTestOk === true
                        ? 'is-ok'
                        : model.lastTestOk === false
                          ? 'is-fail'
                          : 'is-none'
                    "
                  />
                  <n-el tag="span" class="test-text">
                    <template v-if="model.lastTestOk === true">
                      {{ model.lastTestMessage || t('aiModels.lastTestNever') }}
                    </template>
                    <template v-else-if="model.lastTestOk === false">
                      {{ t('aiModels.lastTestFail') }} ·
                      {{ model.lastTestMessage }}
                    </template>
                    <template v-else>{{ t('aiModels.lastTestNever') }}</template>
                  </n-el>
                  <n-el v-if="model.lastTestAt" tag="span" class="test-time">
                    {{ formatDateTime(model.lastTestAt) }}
                  </n-el>
                </n-el>
              </n-el>

              <n-el class="model-actions">
                <template v-if="model.isOwner">
                  <n-button
                    size="small"
                    quaternary
                    :loading="testingId === model.id"
                    @click="handleTest(model)"
                  >
                    {{
                      testingId === model.id
                        ? t('aiModels.testing')
                        : t('aiModels.test')
                    }}
                  </n-button>
                  <n-button size="small" quaternary @click="openEditModel(model)">
                    {{ t('aiModels.edit') }}
                  </n-button>
                  <n-button
                    size="small"
                    quaternary
                    type="error"
                    @click="confirmDeleteModel(model)"
                  >
                    {{ t('aiModels.delete') }}
                  </n-button>
                </template>
                <n-tag
                  v-if="model.id === store.effectiveDefaultId"
                  size="small"
                  :bordered="false"
                >
                  {{ t('aiModels.currentDefault') }}
                </n-tag>
                <n-button
                  v-else-if="model.enabled"
                  size="small"
                  type="primary"
                  secondary
                  :loading="settingDefaultId === model.id"
                  @click="handleSetDefault(model)"
                >
                  {{ t('aiModels.defaultAction') }}
                </n-button>
              </n-el>
            </n-el>
          </n-el>
        </n-el>
      </n-el>
    </n-spin>

    <ProviderFormModal
      v-model:show="showProviderForm"
      :provider="editingProvider"
    />
    <ModelFormModal
      v-model:show="showModelForm"
      :model="editingModel"
      :provider-id="modelProviderId"
      :provider-name="modelProviderName"
      :provider-disabled="modelProviderDisabled"
    />
  </n-el>
</template>

<style scoped>
.models-page {
  display: grid;
  gap: 16px;
  width: 100%;
}

.page-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
}

.page-head h2 {
  margin: 0;
  font-size: 20px;
  letter-spacing: -0.01em;
}

.page-head p {
  margin: 6px 0 0;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.empty-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 48px 24px;
  border: 1px dashed var(--eb-border);
  border-radius: 16px;
  background: var(--eb-surface);
  text-align: center;
}

.empty-icon {
  display: grid;
  place-items: center;
  width: 64px;
  height: 64px;
  border-radius: 18px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary);
}

.empty-card h3 {
  margin: 6px 0 0;
  font-size: 16px;
}

.empty-card p {
  margin: 0;
  max-width: 460px;
  color: var(--eb-text-secondary);
  font-size: 13px;
  line-height: 1.6;
}

.empty-example {
  max-width: 100%;
  padding: 6px 10px;
  border-radius: 8px;
  background: var(--eb-surface-soft);
  color: var(--eb-text-secondary);
  font-size: 12px;
  word-break: break-all;
}

.provider-list {
  display: grid;
  gap: 16px;
}

.provider-card {
  display: grid;
  gap: 12px;
  min-width: 0;
  padding: 16px;
  border: 1px solid var(--eb-border);
  border-radius: 14px;
  background: var(--eb-surface);
  transition:
    border-color 0.18s ease,
    box-shadow 0.18s ease;
}

.provider-card:hover {
  border-color: var(--eb-primary);
  box-shadow: 0 6px 18px var(--eb-shadow);
}

.provider-card.is-disabled {
  opacity: 0.82;
}

.provider-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px 16px;
}

.provider-title {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.provider-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 38px;
  height: 38px;
  border-radius: 12px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary);
}

.provider-icon.is-muted {
  background: var(--eb-surface-soft);
  color: var(--eb-text-tertiary);
}

.provider-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.provider-name-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.provider-name-line strong {
  color: var(--eb-text);
  font-size: 15px;
  overflow-wrap: anywhere;
}

.provider-meta,
.model-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 6px;
  min-width: 0;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.provider-url {
  overflow: hidden;
  max-width: 320px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.meta-dot {
  color: var(--eb-text-tertiary);
}

.provider-actions,
.model-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.provider-empty {
  padding: 14px;
  border: 1px dashed var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
  color: var(--eb-text-tertiary);
  font-size: 12px;
  text-align: center;
}

.model-list {
  display: grid;
  gap: 8px;
}

.model-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 16px;
  min-width: 0;
  padding: 12px 14px;
  border: 1px solid var(--eb-border-soft);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}

.model-row.is-off {
  opacity: 0.72;
}

.model-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 6px;
  min-width: 200px;
}

.model-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.model-name {
  color: var(--eb-text);
  font-size: 14px;
  overflow-wrap: anywhere;
}

.model-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.model-id {
  align-self: flex-start;
  max-width: 100%;
  padding: 2px 7px;
  border-radius: 6px;
  background: var(--eb-surface);
  color: var(--eb-text-strong);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.test-line {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.test-dot {
  flex-shrink: 0;
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: var(--eb-text-tertiary);
}

.test-dot.is-ok {
  background: var(--eb-success);
}

.test-dot.is-fail {
  background: var(--eb-error);
}

.test-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.test-time {
  flex-shrink: 0;
  color: var(--eb-text-tertiary);
  font-variant-numeric: tabular-nums;
}

@media (max-width: 640px) {
  .provider-url {
    max-width: 100%;
  }

  .model-row {
    align-items: flex-start;
    flex-direction: column;
  }

  .model-actions {
    width: 100%;
  }
}
</style>

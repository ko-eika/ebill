<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useDialog, useMessage } from 'naive-ui'
import ModelFormModal from '@/components/ai/ModelFormModal.vue'
import { CpuIcon, PlusIcon, SparklesIcon } from '@/components/icons'
import type { AiModel } from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { useAiModelsStore } from '@/stores/ai'

const { t, locale } = useI18n()
const router = useRouter()
const message = useMessage()
const dialog = useDialog()
const store = useAiModelsStore()

const showForm = ref(false)
const editing = ref<AiModel | null>(null)
const testingId = ref<string | null>(null)
const settingDefaultId = ref<string | null>(null)

const mineCount = computed(
  () => store.models.filter((model) => model.isOwner).length,
)
const otherCount = computed(() => store.models.length - mineCount.value)

const sortedModels = computed(() =>
  [...store.models].sort((a, b) => {
    const aDefault = a.id === store.effectiveDefaultId ? 1 : 0
    const bDefault = b.id === store.effectiveDefaultId ? 1 : 0
    if (aDefault !== bDefault) return bDefault - aDefault
    const aOwner = a.isOwner ? 1 : 0
    const bOwner = b.isOwner ? 1 : 0
    if (aOwner !== bOwner) return bOwner - aOwner
    return b.createdAt.localeCompare(a.createdAt)
  }),
)

function visibilityTagType(
  visibility: AiModel['visibility'],
): 'default' | 'info' | 'success' {
  if (visibility === 'public') return 'success'
  if (visibility === 'shared') return 'info'
  return 'default'
}

function visibilityLabel(model: AiModel): string {
  if (model.visibility === 'public') return t('aiModels.visibilityPublic')
  if (model.visibility === 'shared') return t('aiModels.visibilityShared')
  return t('aiModels.visibilityPrivate')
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

async function loadModels() {
  await store.ensureLoaded(true)
}

function openCreate() {
  editing.value = null
  showForm.value = true
}

function openEdit(model: AiModel) {
  editing.value = model
  showForm.value = true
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

function confirmDelete(model: AiModel) {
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
              n: store.models.length,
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
        <n-button type="primary" @click="openCreate">
          <template #icon><PlusIcon :size="16" /></template>
          {{ t('aiModels.create') }}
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
      <n-el v-if="store.loaded && store.models.length === 0" class="empty-card">
        <n-el class="empty-icon"><CpuIcon :size="30" /></n-el>
        <n-el tag="h3">{{ t('aiModels.empty') }}</n-el>
        <n-el tag="p">{{ t('aiModels.emptyHint') }}</n-el>
        <n-el tag="code" class="empty-example">{{
          t('aiModels.emptyExample')
        }}</n-el>
        <n-button type="primary" @click="openCreate">
          <template #icon><PlusIcon :size="16" /></template>
          {{ t('aiModels.create') }}
        </n-button>
      </n-el>

      <n-el v-else class="model-grid">
        <n-el
          v-for="model in sortedModels"
          :key="model.id"
          tag="article"
          class="model-card"
          :class="{ 'is-disabled': !model.enabled }"
        >
          <n-el class="card-head">
            <n-el class="card-title">
              <n-el class="card-icon" :class="{ 'is-muted': !model.enabled }">
                <CpuIcon :size="18" />
              </n-el>
              <n-el class="card-name">
                <n-el tag="strong">{{ model.name }}</n-el>
                <n-el tag="span" class="card-owner">
                  {{
                    model.isOwner
                      ? model.ownerName
                      : t('aiModels.sharedFrom', { name: model.ownerName })
                  }}
                </n-el>
              </n-el>
            </n-el>
            <n-el class="card-tags">
              <n-tag
                v-if="model.id === store.effectiveDefaultId"
                size="small"
                round
                type="primary"
                :bordered="false"
              >
                {{ t('aiModels.defaultBadge') }}
              </n-tag>
              <n-tag
                size="small"
                round
                :bordered="false"
                :type="visibilityTagType(model.visibility)"
              >
                {{ visibilityLabel(model) }}
              </n-tag>
              <n-tag
                v-if="!model.enabled"
                size="small"
                round
                :bordered="false"
                type="warning"
              >
                {{ t('aiModels.disabledTag') }}
              </n-tag>
            </n-el>
          </n-el>

          <n-el class="card-body">
            <n-el tag="code" class="model-id">{{ model.model }}</n-el>
            <n-el v-if="model.isOwner && model.baseUrl" class="base-url">
              {{ model.baseUrl }}
            </n-el>

            <n-el class="cap-row">
              <n-tag
                v-if="model.supportsTools"
                size="small"
                :bordered="false"
                type="info"
              >
                {{ t('aiModels.capTools') }}
              </n-tag>
              <n-tag
                v-if="model.supportsVision"
                size="small"
                :bordered="false"
                type="success"
              >
                {{ t('aiModels.capVision') }}
              </n-tag>
              <n-tag
                v-if="model.reasoning"
                size="small"
                :bordered="false"
                type="warning"
              >
                {{ t('aiModels.capReasoning') }}
              </n-tag>
              <n-tag
                v-if="model.isOwner && !model.hasApiKey"
                size="small"
                :bordered="false"
              >
                {{ t('aiModels.capNoKey') }}
              </n-tag>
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

          <n-el class="card-actions">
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
              <n-button size="small" quaternary @click="openEdit(model)">
                {{ t('aiModels.edit') }}
              </n-button>
              <n-button
                size="small"
                quaternary
                type="error"
                @click="confirmDelete(model)"
              >
                {{ t('aiModels.delete') }}
              </n-button>
            </template>
            <n-el class="card-actions-spacer" />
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
    </n-spin>

    <ModelFormModal
      v-model:show="showForm"
      :model="editing"
      @saved="loadModels"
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

.model-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  gap: 16px;
}

.model-card {
  display: flex;
  flex-direction: column;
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

.model-card:hover {
  border-color: var(--eb-primary);
  box-shadow: 0 6px 18px var(--eb-shadow);
}

.model-card.is-disabled {
  opacity: 0.78;
}

.card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
}

.card-title {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.card-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 38px;
  height: 38px;
  border-radius: 12px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary);
}

.card-icon.is-muted {
  background: var(--eb-surface-soft);
  color: var(--eb-text-tertiary);
}

.card-name {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.card-name strong {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 15px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.card-owner {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.card-tags {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 4px;
  flex-shrink: 0;
}

.card-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.model-id {
  align-self: flex-start;
  max-width: 100%;
  padding: 3px 8px;
  border-radius: 6px;
  background: var(--eb-surface-soft);
  color: var(--eb-text-strong);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.base-url {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cap-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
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

.card-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  margin-top: auto;
  padding-top: 10px;
  border-top: 1px solid var(--eb-border-soft);
}

.card-actions-spacer {
  flex: 1;
}

@media (max-width: 560px) {
  .model-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>

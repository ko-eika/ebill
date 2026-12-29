<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useMessage, type UploadFileInfo } from 'naive-ui'
import {
  fetchImportPlan,
  importLedger,
  previewEbillMembers,
  type EbillImportMode,
  type EbillPreview,
  type ImportDecision,
  type ImportDecisions,
  type ImportPlan,
  type ImportSectionKey,
} from '@/api/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import ImportPlanWorkspace from './ImportPlanWorkspace.vue'

const props = defineProps<{ show: boolean; initialLedgerId?: string }>()
const emit = defineEmits<{ 'update:show': [value: boolean]; imported: [] }>()

const { t } = useI18n()
const message = useMessage()
const store = useLedgerStore()
const auth = useAuthStore()
const router = useRouter()

const file = ref<File | null>(null)
const fileList = ref<UploadFileInfo[]>([])
const basicPreview = ref<EbillPreview | null>(null)
const plan = ref<ImportPlan | null>(null)
const mode = ref<EbillImportMode>('new')
const targetLedgerId = ref<string | null>(null)
const bindMemberId = ref<string | null>(null)
const decisions = ref<ImportDecisions>({})
const loadingPlan = ref(false)
const saving = ref(false)
const parseError = ref('')

const SECTIONS: ImportSectionKey[] = [
  'bills',
  'settlements',
  'members',
  'categories',
  'attachmentFolders',
  'attachments',
]

const isNew = computed(() => mode.value === 'new')
const ownedLedgers = computed(() =>
  store.myLedgers.filter((l) => l.members.some((m) => m.userId === auth.user?.id && m.role === 'owner')),
)
const targetOptions = computed(() =>
  (plan.value?.targetLedgers ?? ownedLedgers.value.map((l) => ({ id: l.id, name: l.name, updatedAt: l.updatedAt })))
    .map((l) => ({ label: l.name, value: l.id })),
)
const bindOptions = computed(() =>
  (plan.value?.bindMemberOptions ?? basicPreview.value?.members ?? []).map((m) => ({
    label: m.name,
    value: m.id,
  })),
)
const canPreview = computed(
  () =>
    !!file.value &&
    !!basicPreview.value &&
    (mode.value === 'new' || !!targetLedgerId.value) &&
    (mode.value === 'merge' || !!bindMemberId.value),
)

watch(
  () => props.show,
  (open) => {
    if (!open) return
    reset()
    targetLedgerId.value = props.initialLedgerId ?? null
    if (props.initialLedgerId) mode.value = 'merge'
  },
)

function reset() {
  file.value = null
  fileList.value = []
  basicPreview.value = null
  plan.value = null
  mode.value = 'new'
  bindMemberId.value = null
  decisions.value = {}
  parseError.value = ''
  saving.value = false
  loadingPlan.value = false
}

async function onFileUpdate(list: UploadFileInfo[]) {
  fileList.value = list.slice(-1)
  basicPreview.value = null
  plan.value = null
  parseError.value = ''
  bindMemberId.value = null
  decisions.value = {}
  const raw = list[list.length - 1]?.file
  if (!raw) {
    file.value = null
    return
  }
  file.value = raw
  try {
    basicPreview.value = await previewEbillMembers(raw)
    bindMemberId.value = basicPreview.value.members[0]?.id ?? null
    void loadPlan()
  } catch {
    parseError.value = t('ledgers.importInvalidFile')
  }
}

function decisionOf(section: ImportSectionKey, key: string): ImportDecision {
  return (
    decisions.value[section]?.[key] ??
    plan.value?.sections[section].find((i) => i.key === key)?.suggestedDecision ??
    'keep'
  )
}

function setDecision(section: ImportSectionKey, key: string, value: ImportDecision) {
  decisions.value = {
    ...decisions.value,
    [section]: { ...(decisions.value[section] ?? {}), [key]: value },
  }
  recalcTotals()
}

/** 决策变更后即时重算覆盖后统计，无需再次请求后端 */
function recalcTotals() {
  if (!plan.value) return
  const before = plan.value.totals.before
  const sections = plan.value.sections
  const billById = new Map<string, number>()
  for (const item of sections.bills) {
    const d = decisionOf('bills', item.key)
    if (d === 'drop') continue
    if (item.existing && item.incoming) {
      billById.set(String(item.existing.id), d === 'take' ? Number(item.incoming.amount) : Number(item.existing.amount))
    } else if (item.existing) {
      billById.set(String(item.existing.id), Number(item.existing.amount))
    } else if (item.incoming && d === 'take') {
      billById.set(String(item.incoming.id), Number(item.incoming.amount))
    }
  }
  const after = {
    ...plan.value.totals.after,
    bills: billById.size,
    totalAmountCents: Array.from(billById.values()).reduce((s, a) => s + Math.round(a * 100), 0),
    settlements: sections.settlements.filter((i) => decisionOf('settlements', i.key) !== 'drop').length,
    members: sections.members.filter((i) => decisionOf('members', i.key) !== 'drop').length,
    categories: sections.categories.filter((i) => decisionOf('categories', i.key) !== 'drop').length,
    attachmentFolders: sections.attachmentFolders.filter((i) => decisionOf('attachmentFolders', i.key) !== 'drop').length,
    attachments: sections.attachments.filter((i) => decisionOf('attachments', i.key) !== 'drop').length,
  }
  plan.value = {
    ...plan.value,
    totals: {
      before,
      after,
      delta: {
        bills: after.bills - before.bills,
        settlements: after.settlements - before.settlements,
        members: after.members - before.members,
        categories: after.categories - before.categories,
        attachmentFolders: after.attachmentFolders - before.attachmentFolders,
        attachments: after.attachments - before.attachments,
        totalAmountCents: after.totalAmountCents - before.totalAmountCents,
      },
    },
  }
}

function applyAll(decision: ImportDecision) {
  if (!plan.value) return
  const next: ImportDecisions = {}
  for (const section of SECTIONS) {
    next[section] = {}
    for (const item of plan.value.sections[section]) {
      if (decision === 'take') {
        next[section]![item.key] = item.incoming ? 'take' : 'keep'
      } else if (decision === 'drop') {
        next[section]![item.key] = item.existing ? 'drop' : 'keep'
      } else {
        next[section]![item.key] = 'keep'
      }
    }
  }
  decisions.value = next
  recalcTotals()
}

function resetSuggestions() {
  decisions.value = {}
  recalcTotals()
}

async function loadPlan() {
  if (!canPreview.value || !file.value) {
    plan.value = null
    return
  }
  loadingPlan.value = true
  plan.value = null
  parseError.value = ''
  try {
    plan.value = await fetchImportPlan(file.value, {
      mode: mode.value,
      targetLedgerId: mode.value === 'new' ? undefined : targetLedgerId.value ?? undefined,
      bindMemberId: bindMemberId.value ?? '',
      decisions: decisions.value,
    })
    bindMemberId.value = plan.value.bindMemberId
    if (!bindMemberId.value) bindMemberId.value = plan.value.bindMemberOptions[0]?.id ?? null
  } catch (error) {
    message.error(getApiErrorMessage(error, t('ledgers.importFailed')))
  } finally {
    loadingPlan.value = false
  }
}

function onModeChange() {
  if (mode.value === 'new') targetLedgerId.value = null
  void loadPlan()
}

async function submit() {
  if (!file.value || !plan.value) return
  saving.value = true
  try {
    const ledger = await importLedger(file.value, {
      mode: mode.value,
      targetLedgerId: mode.value === 'new' ? undefined : targetLedgerId.value ?? undefined,
      bindMemberId: bindMemberId.value ?? '',
      decisions: decisions.value,
    })
    await store.reload()
    message.success(t('ledgers.importSuccess'))
    emit('imported')
    emit('update:show', false)
    void router.push({ name: 'ledger-bills', params: { id: ledger.id } })
  } catch (error) {
    message.error(getApiErrorMessage(error, t('ledgers.importFailed')))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <n-modal
    :show="props.show"
    preset="card"
    :title="t('ledgers.importTitle')"
    :style="{ width: 'min(960px, calc(100vw - 24px))', height: 'min(740px, calc(100vh - 24px))' }"
    :segmented="{ content: true, footer: true }"
    content-style="padding: 16px 20px 12px; display: flex; flex-direction: column; min-height: 0; overflow: hidden;"
    :mask-closable="!loadingPlan && !saving"
    @update:show="(v: boolean) => emit('update:show', v)"
  >
    <!-- 配置区：固定 2×2 网格，切换模式时仅禁用对应控件，不改变高度 -->
    <n-el class="import-config">
      <n-el class="import-config-cell">
        <n-el tag="span" class="import-config-label">{{ t('ledgers.importFile') }}</n-el>
        <n-el class="import-file-line">
          <n-upload
            :default-upload="false"
            :show-file-list="false"
            accept=".ebill,application/zip"
            @update:file-list="onFileUpdate"
          >
            <n-button size="small">{{ t('ledgers.importChooseFile') }}</n-button>
          </n-upload>
          <n-text v-if="file" depth="2" class="import-file-name" :title="file.name">{{ file.name }}</n-text>
          <n-text v-else depth="3" class="import-file-name">{{ t('ledgers.importNoFile') }}</n-text>
          <n-tag v-if="basicPreview" size="small" :bordered="false" type="success">
            {{ basicPreview.ledgerName }}
          </n-tag>
        </n-el>
      </n-el>

      <n-el class="import-config-cell">
        <n-el tag="span" class="import-config-label">{{ t('ledgers.importMode') }}</n-el>
        <n-radio-group
          :value="mode"
          size="small"
          class="import-mode-group"
          @update:value="(v: EbillImportMode) => { mode = v; onModeChange() }"
        >
          <n-radio-button value="new">{{ t('ledgers.importModeNew') }}</n-radio-button>
          <n-radio-button value="replace">{{ t('ledgers.importModeReplace') }}</n-radio-button>
          <n-radio-button value="merge">{{ t('ledgers.importModeMerge') }}</n-radio-button>
        </n-radio-group>
      </n-el>

      <n-el class="import-config-cell">
        <n-el tag="span" class="import-config-label">{{ t('ledgers.importTarget') }}</n-el>
        <n-select
          v-model:value="targetLedgerId"
          size="small"
          :options="targetOptions"
          :disabled="mode === 'new'"
          :placeholder="t('ledgers.importSelectTarget')"
          @update:value="loadPlan"
        />
      </n-el>

      <n-el class="import-config-cell">
        <n-el tag="span" class="import-config-label">{{ t('ledgers.importBind') }}</n-el>
        <n-select
          v-model:value="bindMemberId"
          size="small"
          :options="bindOptions"
          :disabled="mode === 'merge'"
          :placeholder="t('ledgers.importSelectBind')"
          @update:value="loadPlan"
        />
      </n-el>
    </n-el>

    <n-alert v-if="parseError" type="error" :bordered="false" class="import-alert">{{ parseError }}</n-alert>

    <!-- 主体 -->
    <n-el class="import-body">
      <!-- 未选择文件：整块拖拽上传 -->
      <n-upload
        v-if="!file"
        class="import-drop-uploader"
        :default-upload="false"
        :show-file-list="false"
        accept=".ebill,application/zip"
        @update:file-list="onFileUpdate"
      >
        <n-upload-dragger class="import-drop-uploader-inner">
          <n-el class="import-drop-icon">↥</n-el>
          <n-el class="import-drop-title">{{ t('ledgers.importDropHint') }}</n-el>
          <n-el class="import-drop-sub">{{ t('ledgers.importEmptyHint') }}</n-el>
        </n-upload-dragger>
      </n-upload>

      <n-el v-else-if="parseError" class="import-loading">
        <n-empty :description="t('ledgers.importInvalidFile')" />
      </n-el>

      <n-el v-else-if="!canPreview" class="import-loading">
        <n-empty :description="t('ledgers.importNeedScope')" />
      </n-el>

      <n-el v-else-if="!plan" class="import-loading">
        <n-spin :show="loadingPlan">
          <n-empty :description="t('ledgers.importLoadingPlan')" />
        </n-spin>
      </n-el>

      <ImportPlanWorkspace
        v-else
        :plan="plan"
        :decisions="decisions"
        :loading-plan="loadingPlan"
        :is-new="isNew"
        @set-decision="setDecision"
        @apply-all="applyAll"
        @reset-suggestions="resetSuggestions"
      />
    </n-el>

    <template #footer>
      <n-space justify="space-between" align="center">
        <n-text depth="3" class="import-footer-hint">{{ t('ledgers.importHint') }}</n-text>
        <n-space :size="8">
          <n-button size="small" @click="emit('update:show', false)">{{ t('common.cancel') }}</n-button>
          <n-button
            type="primary"
            size="small"
            :loading="saving"
            :disabled="!plan || plan.warnings.length > 0"
            @click="submit"
          >
            {{ t('ledgers.importConfirm') }}
          </n-button>
        </n-space>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
/* 配置区 */
.import-config {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px 18px;
  padding: 12px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}
.import-config-cell {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
.import-config-label {
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.4;
}
.import-file-line {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 28px;
  min-width: 0;
}
.import-file-line :deep(.n-upload) {
  width: auto;
  flex-shrink: 0;
}
.import-file-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.import-config-cell :deep(.n-select) {
  width: 100%;
}
.import-config :deep(.n-radio-group) {
  display: flex;
  width: 100%;
}
.import-config :deep(.n-radio-button) {
  flex: 1;
  min-width: 0;
  text-align: center;
  white-space: nowrap;
}

/* 主体 */
.import-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-top: 12px;
}
.import-alert {
  flex-shrink: 0;
  font-size: 12px;
}
.import-loading {
  flex: 1;
  display: grid;
  place-items: center;
}
.import-drop-uploader {
  flex: 1;
  min-height: 0;
  display: flex;
  width: 100%;
}
.import-drop-uploader :deep(.n-upload-trigger) {
  flex: 1;
  display: flex;
  min-width: 0;
}
.import-drop-uploader-inner {
  flex: 1;
  display: flex !important;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  padding: 24px !important;
}
.import-drop-icon {
  color: var(--eb-primary);
  font-size: 30px;
  line-height: 1;
}
.import-drop-title {
  margin-top: 10px;
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
}
.import-drop-sub {
  margin-top: 6px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}
.import-footer-hint {
  max-width: 560px;
  font-size: 11px;
  line-height: 1.5;
}

/* 中等宽度 */
@media (max-width: 820px) {
  .import-footer-hint {
    display: none;
  }
}

/* 移动端 */
@media (max-width: 640px) {
  .import-config {
    grid-template-columns: 1fr;
    gap: 8px;
    padding: 10px 12px;
  }
  .import-config :deep(.n-radio-button) {
    padding-left: 4px;
    padding-right: 4px;
    font-size: 11px;
  }
  .import-body {
    margin-top: 10px;
    gap: 8px;
  }
  .import-drop-title {
    font-size: 13px;
  }
}
</style>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useMessage, type UploadFileInfo } from 'naive-ui'
import BillFormModal from '@/components/ledger/BillFormModal.vue'
import {
  CpuIcon,
  ImageIcon,
  RefreshIcon,
  SendIcon,
  SparklesIcon,
} from '@/components/icons'
import {
  chatAi,
  type AiChatMessage,
  type AiChatRequest,
  type AiReasoningLevel,
} from '@/api/ai'
import { getApiErrorMessage } from '@/api/http'
import { permissionsFor, type Ledger } from '@/mock/ledgers'
import {
  useAiChatStore,
  useAiModelsStore,
  type AiChatDraftCard,
} from '@/stores/ai'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import { formatMoney } from '@/utils/format'
import { compressImageFile, type PickedImage } from '@/utils/image'
import type { BillPreset } from '@/utils/share'

interface ScrollbarHandle {
  scrollTo: (options: {
    top?: number | string
    behavior?: ScrollBehavior
  }) => void
}

const { t, te } = useI18n()
const route = useRoute()
const router = useRouter()
const message = useMessage()
const auth = useAuthStore()
const ledgerStore = useLedgerStore()
const modelsStore = useAiModelsStore()
const chat = useAiChatStore()

const selectedModelId = ref<string | null>(null)
const selectedReasoning = ref<AiReasoningLevel | ''>('')
const selectedLedgerId = ref('')
const draft = ref('')
const sending = ref(false)
const pendingImage = ref<PickedImage | null>(null)
const uploadingImage = ref(false)
const processedFiles = new Set<string>()
const scrollRef = ref<ScrollbarHandle | null>(null)

const showBillModal = ref(false)
const billLedger = ref<Ledger | null>(null)
const billPreset = ref<BillPreset | null>(null)
const confirmingCard = ref<AiChatDraftCard | null>(null)

const modelOptions = computed(() =>
  modelsStore.availableModels.map((model) => ({
    label: model.isOwner
      ? `${model.providerName} / ${model.name}`
      : `${model.providerName} / ${model.name} · ${model.ownerName}`,
    value: model.id,
  })),
)

const activeModel = computed(
  () =>
    modelsStore.availableModels.find(
      (model) => model.id === selectedModelId.value,
    ) ?? null,
)

function reasoningLabel(level: string): string {
  const key = `aiModels.reasoning.${level}`
  return te(key) ? t(key) : level
}

function preferredReasoning(levels: AiReasoningLevel[]): AiReasoningLevel | '' {
  if (levels.length === 0) return ''
  return (
    levels.find((level) => level.toLowerCase() === 'off') ??
    levels.find((level) => level.toLowerCase() === 'none') ??
    levels[0]!
  )
}

const reasoningOptions = computed(() =>
  (activeModel.value?.reasoningLevels ?? []).map((level) => ({
    label: reasoningLabel(level),
    value: level,
  })),
)

const ledgerOptions = computed(() => [
  { label: t('aiAssistant.ledgerAll'), value: '' },
  ...ledgerStore.myLedgers.map((ledger) => ({
    label: ledger.name,
    value: ledger.id,
  })),
])

const canAttachImage = computed(
  () => activeModel.value?.supportsVision === true && !sending.value,
)

const attachTitle = computed(() =>
  activeModel.value && !activeModel.value.supportsVision
    ? t('aiAssistant.visionUnsupported')
    : t('aiAssistant.attachImage'),
)

const canSend = computed(() => {
  if (sending.value || !activeModel.value) return false
  return draft.value.trim().length > 0 || pendingImage.value !== null
})

const quickPrompts = computed(() => [
  { key: 'spend', text: t('aiAssistant.promptSpendMonth') },
  { key: 'category', text: t('aiAssistant.promptCategory') },
  { key: 'balance', text: t('aiAssistant.promptBalance') },
  { key: 'duplicates', text: t('aiAssistant.promptDuplicates') },
  { key: 'draft', text: t('aiAssistant.promptDraft') },
])

const hasModels = computed(
  () => modelsStore.loaded && modelsStore.availableModels.length === 0,
)

const inputPlaceholder = computed(() =>
  activeModel.value?.supportsVision
    ? t('aiAssistant.inputPhVision')
    : t('aiAssistant.inputPh'),
)

watch(
  () => [modelsStore.availableModels, modelsStore.effectiveDefaultId] as const,
  () => {
    const ids = new Set(modelsStore.availableModels.map((model) => model.id))
    if (!selectedModelId.value || !ids.has(selectedModelId.value)) {
      selectedModelId.value = modelsStore.effectiveDefaultId
    }
  },
  { immediate: true },
)

watch(
  () => {
    const model = activeModel.value
    return model ? `${model.id}:${model.reasoningLevels.join(',')}` : ''
  },
  () => {
    const levels = activeModel.value?.reasoningLevels ?? []
    if (!selectedReasoning.value || !levels.includes(selectedReasoning.value)) {
      selectedReasoning.value = preferredReasoning(levels)
    }
  },
  { immediate: true },
)

watch(
  () => ledgerStore.myLedgers.map((ledger) => ledger.id),
  (ids) => {
    if (selectedLedgerId.value && !ids.includes(selectedLedgerId.value)) {
      selectedLedgerId.value = ids[0] ?? ''
    }
  },
)

watch(
  () => chat.entries.length,
  () => scrollToBottom(),
)

function scrollToBottom(smooth = true) {
  void nextTick(() => {
    scrollRef.value?.scrollTo({
      top: 10_000_000,
      behavior: smooth ? 'smooth' : 'auto',
    })
  })
}

/** 轻量清理模型回复里的 Markdown 标记，避免聊天气泡直接露出 ** / # 等符号 */
function formatReply(text: string): string {
  return text
    .replace(/^#{1,6}\s+/gm, '')
    .replace(/\*\*(.+?)\*\*/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
}

function resetChat() {
  if (!chat.entries.length) return
  chat.reset()
}

function buildRequestMessages(currentText: string): AiChatMessage[] {
  const clip = (value: string, max: number) =>
    Array.from(value).slice(0, max).join('')
  const previous = chat.entries
    .filter((entry) => !entry.error)
    .map((entry) => ({
      role: entry.role,
      content: clip(entry.content, 4000),
    }))
  const result: AiChatMessage[] = []
  let total = 0
  for (let i = previous.length - 1; i >= 0; i -= 1) {
    const item = previous[i]!
    if (result.length >= 19) break
    if (total + item.content.length > 15_600) break
    result.unshift(item)
    total += item.content.length
  }
  result.push({ role: 'user', content: clip(currentText, 4000) })
  return result
}

async function handleFiles(files: UploadFileInfo[]) {
  for (const file of files) {
    if (processedFiles.has(file.id)) continue
    processedFiles.add(file.id)
    const raw = file.file
    if (!raw) continue
    if (activeModel.value && !activeModel.value.supportsVision) {
      message.warning(t('aiAssistant.errImageUnsupported'))
      continue
    }
    uploadingImage.value = true
    try {
      pendingImage.value = await compressImageFile(raw)
    } catch (error) {
      const code = error instanceof Error ? error.message : ''
      if (code === 'IMAGE_TOO_LARGE') {
        message.error(t('aiAssistant.errImageTooLarge'))
      } else if (code === 'UNSUPPORTED_IMAGE') {
        message.error(t('aiAssistant.errImageType'))
      } else {
        message.error(t('aiAssistant.errImageRead'))
      }
    } finally {
      uploadingImage.value = false
    }
  }
}

function onInputKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  if (
    event.key === 'Enter' &&
    !event.shiftKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey
  ) {
    event.preventDefault()
    void send()
  }
}

async function send() {
  if (sending.value) return
  const model = activeModel.value
  if (!model) {
    message.warning(t('aiAssistant.errModelRequired'))
    return
  }
  const image = pendingImage.value
  const text = draft.value.trim()
  if (!text && !image) {
    message.warning(t('aiAssistant.errEmptyInput'))
    return
  }
  if (image && !model.supportsVision) {
    message.warning(t('aiAssistant.errImageUnsupported'))
    return
  }

  const requestMessages = buildRequestMessages(text)
  chat.addUserMessage({
    content: text || (image ? t('aiAssistant.imageOnly') : ''),
    imagePreview: image?.dataUrl,
  })
  draft.value = ''
  pendingImage.value = null
  sending.value = true
  scrollToBottom()

  const payload: AiChatRequest = {
    modelId: model.id,
    ledgerId: selectedLedgerId.value || undefined,
    messages: requestMessages,
    image: image
      ? { dataUrl: image.dataUrl, name: image.name }
      : undefined,
    reasoningLevel: selectedReasoning.value || undefined,
  }

  try {
    const response = await chatAi(payload)
    const cards: AiChatDraftCard[] = (response.cards ?? [])
      .filter((card) => card.type === 'bill_draft')
      .map((card, index) => ({
        ...card,
        cardId: `${Date.now()}-${index}`,
        status: 'pending' as const,
      }))
    const reply = response.reply?.trim() ?? ''
    chat.addAssistantMessage({
      content: reply || (cards.length ? '' : t('aiAssistant.emptyReply')),
      cards: cards.length ? cards : undefined,
      model: response.model,
    })
  } catch (error) {
    chat.addAssistantMessage({
      content: t('aiAssistant.errorBubble', {
        msg: getApiErrorMessage(error, t('common.errRequest')),
      }),
      error: true,
    })
  } finally {
    sending.value = false
    scrollToBottom()
  }
}

function sendQuickPrompt(text: string) {
  if (sending.value) return
  if (!activeModel.value) {
    message.warning(t('aiAssistant.errModelRequired'))
    return
  }
  draft.value = text
  void send()
}

// ---------- 草稿卡片 ----------

function cardLedger(card: AiChatDraftCard): Ledger | undefined {
  return ledgerStore.getLedger(card.ledgerId)
}

function cardWritable(card: AiChatDraftCard): boolean {
  const ledger = cardLedger(card)
  if (!ledger) return false
  return permissionsFor(ledger, auth.user?.id).canWrite
}

function cardCategoryText(card: AiChatDraftCard): string {
  if (card.categoryName) return card.categoryName
  if (card.suggestedCategoryName) {
    return t('aiAssistant.draftCategorySuggested', {
      name: card.suggestedCategoryName,
    })
  }
  return t('aiAssistant.draftCategoryUnknown')
}

function cardBearersText(card: AiChatDraftCard): string {
  return card.bearers
    .map((item) =>
      t('aiAssistant.draftBearerItem', {
        name: item.name,
        amount: formatMoney(item.amount),
      }),
    )
    .join('、')
}

function currentTimeHHmm(): string {
  const now = new Date()
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${pad(now.getHours())}:${pad(now.getMinutes())}`
}

function confirmCard(card: AiChatDraftCard) {
  if (card.status !== 'pending') return
  const ledger = cardLedger(card)
  if (!ledger) {
    message.error(t('aiAssistant.errLedgerMissing'))
    return
  }
  if (!permissionsFor(ledger, auth.user?.id).canWrite) {
    message.error(t('aiAssistant.errNoWrite'))
    return
  }
  billLedger.value = ledger
  billPreset.value = {
    title: card.title,
    amount: card.amount,
    date: card.date,
    categoryId: card.categoryId,
    payerMemberId: card.payerId,
    paymentAmount: card.amount,
    paidAt: `${card.date} ${currentTimeHHmm()}`,
    bearers: card.bearers.map((item) => ({
      memberId: item.memberId,
      amount: item.amount,
    })),
    note: card.note,
  }
  confirmingCard.value = card
  showBillModal.value = true
}

function dismissCard(card: AiChatDraftCard) {
  if (card.status !== 'pending') return
  card.status = 'dismissed'
  message.info(t('aiAssistant.msgDraftIgnored'))
}

function onBillSaved() {
  if (confirmingCard.value) confirmingCard.value.status = 'confirmed'
  confirmingCard.value = null
  billPreset.value = null
}

function onBillModalShow(value: boolean) {
  showBillModal.value = value
  if (!value) {
    confirmingCard.value = null
    billPreset.value = null
  }
}

function goModels() {
  void router.push('/ai/models')
}

onMounted(async () => {
  void modelsStore.ensureLoaded()
  await ledgerStore.ensureInitialized()
  const queryLedger = String(route.query.ledger ?? '')
  if (
    queryLedger &&
    ledgerStore.myLedgers.some((ledger) => ledger.id === queryLedger)
  ) {
    selectedLedgerId.value = queryLedger
  } else if (ledgerStore.myLedgers.length > 0) {
    selectedLedgerId.value = ledgerStore.myLedgers[0]!.id
  }
  scrollToBottom(false)
})
</script>

<template>
  <n-el class="assistant-page">
    <n-el tag="header" class="page-head">
      <n-el class="head-copy">
        <n-el tag="h2">{{ t('aiAssistant.title') }}</n-el>
        <n-el tag="p">{{ t('aiAssistant.subtitle') }}</n-el>
      </n-el>
      <n-space :size="8" wrap>
        <n-button
          quaternary
          :disabled="chat.entries.length === 0 || sending"
          @click="resetChat"
        >
          <template #icon><RefreshIcon :size="16" /></template>
          {{ t('aiAssistant.newChat') }}
        </n-button>
        <n-button quaternary @click="goModels">
          <template #icon><CpuIcon :size="16" /></template>
          {{ t('aiAssistant.manageModels') }}
        </n-button>
      </n-space>
    </n-el>

    <n-el class="toolbar">
      <n-el class="toolbar-field">
        <n-el tag="span" class="toolbar-label">{{ t('aiAssistant.model') }}</n-el>
        <n-select
          v-model:value="selectedModelId"
          size="small"
          :options="modelOptions"
          :placeholder="t('aiAssistant.modelPh')"
          :loading="modelsStore.loading && !modelsStore.loaded"
          :consistent-menu-width="false"
          class="toolbar-select model-select"
        />
      </n-el>
      <n-el class="toolbar-field">
        <n-el tag="span" class="toolbar-label">{{ t('aiAssistant.ledger') }}</n-el>
        <n-select
          v-model:value="selectedLedgerId"
          size="small"
          :options="ledgerOptions"
          :consistent-menu-width="false"
          class="toolbar-select ledger-select"
        />
      </n-el>
      <n-el v-if="reasoningOptions.length > 0" class="toolbar-field">
        <n-el tag="span" class="toolbar-label">{{ t('aiAssistant.reasoning') }}</n-el>
        <n-select
          v-model:value="selectedReasoning"
          size="small"
          :options="reasoningOptions"
          :consistent-menu-width="false"
          class="toolbar-select reasoning-select"
        />
      </n-el>
      <n-tag
        v-if="activeModel && !activeModel.supportsVision"
        size="small"
        :bordered="false"
        type="warning"
      >
        {{ t('aiAssistant.visionUnsupported') }}
      </n-tag>
    </n-el>

    <n-el class="chat-panel">
      <n-el class="chat-scroll">
        <n-scrollbar ref="scrollRef" class="chat-scrollbar">
          <n-el class="chat-inner">
            <n-el v-if="hasModels" class="state-card">
              <n-el class="state-icon"><CpuIcon :size="28" /></n-el>
              <n-el tag="h3">{{ t('aiAssistant.noModel') }}</n-el>
              <n-el tag="p">{{ t('aiAssistant.noModelHint') }}</n-el>
              <n-button type="primary" @click="goModels">
                {{ t('aiAssistant.addModel') }}
              </n-button>
            </n-el>

            <template v-else-if="chat.entries.length === 0">
              <n-el class="welcome">
                <n-el class="welcome-icon"><SparklesIcon :size="28" /></n-el>
                <n-el tag="h3">{{ t('aiAssistant.emptyTitle') }}</n-el>
                <n-el tag="p">{{ t('aiAssistant.emptyHint') }}</n-el>
                <n-el class="prompt-grid">
                  <n-button
                    v-for="prompt in quickPrompts"
                    :key="prompt.key"
                    secondary
                    size="small"
                    class="prompt-btn"
                    :disabled="!activeModel"
                    @click="sendQuickPrompt(prompt.text)"
                  >
                    {{ prompt.text }}
                  </n-button>
                  <n-el
                    v-if="activeModel && activeModel.supportsVision"
                    tag="p"
                    class="welcome-vision-hint"
                  >
                    {{ t('aiAssistant.visionHint') }}
                  </n-el>
                </n-el>
              </n-el>
            </template>

            <template v-else>
              <n-el class="message-list">
              <n-el
                v-for="entry in chat.entries"
                :key="entry.id"
                class="message"
                :class="[
                  `is-${entry.role}`,
                  { 'is-error': entry.error },
                ]"
              >
                <template v-if="entry.role === 'user'">
                  <n-el class="bubble user-bubble">
                    <n-image
                      v-if="entry.imagePreview"
                      :src="entry.imagePreview"
                      :width="140"
                      class="user-image"
                      object-fit="cover"
                    />
                    <n-el v-if="entry.content" tag="span" class="bubble-text">
                      {{ entry.content }}
                    </n-el>
                  </n-el>
                </template>
                <template v-else>
                  <n-el class="assistant-col">
                    <n-el
                      v-if="entry.content"
                      class="bubble assistant-bubble"
                      :class="{ 'is-error-bubble': entry.error }"
                    >
                      <n-el tag="span" class="bubble-text">
                        {{ formatReply(entry.content) }}
                      </n-el>
                    </n-el>

                    <n-el
                      v-for="card in entry.cards ?? []"
                      :key="card.cardId"
                      tag="article"
                      class="draft-card"
                      :class="`is-${card.status}`"
                    >
                      <n-el class="draft-head">
                        <n-el class="draft-head-left">
                          <n-el class="draft-title">{{
                            t('aiAssistant.draftTitle')
                          }}</n-el>
                          <n-el tag="span" class="draft-ledger">{{
                            card.ledgerName
                          }}</n-el>
                        </n-el>
                        <n-tag
                          size="small"
                          round
                          :bordered="false"
                          :type="
                            card.status === 'confirmed'
                              ? 'success'
                              : card.status === 'dismissed'
                                ? 'default'
                                : 'warning'
                          "
                        >
                          {{
                            card.status === 'confirmed'
                              ? t('aiAssistant.draftConfirmed')
                              : card.status === 'dismissed'
                                ? t('aiAssistant.draftDismissed')
                                : t('aiAssistant.draftBadge')
                          }}
                        </n-tag>
                      </n-el>

                      <n-el class="draft-main">
                        <n-el class="draft-name">{{ card.title }}</n-el>
                        <n-el class="draft-amount">{{
                          formatMoney(card.amount)
                        }}</n-el>
                      </n-el>

                      <n-el class="draft-meta">
                        <n-el class="meta-item">
                          <n-el tag="span" class="meta-label">{{
                            t('aiAssistant.draftDate')
                          }}</n-el>
                          <n-el tag="span" class="meta-value">{{
                            card.date
                          }}</n-el>
                        </n-el>
                        <n-el class="meta-item">
                          <n-el tag="span" class="meta-label">{{
                            t('aiAssistant.draftCategory')
                          }}</n-el>
                          <n-el class="meta-value">
                            <n-el tag="span">{{ cardCategoryText(card) }}</n-el>
                            <n-tag
                              v-if="!card.categoryId"
                              size="small"
                              round
                              :bordered="false"
                              type="warning"
                            >
                              {{ t('aiAssistant.draftCategoryPick') }}
                            </n-tag>
                          </n-el>
                        </n-el>
                        <n-el class="meta-item">
                          <n-el tag="span" class="meta-label">{{
                            t('aiAssistant.draftPayer')
                          }}</n-el>
                          <n-el tag="span" class="meta-value">{{
                            card.payerName
                          }}</n-el>
                        </n-el>
                        <n-el class="meta-item">
                          <n-el tag="span" class="meta-label">{{
                            t('aiAssistant.draftBearers')
                          }}</n-el>
                          <n-el tag="span" class="meta-value">{{
                            cardBearersText(card)
                          }}</n-el>
                        </n-el>
                        <n-el v-if="card.note" class="meta-item span-2">
                          <n-el tag="span" class="meta-label">{{
                            t('aiAssistant.draftNote')
                          }}</n-el>
                          <n-el tag="span" class="meta-value meta-note">{{
                            card.note
                          }}</n-el>
                        </n-el>
                      </n-el>

                      <n-el v-if="card.status === 'pending'" class="draft-actions">
                        <n-button
                          type="primary"
                          size="small"
                          :disabled="!cardWritable(card)"
                          @click="confirmCard(card)"
                        >
                          {{ t('aiAssistant.confirmBill') }}
                        </n-button>
                        <n-button size="small" quaternary @click="dismissCard(card)">
                          {{ t('aiAssistant.ignoreDraft') }}
                        </n-button>
                        <n-el
                          v-if="!cardLedger(card)"
                          tag="span"
                          class="draft-hint"
                        >
                          {{ t('aiAssistant.draftLedgerMissing') }}
                        </n-el>
                        <n-el
                          v-else-if="!cardWritable(card)"
                          tag="span"
                          class="draft-hint"
                        >
                          {{ t('aiAssistant.errNoWrite') }}
                        </n-el>
                      </n-el>
                    </n-el>
                  </n-el>
                </template>
              </n-el>

              <n-el v-if="sending" class="message is-assistant">
                <n-el class="bubble assistant-bubble typing-bubble">
                  <n-el tag="span" class="typing-dots" aria-hidden="true">
                    <n-el tag="i" /><n-el tag="i" /><n-el tag="i" />
                  </n-el>
                  <n-el tag="span">{{ t('aiAssistant.thinking') }}</n-el>
                </n-el>
              </n-el>
              </n-el>
            </template>
          </n-el>
        </n-scrollbar>
      </n-el>

      <n-el class="composer">
        <n-el v-if="pendingImage" class="image-preview">
          <n-image
            :src="pendingImage.dataUrl"
            :width="56"
            :height="56"
            object-fit="cover"
          />
          <n-el tag="span" class="image-name">{{ pendingImage.name }}</n-el>
          <n-button
            text
            size="small"
            :disabled="sending"
            @click="pendingImage = null"
          >
            {{ t('aiAssistant.removeImage') }}
          </n-button>
        </n-el>
        <n-el class="composer-row">
          <n-upload
            :show-file-list="false"
            :default-upload="false"
            accept="image/png,image/jpeg,image/webp,image/gif"
            :disabled="!canAttachImage || uploadingImage"
            class="composer-upload"
            @update:file-list="handleFiles"
          >
            <n-button
              quaternary
              circle
              :disabled="!canAttachImage || uploadingImage"
              :loading="uploadingImage"
              :title="attachTitle"
              :aria-label="attachTitle"
            >
              <template #icon><ImageIcon :size="18" /></template>
            </n-button>
          </n-upload>
          <n-input
            v-model:value="draft"
            type="textarea"
            class="composer-input"
            :autosize="{ minRows: 1, maxRows: 5 }"
            :placeholder="inputPlaceholder"
            :disabled="!activeModel || sending"
            :maxlength="4000"
            @keydown="onInputKeydown"
          />
          <n-button
            type="primary"
            circle
            class="composer-send"
            :loading="sending"
            :disabled="!canSend"
            :title="t('aiAssistant.send')"
            :aria-label="t('aiAssistant.send')"
            @click="send"
          >
            <template #icon><SendIcon :size="16" /></template>
          </n-button>
        </n-el>
      </n-el>
    </n-el>

    <BillFormModal
      v-if="billLedger"
      :show="showBillModal"
      :ledger="billLedger"
      :bill="null"
      :preset="billPreset"
      @update:show="onBillModalShow"
      @saved="onBillSaved"
    />
  </n-el>
</template>

<style scoped>
.assistant-page {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: 100%;
  height: calc(100vh - 48px);
  height: calc(100dvh - 48px);
  min-height: 420px;
}

.page-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.head-copy h2 {
  margin: 0;
  font-size: 20px;
  letter-spacing: -0.01em;
}

.head-copy p {
  margin: 6px 0 0;
  max-width: 720px;
  color: var(--eb-text-secondary);
  font-size: 13px;
  line-height: 1.55;
}

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px 20px;
  padding: 10px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface);
}

.toolbar-field {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.toolbar-label {
  flex-shrink: 0;
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.toolbar-select {
  min-width: 180px;
}

.model-select {
  width: 220px;
}

.ledger-select {
  width: 200px;
}

.reasoning-select {
  width: 170px;
}

.chat-panel {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  border: 1px solid var(--eb-border);
  border-radius: 16px;
  background: var(--eb-surface);
  overflow: hidden;
}

.chat-scroll {
  flex: 1;
  min-height: 0;
}

.chat-scrollbar {
  height: 100%;
}

.chat-inner {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-height: 100%;
  padding: 20px 20px 16px;
}

.state-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  margin: auto;
  padding: 32px 24px;
  text-align: center;
}

.state-icon,
.welcome-icon {
  display: grid;
  place-items: center;
  width: 60px;
  height: 60px;
  border-radius: 18px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary);
}

.state-card h3,
.welcome h3 {
  margin: 4px 0 0;
  font-size: 16px;
}

.state-card p,
.welcome p {
  margin: 0;
  max-width: 460px;
  color: var(--eb-text-secondary);
  font-size: 13px;
  line-height: 1.6;
}

.welcome {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  margin: auto;
  padding: 32px 16px;
  text-align: center;
}

.prompt-grid {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
  margin-top: 8px;
  max-width: 640px;
}

.prompt-btn {
  border-radius: 999px;
}

.welcome-vision-hint {
  margin: 4px 0 0 !important;
  color: var(--eb-text-tertiary) !important;
  font-size: 12px !important;
}

.message-list {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.message {
  display: flex;
  min-width: 0;
}

.message.is-user {
  justify-content: flex-end;
}

.message.is-assistant {
  justify-content: flex-start;
}

.bubble {
  max-width: min(720px, 88%);
  padding: 10px 14px;
  border-radius: 14px;
  font-size: 14px;
  line-height: 1.65;
  word-break: break-word;
}

.bubble-text {
  white-space: pre-wrap;
}

.user-bubble {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 8px;
  border-bottom-right-radius: 4px;
  background: var(--eb-primary);
  color: var(--eb-primary-contrast);
}

.user-image {
  border-radius: 10px;
  overflow: hidden;
}

.assistant-col {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  max-width: min(720px, 94%);
  min-width: 0;
}

.assistant-bubble {
  max-width: 100%;
  border-bottom-left-radius: 4px;
  background: var(--eb-surface-soft);
  color: var(--eb-text);
}

.assistant-bubble.is-error-bubble {
  border: 1px solid var(--eb-error);
  background: transparent;
  color: var(--eb-error);
}

.typing-bubble {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.typing-dots {
  display: inline-flex;
  gap: 4px;
}

.typing-dots i {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--eb-text-tertiary);
  animation: typing-bounce 1.2s infinite ease-in-out;
}

.typing-dots i:nth-child(2) {
  animation-delay: 0.15s;
}

.typing-dots i:nth-child(3) {
  animation-delay: 0.3s;
}

@keyframes typing-bounce {
  0%,
  80%,
  100% {
    opacity: 0.3;
    transform: translateY(0);
  }
  40% {
    opacity: 1;
    transform: translateY(-3px);
  }
}

.draft-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: 100%;
  min-width: 0;
  padding: 14px 16px;
  border: 1px solid var(--eb-border);
  border-left: 3px solid var(--eb-primary);
  border-radius: 12px;
  background: var(--eb-surface);
  box-shadow: 0 2px 10px var(--eb-shadow);
}

.draft-card.is-confirmed {
  border-left-color: var(--eb-success);
}

.draft-card.is-dismissed {
  border-left-color: var(--eb-text-tertiary);
  opacity: 0.62;
}

.draft-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.draft-head-left {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.draft-title {
  color: var(--eb-text-strong);
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.draft-ledger {
  color: var(--eb-text-tertiary);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.draft-main {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.draft-name {
  color: var(--eb-text);
  font-size: 16px;
  font-weight: 700;
  overflow-wrap: anywhere;
}

.draft-amount {
  color: var(--eb-text);
  font-size: 18px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}

.draft-meta {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 16px;
}

.meta-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.meta-item.span-2 {
  grid-column: 1 / -1;
}

.meta-label {
  color: var(--eb-text-tertiary);
  font-size: 11px;
}

.meta-value {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  color: var(--eb-text);
  font-size: 13px;
  overflow-wrap: anywhere;
}

.meta-note {
  white-space: pre-wrap;
}

.draft-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.draft-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.composer {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px 14px;
  border-top: 1px solid var(--eb-border);
  background: var(--eb-surface);
}

.image-preview {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.image-preview :deep(.n-image) {
  border-radius: 8px;
  overflow: hidden;
}

.image-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--eb-text-secondary);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.composer-row {
  display: flex;
  align-items: flex-end;
  gap: 8px;
}

.composer-upload {
  display: inline-flex;
  flex-shrink: 0;
  width: auto;
}

.composer-input {
  flex: 1;
  min-width: 0;
}

.composer-send {
  flex-shrink: 0;
}

@media (max-width: 768px) {
  .assistant-page {
    height: calc(100dvh - 104px);
  }

  .toolbar {
    padding: 8px 10px;
  }

  .model-select,
  .ledger-select,
  .reasoning-select {
    width: 100%;
  }

  .toolbar-field {
    flex: 1 1 180px;
  }

  .toolbar-select {
    min-width: 0;
    flex: 1;
  }

  .chat-inner {
    padding: 14px 12px 12px;
  }

  .draft-meta {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useMessage, type UploadFileInfo } from 'naive-ui'
import AiChatHistory from '@/components/ai/AiChatHistory.vue'
import MarkdownMessage from '@/components/ai/MarkdownMessage.vue'
import BillFormModal from '@/components/ledger/BillFormModal.vue'
import {
  ArrowDownIcon,
  CheckIcon,
  CopyIcon,
  CpuIcon,
  EditIcon,
  HistoryIcon,
  ImageIcon,
  PlusIcon,
  RefreshIcon,
  SendIcon,
  SparklesIcon,
  StopIcon,
} from '@/components/icons'
import {
  chatAiStream,
  type AiChatImage,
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
  type AiChatEntry,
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
const streamingEntryId = ref<string | null>(null)
let abortController: AbortController | null = null
const pendingImage = ref<PickedImage | null>(null)
const editingEntryId = ref<string | null>(null)
const uploadingImage = ref(false)
const processedFiles = new Set<string>()
const scrollRef = ref<ScrollbarHandle | null>(null)
const composerRef = ref<{ focus: () => void } | null>(null)

const showHistory = ref(true)
const historyDrawerOpen = ref(false)
const isNarrow = ref(false)
const autoFollow = ref(true)
const showScrollButton = ref(false)
const draggingImage = ref(false)
let dragDepth = 0
const copyingEntryId = ref('')
let copyTimer: ReturnType<typeof setTimeout> | null = null

const reasoningOpen = reactive<Record<string, boolean>>({})
const reasoningTouched = new Set<string>()

const showBillModal = ref(false)
const billLedger = ref<Ledger | null>(null)
const billPreset = ref<BillPreset | null>(null)
const confirmingCard = ref<AiChatDraftCard | null>(null)
const confirmingEntryId = ref<string | null>(null)

const prefsHydrated = ref(false)
let hasStoredPrefs = false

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
  () => activeModel.value?.supportsVision === true && !uploadingImage.value,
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

const historyItems = computed(() => chat.sortedConversations)

function updateNarrow(): void {
  isNarrow.value = window.innerWidth <= 1024
  if (!isNarrow.value) historyDrawerOpen.value = false
}

function toggleHistory(): void {
  if (isNarrow.value) {
    historyDrawerOpen.value = true
  } else {
    showHistory.value = !showHistory.value
  }
}

watch(
  () => auth.user?.id,
  (userId) => {
    prefsHydrated.value = false
    hasStoredPrefs = false
    if (!userId) return
    try {
      const raw = localStorage.getItem(`eb-ai-prefs:${userId}`)
      if (raw) {
        const prefs = JSON.parse(raw) as {
          modelId?: string | null
          reasoning?: string
          ledgerId?: string
          showHistory?: boolean
        }
        hasStoredPrefs = true
        if (prefs.modelId !== undefined) selectedModelId.value = prefs.modelId
        if (typeof prefs.reasoning === 'string') selectedReasoning.value = prefs.reasoning
        if (typeof prefs.ledgerId === 'string') selectedLedgerId.value = prefs.ledgerId
        if (typeof prefs.showHistory === 'boolean') showHistory.value = prefs.showHistory
      }
    } catch {
      hasStoredPrefs = false
    }
    void nextTick(() => {
      prefsHydrated.value = true
    })
  },
  { immediate: true },
)

watch(
  () => [
    selectedModelId.value,
    selectedReasoning.value,
    selectedLedgerId.value,
    showHistory.value,
  ] as const,
  () => {
    if (!prefsHydrated.value || !auth.user?.id) return
    try {
      localStorage.setItem(
        `eb-ai-prefs:${auth.user.id}`,
        JSON.stringify({
          modelId: selectedModelId.value,
          reasoning: selectedReasoning.value,
          ledgerId: selectedLedgerId.value,
          showHistory: showHistory.value,
        }),
      )
    } catch {
      // ignore storage failures
    }
  },
)

watch(
  () => [
    modelsStore.loaded,
    modelsStore.availableModels,
    modelsStore.effectiveDefaultId,
  ] as const,
  () => {
    if (!modelsStore.loaded) return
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
    const model = activeModel.value
    if (!model) return
    const levels = model.reasoningLevels
    if (!selectedReasoning.value || !levels.includes(selectedReasoning.value)) {
      selectedReasoning.value = preferredReasoning(levels)
    }
  },
  { immediate: true },
)

watch(
  () => ledgerStore.loaded ? ledgerStore.myLedgers.map((ledger) => ledger.id).join(',') : '',
  (joined) => {
    if (!ledgerStore.loaded) return
    const ids = joined ? joined.split(',') : []
    if (selectedLedgerId.value && !ids.includes(selectedLedgerId.value)) {
      selectedLedgerId.value = ids[0] ?? ''
    }
  },
)

watch(
  () => {
    const list = chat.entries
    const last = list[list.length - 1]
    return [
      list.length,
      last?.content?.length ?? 0,
      last?.reasoning?.length ?? 0,
      last?.cards?.length ?? 0,
      last?.tools?.length ?? 0,
      last?.stopped ?? false,
      last?.error ?? false,
    ] as const
  },
  () => {
    if (autoFollow.value) scrollToBottom(false)
  },
)

watch(
  () => chat.activeId,
  () => {
    autoFollow.value = true
    showScrollButton.value = false
    scrollToBottom(false)
  },
)

function scrollToBottom(smooth = true) {
  void nextTick(() => {
    scrollRef.value?.scrollTo({
      top: 10_000_000,
      behavior: smooth ? 'smooth' : 'auto',
    })
  })
}

function onChatScroll(event: Event): void {
  const el = event.target as HTMLElement | null
  if (!el) return
  const distance = el.scrollHeight - el.scrollTop - el.clientHeight
  autoFollow.value = distance < 90
  showScrollButton.value = distance > 140
}

function focusComposer(): void {
  void nextTick(() => composerRef.value?.focus())
}

function formatEntryTime(ts: number): string {
  return new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
  }).format(new Date(ts))
}

function toolLabel(name: string): string {
  const key = `aiAssistant.tools.${name}`
  return te(key) ? t(key) : name
}

function isReasoningExpanded(entryId: string): boolean {
  return reasoningOpen[entryId] ?? false
}

function toggleReasoning(entryId: string): void {
  reasoningTouched.add(entryId)
  reasoningOpen[entryId] = !isReasoningExpanded(entryId)
}

function isEntryStreaming(entry: AiChatEntry): boolean {
  return streamingEntryId.value === entry.id
}

function userDisplayText(entry: AiChatEntry): string {
  if (entry.content) return entry.content
  if (entry.imagePreview || entry.imageName) return t('aiAssistant.imageOnly')
  return ''
}

function buildRequestMessages(entries: AiChatEntry[]): AiChatMessage[] {
  const clip = (value: string, max: number) =>
    Array.from(value).slice(0, max).join('')
  const items = entries
    .filter((entry) => !entry.error)
    .map((entry) => ({
      role: entry.role,
      content: clip(
        entry.content.trim() ||
          (entry.role === 'user' && entry.imageName ? t('aiAssistant.imageOnly') : ''),
        4000,
      ),
    }))
    .filter((item) => item.role === 'user' || item.content.length > 0)
  const result: AiChatMessage[] = []
  let total = 0
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const item = items[i]!
    if (result.length >= 20) break
    if (result.length > 0 && total + item.content.length > 15_600) break
    result.unshift(item)
    total += item.content.length
  }
  return result
}

function onInputKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  if (event.key === 'Enter' && !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault()
    void sendMessage()
  }
}

function loadImageError(error: unknown): void {
  const code = error instanceof Error ? error.message : ''
  if (code === 'IMAGE_TOO_LARGE') {
    message.error(t('aiAssistant.errImageTooLarge'))
  } else if (code === 'UNSUPPORTED_IMAGE') {
    message.error(t('aiAssistant.errImageType'))
  } else {
    message.error(t('aiAssistant.errImageRead'))
  }
}

async function addImageFile(raw: File): Promise<void> {
  if (activeModel.value && !activeModel.value.supportsVision) {
    message.warning(t('aiAssistant.errImageUnsupported'))
    return
  }
  uploadingImage.value = true
  try {
    pendingImage.value = await compressImageFile(raw)
  } catch (error) {
    loadImageError(error)
  } finally {
    uploadingImage.value = false
  }
}

async function handleFiles(files: UploadFileInfo[]) {
  for (const file of files) {
    if (processedFiles.has(file.id)) continue
    processedFiles.add(file.id)
    const raw = file.file
    if (raw) await addImageFile(raw)
  }
}

function onPaste(event: ClipboardEvent): void {
  const items = event.clipboardData?.items
  if (!items) return
  const imageItems = Array.from(items).filter(
    (item) => item.kind === 'file' && item.type.startsWith('image/'),
  )
  if (!imageItems.length) return
  event.preventDefault()
  const file = imageItems[0]?.getAsFile()
  if (file) void addImageFile(file)
}

function hasDraggedImage(event: DragEvent): boolean {
  const items = event.dataTransfer?.items
  if (items) {
    for (const item of Array.from(items)) {
      if (item.kind === 'file' && item.type.startsWith('image/')) return true
    }
  }
  const files = event.dataTransfer?.files
  if (files?.length) {
    return Array.from(files).some((file) => file.type.startsWith('image/'))
  }
  return false
}

function onChatDragEnter(event: DragEvent): void {
  if (!hasDraggedImage(event)) return
  event.preventDefault()
  dragDepth += 1
  draggingImage.value = true
}

function onChatDragOver(event: DragEvent): void {
  if (!hasDraggedImage(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
  draggingImage.value = true
}

function onChatDragLeave(event: DragEvent): void {
  if (!draggingImage.value) return
  event.preventDefault()
  dragDepth = Math.max(0, dragDepth - 1)
  if (dragDepth === 0) draggingImage.value = false
}

function onChatDrop(event: DragEvent): void {
  if (!hasDraggedImage(event)) return
  event.preventDefault()
  dragDepth = 0
  draggingImage.value = false
  const files = Array.from(event.dataTransfer?.files ?? []).filter((file) =>
    file.type.startsWith('image/'),
  )
  if (!files.length) return
  if (activeModel.value && !activeModel.value.supportsVision) {
    message.warning(t('aiAssistant.errImageUnsupported'))
    return
  }
  void addImageFile(files[0]!)
}

async function runAssistant(input: {
  messages: AiChatMessage[]
  image?: AiChatImage
  modelId: string
  ledgerId?: string
  reasoningLevel?: string
}): Promise<void> {
  if (sending.value) return
  const entryId = chat.addAssistantEntry({
    reasoningLevel: input.reasoningLevel ?? null,
  })
  sending.value = true
  streamingEntryId.value = entryId
  abortController = new AbortController()
  autoFollow.value = true
  showScrollButton.value = false
  scrollToBottom()
  const payload: AiChatRequest = {
    modelId: input.modelId,
    ledgerId: input.ledgerId,
    messages: input.messages,
    image: input.image,
    reasoningLevel: input.reasoningLevel,
  }
  let streamDone = false
  try {
    await chatAiStream(payload, {
      signal: abortController.signal,
      onEvent: (event) => {
        if (event.type === 'meta') {
          return
        }
        if (event.type === 'reasoning') {
          chat.appendAssistantReasoning(entryId, event.delta)
          if (!reasoningTouched.has(entryId)) reasoningOpen[entryId] = true
          return
        }
        if (event.type === 'delta') {
          if (!reasoningTouched.has(entryId) && reasoningOpen[entryId]) {
            reasoningOpen[entryId] = false
          }
          chat.appendAssistantDelta(entryId, event.delta)
          return
        }
        if (event.type === 'tool_start') {
          chat.startAssistantTool(entryId, event.id, event.name)
          return
        }
        if (event.type === 'tool_done') {
          chat.finishAssistantTool(entryId, event.id, event.ok)
          return
        }
        if (event.type === 'card') {
          chat.addAssistantCard(entryId, event.card)
          return
        }
        if (event.type === 'done') {
          streamDone = true
          const entry = chat.entries.find((item) => item.id === entryId)
          const content = event.reply?.trim() || entry?.content?.trim() || ''
          chat.finishAssistant(entryId, {
            content:
              content || (entry?.cards?.length ? '' : t('aiAssistant.emptyReply')),
            reasoning: event.reasoning ?? entry?.reasoning ?? '',
            model: event.model,
            reasoningLevel: event.reasoningLevel ?? null,
            usage: event.usage,
          })
          if (!reasoningTouched.has(entryId)) reasoningOpen[entryId] = false
          return
        }
        if (event.type === 'error') {
          throw new Error(event.message)
        }
      },
    })
    if (!streamDone) {
      throw new Error(t('aiAssistant.errStreamClosed'))
    }
  } catch (error) {
    const aborted =
      (error instanceof DOMException && error.name === 'AbortError') ||
      (error instanceof Error && error.name === 'AbortError')
    const entry = chat.entries.find((item) => item.id === entryId)
    if (aborted) {
      chat.finishAssistant(entryId, {
        stopped: true,
        content: entry?.content ?? '',
      })
    } else {
      const detail =
        error instanceof Error && error.message
          ? error.message
          : getApiErrorMessage(error, t('common.errRequest'))
      const partial = entry?.content?.trim()
      chat.finishAssistant(entryId, {
        content: partial || t('aiAssistant.errorBubble', { msg: detail }),
        error: true,
      })
    }
  } finally {
    if (streamingEntryId.value === entryId) {
      sending.value = false
      streamingEntryId.value = null
      abortController = null
    }
    scrollToBottom()
    focusComposer()
  }
}

async function sendMessage(): Promise<void> {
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
  if (editingEntryId.value) {
    chat.truncateFrom(editingEntryId.value)
    editingEntryId.value = null
  }
  chat.addUserMessage({
    content: text,
    imagePreview: image?.dataUrl,
    imageName: image?.name,
  })
  draft.value = ''
  pendingImage.value = null
  const requestMessages = buildRequestMessages(chat.entries)
  await runAssistant({
    messages: requestMessages,
    image: image ? { dataUrl: image.dataUrl, name: image.name } : undefined,
    modelId: model.id,
    ledgerId: selectedLedgerId.value || undefined,
    reasoningLevel: selectedReasoning.value || undefined,
  })
}

function sendQuickPrompt(text: string) {
  if (sending.value) return
  if (!activeModel.value) {
    message.warning(t('aiAssistant.errModelRequired'))
    return
  }
  draft.value = text
  void sendMessage()
}

function stopGeneration(): void {
  abortController?.abort()
}

async function regenerateEntry(entry: AiChatEntry): Promise<void> {
  if (sending.value) return
  clearEditingState(true)
  const model = activeModel.value
  if (!model) {
    message.warning(t('aiAssistant.errModelRequired'))
    return
  }
  const list = chat.entries
  const index = list.findIndex((item) => item.id === entry.id)
  if (index < 0) return
  let userIndex = index - 1
  while (userIndex >= 0 && list[userIndex]?.role !== 'user') userIndex -= 1
  if (userIndex < 0) return
  const userEntry = list[userIndex]!
  const image =
    userEntry.imagePreview && userEntry.imageName
      ? { dataUrl: userEntry.imagePreview, name: userEntry.imageName }
      : undefined
  if (userEntry.imageName && !image) {
    message.warning(t('aiAssistant.errImageExpired'))
    return
  }
  chat.truncateFrom(entry.id)
  const requestMessages = buildRequestMessages(chat.entries)
  await runAssistant({
    messages: requestMessages,
    image,
    modelId: model.id,
    ledgerId: selectedLedgerId.value || undefined,
    reasoningLevel: selectedReasoning.value || undefined,
  })
}

function editUserMessage(entry: AiChatEntry): void {
  if (sending.value) return
  if (entry.imageName && !entry.imagePreview) {
    message.warning(t('aiAssistant.errImageExpired'))
  }
  editingEntryId.value = entry.id
  draft.value = entry.content
  pendingImage.value =
    entry.imagePreview && entry.imageName
      ? { dataUrl: entry.imagePreview, name: entry.imageName }
      : null
  autoFollow.value = true
  scrollToBottom(false)
  focusComposer()
}

function cancelEdit(): void {
  editingEntryId.value = null
  draft.value = ''
  pendingImage.value = null
  focusComposer()
}

function clearEditingState(clearDraft: boolean): void {
  if (!editingEntryId.value) return
  editingEntryId.value = null
  if (clearDraft) {
    draft.value = ''
    pendingImage.value = null
  }
}

async function copyText(text: string, entryId: string): Promise<void> {
  if (!text.trim()) return
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const textarea = document.createElement('textarea')
    textarea.value = text
    textarea.style.position = 'fixed'
    textarea.style.opacity = '0'
    document.body.appendChild(textarea)
    textarea.select()
    document.execCommand('copy')
    textarea.remove()
  }
  copyingEntryId.value = entryId
  if (copyTimer) clearTimeout(copyTimer)
  copyTimer = setTimeout(() => {
    copyingEntryId.value = ''
  }, 1600)
}

function startNewChat(): void {
  if (sending.value) stopGeneration()
  chat.newConversation()
  editingEntryId.value = null
  draft.value = ''
  pendingImage.value = null
  historyDrawerOpen.value = false
  autoFollow.value = true
  showScrollButton.value = false
  scrollToBottom(false)
  focusComposer()
}

function selectConversation(id: string): void {
  if (sending.value) stopGeneration()
  clearEditingState(true)
  chat.selectConversation(id)
  historyDrawerOpen.value = false
  autoFollow.value = true
  scrollToBottom(false)
}

function deleteConversation(id: string): void {
  if (sending.value && chat.activeId === id) stopGeneration()
  if (chat.activeId === id) clearEditingState(true)
  chat.deleteConversation(id)
  autoFollow.value = true
  scrollToBottom(false)
}

function renameConversation(id: string, title: string): void {
  chat.renameConversation(id, title)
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

function confirmCard(entryId: string, card: AiChatDraftCard) {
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
  confirmingEntryId.value = entryId
  showBillModal.value = true
}

function dismissCard(entryId: string, card: AiChatDraftCard) {
  if (card.status !== 'pending') return
  chat.setCardStatus(entryId, card.cardId, 'dismissed')
  message.info(t('aiAssistant.msgDraftIgnored'))
}

function onBillSaved() {
  if (confirmingCard.value && confirmingEntryId.value) {
    chat.setCardStatus(
      confirmingEntryId.value,
      confirmingCard.value.cardId,
      'confirmed',
    )
  }
  confirmingCard.value = null
  confirmingEntryId.value = null
  billPreset.value = null
}

function onBillModalShow(value: boolean) {
  showBillModal.value = value
  if (!value) {
    confirmingCard.value = null
    confirmingEntryId.value = null
    billPreset.value = null
  }
}

function goLedger(ledgerId: string): void {
  if (!ledgerStore.getLedger(ledgerId)) return
  void router.push({ name: 'ledger-bills', params: { id: ledgerId } })
}

function goModels() {
  void router.push('/ai/models')
}

onMounted(async () => {
  updateNarrow()
  window.addEventListener('resize', updateNarrow)
  void modelsStore.ensureLoaded()
  await ledgerStore.ensureInitialized()
  const queryLedger = String(route.query.ledger ?? '')
  if (queryLedger && ledgerStore.myLedgers.some((ledger) => ledger.id === queryLedger)) {
    selectedLedgerId.value = queryLedger
  } else if (!hasStoredPrefs && ledgerStore.myLedgers.length > 0) {
    selectedLedgerId.value = ledgerStore.myLedgers[0]!.id
  }
  scrollToBottom(false)
})

onBeforeUnmount(() => {
  abortController?.abort()
  window.removeEventListener('resize', updateNarrow)
  if (copyTimer) clearTimeout(copyTimer)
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
        <n-button quaternary @click="toggleHistory">
          <template #icon><HistoryIcon :size="16" /></template>
          {{ t('aiAssistant.history') }}
        </n-button>
        <n-button quaternary :disabled="sending && chat.entries.length === 0" @click="startNewChat">
          <template #icon><RefreshIcon :size="16" /></template>
          {{ t('aiAssistant.newChat') }}
        </n-button>
        <n-button quaternary @click="goModels">
          <template #icon><CpuIcon :size="16" /></template>
          {{ t('aiAssistant.manageModels') }}
        </n-button>
      </n-space>
    </n-el>

    <n-el class="assistant-body">
      <n-el v-if="showHistory && !isNarrow" class="history-sidebar">
        <AiChatHistory
          :conversations="historyItems"
          :active-id="chat.activeId"
          @select="selectConversation"
          @new="startNewChat"
          @rename="renameConversation"
          @delete="deleteConversation"
        />
      </n-el>

      <n-el
        class="assistant-main"
        @dragenter="onChatDragEnter"
        @dragover="onChatDragOver"
        @dragleave="onChatDragLeave"
        @drop="onChatDrop"
      >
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
            <n-scrollbar
              ref="scrollRef"
              class="chat-scrollbar"
              :on-scroll="onChatScroll"
            >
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
                      :class="[`is-${entry.role}`, { 'is-error': entry.error }]"
                    >
                      <template v-if="entry.role === 'user'">
                        <n-el class="user-col">
                          <n-el class="bubble user-bubble">
                            <n-image
                              v-if="entry.imagePreview"
                              :src="entry.imagePreview"
                              :width="160"
                              class="user-image"
                              object-fit="cover"
                            />
                            <n-el v-if="userDisplayText(entry)" tag="span" class="bubble-text">
                              {{ userDisplayText(entry) }}
                            </n-el>
                          </n-el>
                          <n-el class="msg-actions is-user-actions">
                            <n-el tag="span" class="msg-meta">{{ formatEntryTime(entry.createdAt) }}</n-el>
                            <n-tooltip>
                              <template #trigger>
                                <n-button
                                  quaternary
                                  circle
                                  size="tiny"
                                  :aria-label="t('aiAssistant.copy')"
                                  @click="copyText(userDisplayText(entry), entry.id)"
                                >
                                  <template #icon>
                                    <CheckIcon v-if="copyingEntryId === entry.id" :size="14" />
                                    <CopyIcon v-else :size="14" />
                                  </template>
                                </n-button>
                              </template>
                              {{ copyingEntryId === entry.id ? t('aiAssistant.copied') : t('aiAssistant.copy') }}
                            </n-tooltip>
                            <n-tooltip>
                              <template #trigger>
                                <n-button
                                  quaternary
                                  circle
                                  size="tiny"
                                  :disabled="sending"
                                  :aria-label="t('aiAssistant.editMessage')"
                                  @click="editUserMessage(entry)"
                                >
                                  <template #icon><EditIcon :size="14" /></template>
                                </n-button>
                              </template>
                              {{ t('aiAssistant.editMessage') }}
                            </n-tooltip>
                          </n-el>
                        </n-el>
                      </template>

                      <template v-else>
                        <n-el class="assistant-col">
                          <n-el v-if="entry.reasoning?.trim()" class="reasoning-block">
                            <n-button
                              quaternary
                              size="tiny"
                              class="reasoning-toggle"
                              @click="toggleReasoning(entry.id)"
                            >
                              <template #icon>
                                <n-el
                                  tag="span"
                                  class="reasoning-caret"
                                  :class="{ 'is-open': isReasoningExpanded(entry.id) }"
                                >
                                  <CaretDownIcon :size="13" />
                                </n-el>
                              </template>
                              {{
                                isEntryStreaming(entry) && !entry.content
                                  ? t('aiAssistant.reasoningThinking')
                                  : t('aiAssistant.reasoningDone')
                              }}
                            </n-button>
                            <n-el
                              v-if="isReasoningExpanded(entry.id)"
                              class="reasoning-body"
                            >
                              <MarkdownMessage :content="entry.reasoning" />
                            </n-el>
                          </n-el>

                          <n-el v-if="entry.tools?.length" class="tool-steps">
                            <n-el
                              v-for="tool in entry.tools"
                              :key="tool.id"
                              class="tool-step"
                              :class="`is-${tool.status}`"
                            >
                              <n-el class="tool-dot" />
                              <n-el tag="span">{{ toolLabel(tool.name) }}</n-el>
                            </n-el>
                          </n-el>

                          <n-el
                            v-if="entry.content || isEntryStreaming(entry) || entry.stopped || entry.error"
                            class="bubble assistant-bubble"
                            :class="{
                              'is-error-bubble': entry.error,
                              'is-streaming': isEntryStreaming(entry),
                            }"
                          >
                            <MarkdownMessage v-if="entry.content" :content="entry.content" />
                            <n-el
                              v-else-if="isEntryStreaming(entry)"
                              class="typing-line"
                            >
                              <n-el tag="span" class="typing-dots" aria-hidden="true">
                                <n-el tag="i" /><n-el tag="i" /><n-el tag="i" />
                              </n-el>
                              <n-el tag="span">{{ t('aiAssistant.thinking') }}</n-el>
                            </n-el>
                            <n-el v-else-if="entry.stopped" class="stopped-line">
                              {{ t('aiAssistant.stopped') }}
                            </n-el>
                            <n-el
                              v-if="isEntryStreaming(entry) && entry.content"
                              tag="span"
                              class="stream-cursor"
                              aria-hidden="true"
                            />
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
                                <n-el class="draft-title">{{ t('aiAssistant.draftTitle') }}</n-el>
                                <n-el tag="span" class="draft-ledger">{{ card.ledgerName }}</n-el>
                              </n-el>
                              <n-tag
                                size="small"
                                round
                                :bordered="false"
                                :type="card.status === 'confirmed' ? 'success' : card.status === 'dismissed' ? 'default' : 'warning'"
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
                              <n-el class="draft-amount">{{ formatMoney(card.amount) }}</n-el>
                            </n-el>

                            <n-el class="draft-meta">
                              <n-el class="meta-item">
                                <n-el tag="span" class="meta-label">{{ t('aiAssistant.draftDate') }}</n-el>
                                <n-el tag="span" class="meta-value">{{ card.date }}</n-el>
                              </n-el>
                              <n-el class="meta-item">
                                <n-el tag="span" class="meta-label">{{ t('aiAssistant.draftCategory') }}</n-el>
                                <n-el class="meta-value">
                                  <n-el tag="span">{{ cardCategoryText(card) }}</n-el>
                                  <n-tag v-if="!card.categoryId" size="small" round :bordered="false" type="warning">
                                    {{ t('aiAssistant.draftCategoryPick') }}
                                  </n-tag>
                                </n-el>
                              </n-el>
                              <n-el class="meta-item">
                                <n-el tag="span" class="meta-label">{{ t('aiAssistant.draftPayer') }}</n-el>
                                <n-el tag="span" class="meta-value">{{ card.payerName }}</n-el>
                              </n-el>
                              <n-el class="meta-item">
                                <n-el tag="span" class="meta-label">{{ t('aiAssistant.draftBearers') }}</n-el>
                                <n-el tag="span" class="meta-value">{{ cardBearersText(card) }}</n-el>
                              </n-el>
                              <n-el v-if="card.note" class="meta-item span-2">
                                <n-el tag="span" class="meta-label">{{ t('aiAssistant.draftNote') }}</n-el>
                                <n-el tag="span" class="meta-value meta-note">{{ card.note }}</n-el>
                              </n-el>
                            </n-el>

                            <n-el v-if="card.status === 'pending'" class="draft-actions">
                              <n-button
                                type="primary"
                                size="small"
                                :disabled="!cardWritable(card)"
                                @click="confirmCard(entry.id, card)"
                              >
                                {{ t('aiAssistant.confirmBill') }}
                              </n-button>
                              <n-button size="small" quaternary @click="dismissCard(entry.id, card)">
                                {{ t('aiAssistant.ignoreDraft') }}
                              </n-button>
                              <n-el v-if="!cardLedger(card)" tag="span" class="draft-hint">
                                {{ t('aiAssistant.draftLedgerMissing') }}
                              </n-el>
                              <n-el v-else-if="!cardWritable(card)" tag="span" class="draft-hint">
                                {{ t('aiAssistant.errNoWrite') }}
                              </n-el>
                            </n-el>
                            <n-el v-else-if="card.status === 'confirmed'" class="draft-actions">
                              <n-button
                                v-if="cardLedger(card)"
                                text
                                type="primary"
                                size="small"
                                @click="goLedger(card.ledgerId)"
                              >
                                {{ t('aiAssistant.viewLedger') }}
                              </n-button>
                            </n-el>
                          </n-el>

                          <n-el v-if="!isEntryStreaming(entry)" class="msg-actions">
                            <n-el tag="span" class="msg-meta">
                              {{ formatEntryTime(entry.createdAt) }}
                              <template v-if="entry.model"> · {{ entry.model }}</template>
                              <template v-if="entry.usage?.totalTokens">
                                · {{ t('aiAssistant.tokens', { n: entry.usage.totalTokens }) }}
                              </template>
                            </n-el>
                            <n-tooltip v-if="entry.content">
                              <template #trigger>
                                <n-button
                                  quaternary
                                  circle
                                  size="tiny"
                                  :aria-label="t('aiAssistant.copy')"
                                  @click="copyText(entry.content, entry.id)"
                                >
                                  <template #icon>
                                    <CheckIcon v-if="copyingEntryId === entry.id" :size="14" />
                                    <CopyIcon v-else :size="14" />
                                  </template>
                                </n-button>
                              </template>
                              {{ copyingEntryId === entry.id ? t('aiAssistant.copied') : t('aiAssistant.copy') }}
                            </n-tooltip>
                            <n-tooltip>
                              <template #trigger>
                                <n-button
                                  quaternary
                                  circle
                                  size="tiny"
                                  :disabled="sending"
                                  :aria-label="entry.error ? t('common.retry') : t('aiAssistant.regenerate')"
                                  @click="regenerateEntry(entry)"
                                >
                                  <template #icon><RefreshIcon :size="14" /></template>
                                </n-button>
                              </template>
                              {{ entry.error ? t('common.retry') : t('aiAssistant.regenerate') }}
                            </n-tooltip>
                          </n-el>
                        </n-el>
                      </template>
                    </n-el>
                  </n-el>
                </template>
              </n-el>
            </n-scrollbar>
            <n-button
              v-if="showScrollButton"
              circle
              secondary
              size="small"
              class="scroll-bottom-btn"
              :aria-label="t('aiAssistant.scrollToBottom')"
              @click="autoFollow = true; showScrollButton = false; scrollToBottom()"
            >
              <template #icon><ArrowDownIcon :size="16" /></template>
            </n-button>
          </n-el>

        <n-el class="composer" @paste="onPaste">
          <n-el v-if="editingEntryId" class="edit-banner">
            <n-el tag="span">{{ t('aiAssistant.editingMessage') }}</n-el>
            <n-button quaternary size="tiny" :disabled="sending" @click="cancelEdit">
              {{ t('aiAssistant.cancelEdit') }}
            </n-button>
          </n-el>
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
              ref="composerRef"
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
              v-if="sending"
              type="primary"
              circle
              class="composer-send composer-stop"
              :title="t('aiAssistant.stop')"
              :aria-label="t('aiAssistant.stop')"
              @click="stopGeneration"
            >
              <template #icon><StopIcon :size="15" /></template>
            </n-button>
            <n-button
              v-else
              type="primary"
              circle
              class="composer-send"
              :disabled="!canSend"
              :title="t('aiAssistant.send')"
              :aria-label="t('aiAssistant.send')"
              @click="sendMessage"
            >
              <template #icon><SendIcon :size="16" /></template>
            </n-button>
          </n-el>
          <n-el class="composer-foot">
            <n-el tag="span">{{ t('aiAssistant.composerHint') }}</n-el>
            <n-el tag="span" class="char-count">{{ draft.length }}/4000</n-el>
          </n-el>
        </n-el>

        <n-el v-if="draggingImage" class="chat-drop-overlay">
          <n-el class="drop-box">
            <n-el class="drop-icon"><ImageIcon :size="28" /></n-el>
            <n-el tag="span">{{ t('aiAssistant.dropImage') }}</n-el>
          </n-el>
        </n-el>
      </n-el>
    </n-el>
    </n-el>

    <n-drawer
      v-model:show="historyDrawerOpen"
      placement="left"
      :width="300"
    >
      <n-drawer-content
        :native-scrollbar="false"
        closable
        body-content-style="padding: 8px; height: 100%;"
      >
        <template #header>
          <n-el class="drawer-head">
            <n-el tag="span">{{ t('aiAssistant.history') }}</n-el>
            <n-button quaternary size="tiny" @click="startNewChat">
              <template #icon><PlusIcon :size="14" /></template>
              {{ t('aiAssistant.newChat') }}
            </n-button>
          </n-el>
        </template>
        <AiChatHistory
          :conversations="historyItems"
          :active-id="chat.activeId"
          :show-header="false"
          @select="selectConversation"
          @new="startNewChat"
          @rename="renameConversation"
          @delete="deleteConversation"
        />
      </n-drawer-content>
    </n-drawer>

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

.assistant-body {
  display: flex;
  flex: 1;
  gap: 12px;
  min-height: 0;
}

.history-sidebar {
  display: flex;
  flex-shrink: 0;
  width: 260px;
  min-height: 0;
  border: 1px solid var(--eb-border);
  border-radius: 16px;
  background: var(--eb-surface);
  overflow: hidden;
}

.history-sidebar :deep(.chat-history) {
  border: none;
  border-radius: 0;
  background: transparent;
}

.drawer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
}

.assistant-main {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  min-height: 0;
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
  width: 280px;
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
  position: relative;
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
  gap: 18px;
}

.message {
  display: flex;
  width: 100%;
  min-width: 0;
}

.message.is-user {
  justify-content: flex-end;
}

.message.is-assistant {
  justify-content: flex-start;
}

.user-col {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 4px;
  max-width: min(720px, 88%);
  min-width: 0;
}

.assistant-col {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
  max-width: min(760px, 94%);
  min-width: 0;
}

.bubble {
  max-width: 100%;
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

.assistant-bubble {
  width: fit-content;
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

.assistant-bubble.is-streaming {
  min-width: 88px;
}

.typing-line,
.stopped-line {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.stopped-line {
  color: var(--eb-text-tertiary);
  font-size: 12px;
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

.stream-cursor {
  display: inline-block;
  width: 2px;
  height: 1em;
  margin-left: 2px;
  border-radius: 1px;
  background: var(--eb-primary);
  vertical-align: text-bottom;
  animation: cursor-blink 0.9s steps(2, start) infinite;
}

@keyframes cursor-blink {
  to {
    visibility: hidden;
  }
}

.reasoning-block {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  width: 100%;
  min-width: 0;
}

.reasoning-toggle {
  height: auto;
  padding: 2px 6px;
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.reasoning-caret {
  display: inline-flex;
  align-items: center;
  transition: transform 0.16s ease;
}

.reasoning-caret.is-open {
  transform: rotate(180deg);
}

.reasoning-body {
  width: 100%;
  max-height: 240px;
  padding: 8px 12px;
  border-left: 2px solid var(--eb-border);
  border-radius: 0 8px 8px 0;
  background: var(--eb-surface-soft);
  color: var(--eb-text-secondary);
  font-size: 12.5px;
  line-height: 1.6;
  overflow: auto;
}

.tool-steps {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.tool-step {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 10px;
  border: 1px solid var(--eb-border-soft);
  border-radius: 999px;
  background: var(--eb-surface-soft);
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.tool-dot {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--eb-text-tertiary);
}

.tool-step.is-running .tool-dot {
  background: var(--eb-primary);
  animation: tool-pulse 1s infinite ease-in-out;
}

.tool-step.is-running {
  color: var(--eb-primary);
}

.tool-step.is-done .tool-dot {
  background: var(--eb-success);
}

.tool-step.is-error .tool-dot {
  background: var(--eb-error);
}

.tool-step.is-error {
  color: var(--eb-error);
}

@keyframes tool-pulse {
  0%,
  100% {
    opacity: 0.35;
    transform: scale(0.85);
  }
  50% {
    opacity: 1;
    transform: scale(1);
  }
}

.msg-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px;
  min-height: 24px;
  opacity: 0;
  transition: opacity 0.15s ease;
}

.user-col:hover .msg-actions,
.assistant-col:hover .msg-actions,
.user-col:focus-within .msg-actions,
.assistant-col:focus-within .msg-actions {
  opacity: 1;
}

.msg-meta {
  margin-right: 4px;
  color: var(--eb-text-tertiary);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.user-col .msg-actions {
  justify-content: flex-end;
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

.scroll-bottom-btn {
  position: absolute;
  right: 18px;
  bottom: 16px;
  z-index: 6;
  box-shadow: 0 4px 14px var(--eb-shadow);
}

.composer {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px 10px;
  border-top: 1px solid var(--eb-border);
  background: var(--eb-surface);
}

.edit-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 4px 8px 4px 10px;
  border-left: 3px solid var(--eb-primary);
  border-radius: 0 8px 8px 0;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 12px;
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

.composer-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0 2px;
  color: var(--eb-text-tertiary);
  font-size: 11px;
}

.char-count {
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
}

.chat-drop-overlay {
  position: absolute;
  inset: 0;
  z-index: 20;
  display: grid;
  place-items: center;
  background: var(--eb-surface);
}

.drop-box {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 28px 40px;
  border: 2px dashed var(--eb-primary);
  border-radius: 16px;
  background: var(--eb-surface-soft);
  color: var(--eb-primary);
  font-size: 14px;
  font-weight: 600;
}

.drop-icon {
  display: grid;
  place-items: center;
  width: 52px;
  height: 52px;
  border-radius: 14px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary);
}

@media (hover: none) {
  .msg-actions {
    opacity: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  .typing-dots i,
  .tool-step.is-running .tool-dot,
  .stream-cursor {
    animation: none;
  }

  .msg-actions,
  .reasoning-caret {
    transition: none;
  }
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

  .composer-foot > span:first-child {
    display: none;
  }

  .composer-foot {
    justify-content: flex-end;
  }
}
</style>

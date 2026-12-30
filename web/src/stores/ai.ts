import { computed, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import { i18n } from '@/i18n'
import { getApiErrorMessage } from '@/api/http'
import * as aiApi from '@/api/ai'
import type {
  AiBillDraftCard,
  AiModel,
  AiModelWritePayload,
  AiProvider,
  AiProviderWritePayload,
  AiTestPayload,
  AiTestResult,
  AiUsage,
} from '@/api/ai'
import { useAuthStore } from '@/stores/auth'

/** 模型配置 Store：当前用户可见的供应商 / 模型（自己的 + 共享 / 公开）与默认模型 */
export const useAiModelsStore = defineStore('aiModels', () => {
  const auth = useAuthStore()
  const providers = ref<AiProvider[]>([])
  const models = ref<AiModel[]>([])
  const defaultModelId = ref<string | null>(null)
  const loaded = ref(false)
  const loading = ref(false)
  const loadError = ref('')

  let loadPromise: Promise<void> | null = null
  let loadedUserId: string | null = null

  watch(
    () => auth.user?.id,
    (userId) => {
      if (userId !== loadedUserId) {
        providers.value = []
        models.value = []
        defaultModelId.value = null
        loaded.value = false
        loading.value = false
        loadError.value = ''
        loadPromise = null
        loadedUserId = null
      }
    },
  )

  /** 可用于对话的已启用模型（模型与供应商均启用） */
  const availableModels = computed(() =>
    models.value.filter((model) => model.enabled),
  )

  /** 默认模型：用户偏好有效则用偏好，否则回退到第一个可用模型 */
  const effectiveDefaultId = computed<string | null>(() => {
    if (
      defaultModelId.value &&
      availableModels.value.some((m) => m.id === defaultModelId.value)
    ) {
      return defaultModelId.value
    }
    return availableModels.value[0]?.id ?? null
  })

  async function fetchAll(): Promise<void> {
    const [modelsResult, providersResult] = await Promise.all([
      aiApi.fetchAiModels(),
      aiApi.fetchAiProviders(),
    ])
    models.value = modelsResult.models
    defaultModelId.value = modelsResult.defaultModelId
    providers.value = providersResult.providers
  }

  async function ensureLoaded(force = false): Promise<void> {
    const userId = auth.user?.id
    if (userId == null) return
    if (!force && loaded.value && loadedUserId === userId) return
    if (!force && loadPromise) return loadPromise

    loading.value = true
    loadError.value = ''
    loadPromise = (async () => {
      try {
        const [modelsResult, providersResult] = await Promise.all([
          aiApi.fetchAiModels(),
          aiApi.fetchAiProviders(),
        ])
        if (auth.user?.id !== userId) return
        models.value = modelsResult.models
        defaultModelId.value = modelsResult.defaultModelId
        providers.value = providersResult.providers
        loaded.value = true
        loadedUserId = userId
      } catch (error) {
        loadError.value = getApiErrorMessage(
          error,
          i18n.global.t('aiModels.errLoad'),
        )
      } finally {
        loading.value = false
        loadPromise = null
      }
    })()
    return loadPromise
  }

  /** 写操作后刷新列表；刷新失败不覆盖已有数据（下次进入页面会强制重新加载） */
  async function refreshAfterMutation(): Promise<void> {
    try {
      await fetchAll()
    } catch {
      // 忽略：写操作本身已成功，列表会在下一次 ensureLoaded(true) 时同步
    }
  }

  async function createProvider(payload: AiProviderWritePayload): Promise<AiProvider> {
    const provider = await aiApi.createAiProvider(payload)
    await refreshAfterMutation()
    return provider
  }

  async function updateProvider(
    id: string,
    payload: AiProviderWritePayload,
  ): Promise<AiProvider> {
    const provider = await aiApi.updateAiProvider(id, payload)
    await refreshAfterMutation()
    return provider
  }

  async function deleteProvider(id: string): Promise<void> {
    await aiApi.deleteAiProvider(id)
    await refreshAfterMutation()
  }

  async function createModel(
    providerId: string,
    payload: AiModelWritePayload,
  ): Promise<AiModel> {
    const model = await aiApi.createAiModel(providerId, payload)
    await refreshAfterMutation()
    return model
  }

  async function updateModel(
    id: string,
    payload: AiModelWritePayload,
  ): Promise<AiModel> {
    const model = await aiApi.updateAiModel(id, payload)
    await refreshAfterMutation()
    return model
  }

  async function deleteModel(id: string): Promise<void> {
    await aiApi.deleteAiModel(id)
    await refreshAfterMutation()
  }

  async function setDefaultModel(id: string | null): Promise<void> {
    const result = await aiApi.updateAiPrefs(id)
    defaultModelId.value = result.defaultModelId
  }

  async function testModel(payload: AiTestPayload): Promise<AiTestResult> {
    return aiApi.testAiModel(payload)
  }

  /** 测试已保存模型 / 供应商后刷新列表（服务端会回写最近测试结果） */
  async function refreshModel(_id: string): Promise<void> {
    await refreshAfterMutation()
  }

  return {
    providers,
    models,
    defaultModelId,
    loaded,
    loading,
    loadError,
    availableModels,
    effectiveDefaultId,
    ensureLoaded,
    createProvider,
    updateProvider,
    deleteProvider,
    createModel,
    updateModel,
    deleteModel,
    setDefaultModel,
    testModel,
    refreshModel,
  }
})

export type AiChatCardStatus = 'pending' | 'confirmed' | 'dismissed'

/** 对话消息里的草稿卡片：附带本地状态（待确认 / 已记账 / 已忽略） */
export interface AiChatDraftCard extends AiBillDraftCard {
  cardId: string
  status: AiChatCardStatus
}

export interface AiChatToolStep {
  id: string
  name: string
  status: 'running' | 'done' | 'error'
}

export interface AiChatEntry {
  id: string
  role: 'user' | 'assistant'
  content: string
  /** 模型推理过程（若上游返回 reasoning_content） */
  reasoning?: string
  /** 用户消息附带的图片预览（dataURL），仅用于界面展示，不持久化 */
  imagePreview?: string
  imageName?: string
  /** 助手消息附带的草稿卡片 */
  cards?: AiChatDraftCard[]
  /** 助手调用工具的过程步骤 */
  tools?: AiChatToolStep[]
  /** 是否请求失败提示 */
  error?: boolean
  /** 是否被用户中止生成 */
  stopped?: boolean
  model?: string
  reasoningLevel?: string | null
  usage?: AiUsage | null
  createdAt: number
}

export interface AiConversation {
  id: string
  title: string
  createdAt: number
  updatedAt: number
  entries: AiChatEntry[]
}

const CHAT_STORAGE_PREFIX = 'eb-ai-chat-v1:'
const MAX_CONVERSATIONS = 30
const MAX_ENTRIES_PER_CONVERSATION = 200

/** 序列化对话（去掉大体积 dataURL，避免撑爆 localStorage） */
function serializeConversations(conversations: AiConversation[]): string {
  return JSON.stringify({
    conversations: conversations.slice(-MAX_CONVERSATIONS).map((conversation) => ({
      ...conversation,
      entries: conversation.entries.slice(-MAX_ENTRIES_PER_CONVERSATION).map((entry) => ({
        ...entry,
        imagePreview: undefined,
      })),
    })),
  })
}

function normalizeConversation(raw: unknown): AiConversation | null {
  if (!raw || typeof raw !== 'object') return null
  const item = raw as Partial<AiConversation>
  if (typeof item.id !== 'string' || !Array.isArray(item.entries)) return null
  const entries: AiChatEntry[] = item.entries
    .filter((entry): entry is AiChatEntry =>
      Boolean(entry && typeof entry === 'object' && typeof (entry as AiChatEntry).id === 'string'),
    )
    .map((entry) => ({
      ...entry,
      content: typeof entry.content === 'string' ? entry.content : '',
      cards: entry.cards?.map((card) => ({
        ...card,
        status: card.status === 'confirmed' || card.status === 'dismissed' ? card.status : 'pending',
      })),
      tools: entry.tools?.map((tool) => ({
        ...tool,
        status: tool.status === 'running' ? 'error' : tool.status,
      })),
      stopped: entry.stopped || undefined,
    }))
  return {
    id: item.id,
    title: typeof item.title === 'string' ? item.title : '',
    createdAt: typeof item.createdAt === 'number' ? item.createdAt : Date.now(),
    updatedAt: typeof item.updatedAt === 'number' ? item.updatedAt : Date.now(),
    entries,
  }
}

/** 助手会话 Store：本地持久化多会话历史（按用户隔离；刷新 / 切换账号保留当前用户历史） */
export const useAiChatStore = defineStore('aiChat', () => {
  const auth = useAuthStore()
  const conversations = ref<AiConversation[]>([])
  const activeId = ref('')
  let seq = 0
  let loadedUserId: string | null = null
  let saveTimer: ReturnType<typeof setTimeout> | null = null

  const activeConversation = computed(() => {
    const found = conversations.value.find((item) => item.id === activeId.value)
    return found ?? conversations.value[conversations.value.length - 1] ?? null
  })

  const entries = computed<AiChatEntry[]>(
    () => activeConversation.value?.entries ?? [],
  )

  const sortedConversations = computed(() =>
    [...conversations.value]
      .filter((conversation) => conversation.entries.length > 0)
      .sort((a, b) => b.updatedAt - a.updatedAt),
  )

  function nextId(prefix: string): string {
    seq += 1
    return `${prefix}-${Date.now()}-${seq}`
  }

  function persistNow(): void {
    if (!loadedUserId) return
    if (saveTimer) {
      clearTimeout(saveTimer)
      saveTimer = null
    }
    try {
      localStorage.setItem(
        `${CHAT_STORAGE_PREFIX}${loadedUserId}`,
        serializeConversations(conversations.value),
      )
    } catch {
      // localStorage 已满或禁用时忽略，内存中的会话仍可用
    }
  }

  function schedulePersist(): void {
    if (!loadedUserId) return
    if (saveTimer) clearTimeout(saveTimer)
    saveTimer = setTimeout(() => {
      saveTimer = null
      persistNow()
    }, 250)
  }

  function loadFromStorage(userId: string): void {
    conversations.value = []
    activeId.value = ''
    try {
      const raw = localStorage.getItem(`${CHAT_STORAGE_PREFIX}${userId}`)
      if (raw) {
        const data = JSON.parse(raw) as { conversations?: unknown[] }
        conversations.value = (data.conversations ?? [])
          .map(normalizeConversation)
          .filter((item): item is AiConversation => item !== null)
      }
    } catch {
      conversations.value = []
    }
    if (!conversations.value.length) {
      createBlankConversation()
    } else {
      const latest = [...conversations.value]
        .filter((conversation) => conversation.entries.length > 0)
        .sort((a, b) => b.updatedAt - a.updatedAt)[0]
      activeId.value = latest?.id ?? conversations.value[conversations.value.length - 1]!.id
    }
  }

  function createBlankConversation(): AiConversation {
    const now = Date.now()
    const conversation: AiConversation = {
      id: nextId('c'),
      title: '',
      createdAt: now,
      updatedAt: now,
      entries: [],
    }
    conversations.value.push(conversation)
    activeId.value = conversation.id
    return conversation
  }

  function ensureActive(): AiConversation {
    const existing = conversations.value.find((item) => item.id === activeId.value)
    if (existing) return existing
    return createBlankConversation()
  }

  function touchConversation(conversation: AiConversation): void {
    conversation.updatedAt = Date.now()
  }

  function locateEntry(
    entryId: string,
  ): { conversation: AiConversation; entry: AiChatEntry } | undefined {
    const active = activeConversation.value
    const activeEntry = active?.entries.find((entry) => entry.id === entryId)
    if (active && activeEntry) return { conversation: active, entry: activeEntry }
    for (const conversation of conversations.value) {
      const entry = conversation.entries.find((item) => item.id === entryId)
      if (entry) return { conversation, entry }
    }
    return undefined
  }

  function findEntry(entryId: string): AiChatEntry | undefined {
    return locateEntry(entryId)?.entry
  }

  function touchEntryConversation(entryId: string): void {
    const found = locateEntry(entryId)
    if (found) touchConversation(found.conversation)
  }

  watch(
    () => auth.user?.id,
    (userId) => {
      if (userId === loadedUserId) return
      if (loadedUserId) persistNow()
      if (saveTimer) {
        clearTimeout(saveTimer)
        saveTimer = null
      }
      loadedUserId = userId ?? null
      if (userId) {
        loadFromStorage(userId)
      } else {
        conversations.value = []
        activeId.value = ''
      }
    },
    { immediate: true },
  )

  watch(
    () => [conversations.value, activeId.value] as const,
    () => schedulePersist(),
    { deep: true },
  )

  function newConversation(): AiConversation {
    const current = activeConversation.value
    if (current && current.entries.length === 0) return current
    const blank = conversations.value.find((item) => item.entries.length === 0)
    if (blank) {
      activeId.value = blank.id
      return blank
    }
    return createBlankConversation()
  }

  function selectConversation(id: string): void {
    if (conversations.value.some((item) => item.id === id)) {
      activeId.value = id
    }
  }

  function deleteConversation(id: string): void {
    const index = conversations.value.findIndex((item) => item.id === id)
    if (index < 0) return
    conversations.value.splice(index, 1)
    if (activeId.value === id) {
      const next = [...conversations.value]
        .filter((item) => item.entries.length > 0)
        .sort((a, b) => b.updatedAt - a.updatedAt)[0]
      activeId.value = next?.id ?? createBlankConversation().id
    }
    persistNow()
  }

  function renameConversation(id: string, title: string): void {
    const conversation = conversations.value.find((item) => item.id === id)
    if (!conversation) return
    conversation.title = title.trim().slice(0, 40)
    touchConversation(conversation)
    persistNow()
  }

  function clearConversation(id: string): void {
    const conversation = conversations.value.find((item) => item.id === id)
    if (!conversation) return
    conversation.entries = []
    touchConversation(conversation)
    persistNow()
  }

  function addUserMessage(input: {
    content: string
    imagePreview?: string
    imageName?: string
  }): string {
    const conversation = ensureActive()
    const now = Date.now()
    const content = input.content.trim()
    if (!conversation.title) {
      const raw = (content || input.imageName || '[图片]').replace(/\s+/g, ' ').trim()
      conversation.title = raw.slice(0, 28)
    }
    const entry: AiChatEntry = {
      id: nextId('u'),
      role: 'user',
      content,
      imagePreview: input.imagePreview,
      imageName: input.imageName,
      createdAt: now,
    }
    conversation.entries.push(entry)
    touchConversation(conversation)
    schedulePersist()
    return entry.id
  }

  function addAssistantEntry(input?: {
    model?: string
    reasoningLevel?: string | null
  }): string {
    const conversation = ensureActive()
    const entry: AiChatEntry = {
      id: nextId('a'),
      role: 'assistant',
      content: '',
      reasoning: '',
      tools: [],
      cards: undefined,
      model: input?.model,
      reasoningLevel: input?.reasoningLevel ?? null,
      createdAt: Date.now(),
    }
    conversation.entries.push(entry)
    touchConversation(conversation)
    schedulePersist()
    return entry.id
  }

  function addAssistantMessage(input: {
    content: string
    reasoning?: string
    cards?: AiChatDraftCard[]
    tools?: AiChatToolStep[]
    error?: boolean
    stopped?: boolean
    model?: string
    reasoningLevel?: string | null
    usage?: AiUsage | null
  }): string {
    const conversation = ensureActive()
    const entry: AiChatEntry = {
      id: nextId('a'),
      role: 'assistant',
      content: input.content,
      reasoning: input.reasoning,
      cards: input.cards,
      tools: input.tools,
      error: input.error,
      stopped: input.stopped,
      model: input.model,
      reasoningLevel: input.reasoningLevel ?? null,
      usage: input.usage ?? null,
      createdAt: Date.now(),
    }
    conversation.entries.push(entry)
    touchConversation(conversation)
    schedulePersist()
    return entry.id
  }

  function appendAssistantDelta(entryId: string, text: string): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    entry.content += text
    touchEntryConversation(entryId)
  }

  function appendAssistantReasoning(entryId: string, text: string): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    entry.reasoning = (entry.reasoning ?? '') + text
    touchEntryConversation(entryId)
  }

  function startAssistantTool(entryId: string, toolId: string, name: string): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    if (!entry.tools) entry.tools = []
    const existing = entry.tools.find((tool) => tool.id === toolId)
    if (existing) {
      existing.name = name
      existing.status = 'running'
    } else {
      entry.tools.push({ id: toolId, name, status: 'running' })
    }
  }

  function finishAssistantTool(entryId: string, toolId: string, ok: boolean): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    const tool = entry.tools?.find((item) => item.id === toolId)
    if (tool) tool.status = ok ? 'done' : 'error'
  }

  function addAssistantCard(entryId: string, card: AiBillDraftCard): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    if (!entry.cards) entry.cards = []
    entry.cards.push({
      ...card,
      cardId: `${Date.now()}-${entry.cards.length}`,
      status: 'pending',
    })
  }

  function finishAssistant(
    entryId: string,
    patch: {
      content?: string
      reasoning?: string
      model?: string
      reasoningLevel?: string | null
      usage?: AiUsage | null
      stopped?: boolean
      error?: boolean
    },
  ): void {
    const entry = findEntry(entryId)
    if (!entry || entry.role !== 'assistant') return
    if (patch.content !== undefined) entry.content = patch.content
    if (patch.reasoning !== undefined) entry.reasoning = patch.reasoning
    if (patch.model !== undefined) entry.model = patch.model
    if (patch.reasoningLevel !== undefined) entry.reasoningLevel = patch.reasoningLevel
    if (patch.usage !== undefined) entry.usage = patch.usage
    if (patch.stopped !== undefined) entry.stopped = patch.stopped
    if (patch.error !== undefined) entry.error = patch.error
    if (patch.stopped) {
      for (const tool of entry.tools ?? []) {
        if (tool.status === 'running') tool.status = 'error'
      }
    }
    touchEntryConversation(entryId)
    persistNow()
  }

  function removeEntry(entryId: string): void {
    const conversation = activeConversation.value
    if (!conversation) return
    const index = conversation.entries.findIndex((entry) => entry.id === entryId)
    if (index >= 0) {
      conversation.entries.splice(index, 1)
      touchConversation(conversation)
      persistNow()
    }
  }

  /** 删除指定消息及其之后的所有消息（用于编辑用户消息或重新生成） */
  function truncateFrom(entryId: string): AiChatEntry[] {
    const conversation = activeConversation.value
    if (!conversation) return []
    const index = conversation.entries.findIndex((entry) => entry.id === entryId)
    if (index < 0) return []
    const removed = conversation.entries.splice(index)
    touchConversation(conversation)
    persistNow()
    return removed
  }

  function setCardStatus(
    entryId: string,
    cardId: string,
    status: AiChatCardStatus,
  ): void {
    const entry = findEntry(entryId)
    const card = entry?.cards?.find((item) => item.cardId === cardId)
    if (card) {
      card.status = status
      persistNow()
    }
  }

  function reset(): void {
    const conversation = activeConversation.value
    if (!conversation) {
      createBlankConversation()
      return
    }
    conversation.entries = []
    touchConversation(conversation)
    persistNow()
  }

  return {
    conversations,
    activeId,
    activeConversation,
    entries,
    sortedConversations,
    newConversation,
    selectConversation,
    deleteConversation,
    renameConversation,
    clearConversation,
    addUserMessage,
    addAssistantEntry,
    addAssistantMessage,
    appendAssistantDelta,
    appendAssistantReasoning,
    startAssistantTool,
    finishAssistantTool,
    addAssistantCard,
    finishAssistant,
    removeEntry,
    truncateFrom,
    setCardStatus,
    reset,
    persistNow,
  }
})

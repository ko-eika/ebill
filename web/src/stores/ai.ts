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

export interface AiChatEntry {
  id: string
  role: 'user' | 'assistant'
  content: string
  /** 用户消息附带的图片预览（dataURL），仅用于界面展示 */
  imagePreview?: string
  /** 助手消息附带的草稿卡片 */
  cards?: AiChatDraftCard[]
  /** 是否请求失败提示 */
  error?: boolean
  model?: string
  createdAt: number
}

/** 助手会话 Store：跨页面保留当前会话（刷新 / 切换账号清空） */
export const useAiChatStore = defineStore('aiChat', () => {
  const auth = useAuthStore()
  const entries = ref<AiChatEntry[]>([])
  let seq = 0

  watch(
    () => auth.user?.id,
    () => {
      entries.value = []
    },
  )

  function nextId(prefix: string): string {
    seq += 1
    return `${prefix}-${Date.now()}-${seq}`
  }

  function addUserMessage(input: { content: string; imagePreview?: string }): void {
    entries.value.push({
      id: nextId('u'),
      role: 'user',
      content: input.content,
      imagePreview: input.imagePreview,
      createdAt: Date.now(),
    })
  }

  function addAssistantMessage(input: {
    content: string
    cards?: AiChatDraftCard[]
    error?: boolean
    model?: string
  }): void {
    entries.value.push({
      id: nextId('a'),
      role: 'assistant',
      content: input.content,
      cards: input.cards,
      error: input.error,
      model: input.model,
      createdAt: Date.now(),
    })
  }

  function reset(): void {
    entries.value = []
  }

  return { entries, addUserMessage, addAssistantMessage, reset }
})

import i18n from '@/i18n'
import { basePath, getCsrfToken, http, notifyUnauthorized } from './http'

/** 可见范围：仅自己 / 指定用户 / 所有人（供应商级别） */
export type AiModelVisibility = 'private' | 'shared' | 'public'

/** 协议类型：目前仅 OpenAI 兼容 /chat/completions */
export type AiProtocol = 'openai'

/** 模型支持的输入类型 */
export type AiInputType = 'text' | 'image' | 'audio' | 'video'

/** 推理等级标签（动态，不限定固定枚举；如 off / none / low / high / xhigh） */
export type AiReasoningLevel = string

/** 推理等级 → 请求体顶层补丁，例如 { high: { reasoning_effort: 'high' } } */
export type AiReasoningMapping = Record<string, Record<string, unknown>>

/** 供应商配置（密钥只写不读：接口只返回 hasApiKey，绝不返回 apiKey） */
export interface AiProvider {
  id: string
  name: string
  protocol: string
  /** 接口地址：仅所有者可见 */
  baseUrl: string | null
  ownerId: string
  ownerName: string
  isOwner: boolean
  visibility: AiModelVisibility
  /** 被授权用户 id 列表：仅所有者可见 */
  sharedUserIds: string[]
  enabled: boolean
  hasApiKey: boolean
  modelCount: number
  createdAt: string
  updatedAt: string
  /** 仅 GET /ai/providers 返回：该供应商下当前用户可见的模型列表 */
  models?: AiModel[]
}

export interface AiProviderWritePayload {
  name?: string
  protocol?: string
  baseUrl?: string
  /** 留空 / 省略 = 保留原密钥；新建时留空 = 无密钥 */
  apiKey?: string
  clearApiKey?: boolean
  enabled?: boolean
  visibility?: AiModelVisibility
  sharedUserIds?: string[]
}

/** 单个模型配置：挂在一个供应商下，记录能力与参数 */
export interface AiModel {
  id: string
  providerId: string
  providerName: string
  providerProtocol: string
  providerEnabled: boolean
  name: string
  /** 上游模型 ID，例如 qwen/qwen3.5-9b */
  model: string
  /** 所属供应商接口地址：仅所有者可见 */
  baseUrl: string | null
  ownerId: string
  ownerName: string
  isOwner: boolean
  visibility: AiModelVisibility
  sharedUserIds: string[]
  /** 生效状态：模型与供应商都已启用 */
  enabled: boolean
  /** 模型自身启用开关 */
  modelEnabled: boolean
  temperature: number
  /** maxTokens 为旧字段别名，与 maxOutputTokens 相同 */
  maxTokens: number
  maxOutputTokens: number
  contextWindow: number
  inputTypes: AiInputType[]
  supportsTools: boolean
  /** 由 inputTypes 是否包含 image 推导 */
  supportsVision: boolean
  /** 是否配置了非 off 的推理等级 */
  reasoning: boolean
  reasoningLevels: AiReasoningLevel[]
  /** 推理参数映射：仅所有者可见 */
  reasoningMapping: AiReasoningMapping | null
  /** 后端兼容字段：未传时按已配置等级自动推断，前端不再提供配置 */
  defaultReasoningLevel: AiReasoningLevel | null
  /** 额外请求参数 JSON 字符串：仅所有者可见 */
  extraBody: string | null
  hasApiKey: boolean
  lastTestAt: string | null
  lastTestOk: boolean | null
  lastTestMessage: string
  createdAt: string
  updatedAt: string
}

export interface AiModelWritePayload {
  name?: string
  model?: string
  contextWindow?: number
  maxOutputTokens?: number
  inputTypes?: AiInputType[]
  supportsTools?: boolean
  temperature?: number
  reasoningLevels?: AiReasoningLevel[]
  reasoningMapping?: AiReasoningMapping
  extraBody?: string
  enabled?: boolean
}

export interface AiTestCheck {
  key: string
  ok: boolean
  ms: number
  message: string
}

export interface AiTestResult {
  ok: boolean
  latencyMs: number
  message: string
  checks: AiTestCheck[]
}

export interface AiTestPayload {
  /** 已保存模型：未传字段复用已存配置 */
  id?: string
  /** 已保存供应商：复用其接口地址与密钥测试草稿模型 */
  providerId?: string
  baseUrl?: string
  apiKey?: string
  model?: string
  supportsTools?: boolean
  extraBody?: string
  maxTokens?: number
  maxOutputTokens?: number
  temperature?: number
  reasoningLevels?: AiReasoningLevel[]
  reasoningMapping?: AiReasoningMapping
}

export interface AiChatImage {
  dataUrl: string
  name?: string
}

export interface AiChatMessage {
  role: 'user' | 'assistant'
  content: string
}

export interface AiChatRequest {
  modelId: string
  ledgerId?: string
  messages: AiChatMessage[]
  image?: AiChatImage
  /** 本次对话使用的推理等级（需在模型配置的等级内；缺省用模型默认等级） */
  reasoningLevel?: string
}

export interface AiUsage {
  promptTokens: number
  completionTokens: number
  totalTokens: number
}

/** 助手生成的账目草稿卡片（只有用户确认后才会真正保存） */
export interface AiBillDraftCard {
  type: 'bill_draft'
  ledgerId: string
  ledgerName: string
  title: string
  amount: number
  date: string
  /** 匹配到的已有分类；未匹配时为 null */
  categoryId: string | null
  categoryName: string | null
  /** 模型建议的新分类名（未匹配现有分类时） */
  suggestedCategoryName: string | null
  payerId: string
  payerName: string
  bearers: Array<{ memberId: string; name: string; amount: number }>
  note: string
}

export interface AiChatResponse {
  reply: string
  cards: AiBillDraftCard[]
  model: string
  reasoningLevel?: string | null
  usage: AiUsage | null
}

/** 流式对话事件（SSE） */
export type AiChatStreamEvent =
  | { type: 'meta'; model: string; reasoningLevel?: string | null }
  | { type: 'reasoning'; delta: string }
  | { type: 'delta'; delta: string }
  | { type: 'tool_start'; id: string; name: string }
  | { type: 'tool_done'; id: string; name: string; ok: boolean }
  | { type: 'card'; card: AiBillDraftCard }
  | {
      type: 'done'
      reply: string
      reasoning?: string
      model: string
      reasoningLevel?: string | null
      usage: AiUsage | null
    }
  | { type: 'error'; code?: string; message: string }

// ---------- 供应商 ----------

export async function fetchAiProviders(): Promise<{ providers: AiProvider[] }> {
  const { data } = await http.get<{ providers: AiProvider[] }>('/ai/providers')
  return data
}

export async function createAiProvider(
  payload: AiProviderWritePayload,
): Promise<AiProvider> {
  const { data } = await http.post<{ provider: AiProvider }>('/ai/providers', payload)
  return data.provider
}

export async function updateAiProvider(
  id: string,
  payload: AiProviderWritePayload,
): Promise<AiProvider> {
  const { data } = await http.patch<{ provider: AiProvider }>(
    `/ai/providers/${id}`,
    payload,
  )
  return data.provider
}

export async function deleteAiProvider(id: string): Promise<void> {
  await http.delete(`/ai/providers/${id}`)
}

// ---------- 模型 ----------

export async function fetchAiModels(): Promise<{
  models: AiModel[]
  defaultModelId: string | null
}> {
  const { data } = await http.get<{
    models: AiModel[]
    defaultModelId: string | null
  }>('/ai/models')
  return data
}

export async function createAiModel(
  providerId: string,
  payload: AiModelWritePayload,
): Promise<AiModel> {
  const { data } = await http.post<{ model: AiModel }>(
    `/ai/providers/${providerId}/models`,
    payload,
  )
  return data.model
}

export async function updateAiModel(
  id: string,
  payload: AiModelWritePayload,
): Promise<AiModel> {
  const { data } = await http.patch<{ model: AiModel }>(
    `/ai/models/${id}`,
    payload,
  )
  return data.model
}

export async function deleteAiModel(id: string): Promise<void> {
  await http.delete(`/ai/models/${id}`)
}

export async function fetchAiPrefs(): Promise<{ defaultModelId: string | null }> {
  const { data } = await http.get<{ defaultModelId: string | null }>(
    '/ai/prefs',
  )
  return data
}

export async function updateAiPrefs(
  defaultModelId: string | null,
): Promise<{ defaultModelId: string | null }> {
  const { data } = await http.put<{ defaultModelId: string | null }>(
    '/ai/prefs',
    { defaultModelId },
  )
  return data
}

/** 测试模型连通性（可能触发多轮上游请求，单独放宽超时） */
export async function testAiModel(payload: AiTestPayload): Promise<AiTestResult> {
  const { data } = await http.post<AiTestResult>('/ai/models/test', payload, {
    timeout: 150_000,
  })
  return data
}

/** 与 AI 助手对话（可能包含多轮工具调用与图片识图，超时放宽到 3 分钟） */
export async function chatAi(payload: AiChatRequest): Promise<AiChatResponse> {
  const { data } = await http.post<AiChatResponse>('/ai/chat', payload, {
    timeout: 180_000,
  })
  return data
}

interface StreamErrorBody {
  error?: { code?: string; message?: string }
}

async function readStreamError(res: Response): Promise<string> {
  try {
    const body = (await res.json()) as StreamErrorBody
    if (body?.error?.message) return body.error.message
  } catch {
    // ignore invalid error body
  }
  return res.status === 401
    ? i18n.global.t('common.errUnauthorized')
    : i18n.global.t('common.errRequest')
}

/**
 * 与 AI 助手流式对话：逐事件回调 `meta / reasoning / delta / tool_start / tool_done / card / done / error`。
 * 通过 AbortSignal 可随时停止生成（服务端检测到断开后终止上游请求）。
 */
export async function chatAiStream(
  payload: AiChatRequest,
  options: {
    signal?: AbortSignal
    onEvent: (event: AiChatStreamEvent) => void
  },
): Promise<void> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
  }
  const csrf = getCsrfToken()
  if (csrf) headers['X-CSRF-Token'] = csrf
  const res = await fetch(`${basePath}/api/ai/chat/stream`, {
    method: 'POST',
    credentials: 'include',
    headers,
    body: JSON.stringify(payload),
    signal: options.signal,
  })
  if (res.status === 401) {
    notifyUnauthorized()
    throw new Error(await readStreamError(res))
  }
  if (!res.ok) {
    throw new Error(await readStreamError(res))
  }
  if (!res.body) {
    throw new Error(i18n.global.t('aiAssistant.errStreamEmpty'))
  }
  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  let buffer = ''
  const consume = (raw: string) => {
    const dataLines = raw
      .split(/\r?\n/)
      .filter((line) => line.startsWith('data:'))
      .map((line) => line.slice(5).replace(/^ /, ''))
    if (!dataLines.length) return
    const data = dataLines.join('\n').trim()
    if (!data || data === '[DONE]') return
    let event: AiChatStreamEvent
    try {
      event = JSON.parse(data) as AiChatStreamEvent
    } catch {
      return
    }
    options.onEvent(event)
    if (event.type === 'error') {
      throw new Error(event.message || i18n.global.t('aiAssistant.errStreamFailed'))
    }
  }
  const drain = () => {
    for (;;) {
      const lf = buffer.indexOf('\n\n')
      const crlf = buffer.indexOf('\r\n\r\n')
      if (lf < 0 && crlf < 0) return
      const useLf = lf >= 0 && (crlf < 0 || lf < crlf)
      const index = useLf ? lf : crlf
      const length = useLf ? 2 : 4
      const raw = buffer.slice(0, index)
      buffer = buffer.slice(index + length)
      consume(raw)
    }
  }
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      buffer += decoder.decode(value, { stream: true })
      drain()
    }
    buffer += decoder.decode()
    drain()
    const tail = buffer.trim()
    if (tail) consume(tail)
  } finally {
    reader.releaseLock()
  }
}

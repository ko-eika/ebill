import { http } from './http'

/** 模型可见范围：仅自己 / 指定用户 / 所有人 */
export type AiModelVisibility = 'private' | 'shared' | 'public'

/** 模型配置（密钥只写不读：接口只返回 hasApiKey，绝不返回 apiKey） */
export interface AiModel {
  id: string
  name: string
  /** 上游模型 ID，例如 qwen/qwen3.5-9b */
  model: string
  /** 接口地址：仅所有者可见，共享 / 公开模型为 null */
  baseUrl: string | null
  ownerId: string
  ownerName: string
  isOwner: boolean
  visibility: AiModelVisibility
  /** 被共享用户 id 列表：仅所有者可见 */
  sharedUserIds: string[]
  enabled: boolean
  temperature: number
  maxTokens: number
  /** 是否开启深度思考（关闭可显著提升响应速度） */
  reasoning: boolean
  supportsTools: boolean
  supportsVision: boolean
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
  name: string
  baseUrl: string
  /** 留空 / 省略 = 保留原密钥；新增时留空 = 无密钥 */
  apiKey?: string
  clearApiKey?: boolean
  model: string
  temperature?: number
  maxTokens?: number
  reasoning?: boolean
  supportsTools?: boolean
  supportsVision?: boolean
  extraBody?: string
  enabled?: boolean
  visibility?: AiModelVisibility
  sharedUserIds?: string[]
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
  /** 已保存模型：不传的字段复用已存配置，空白密钥复用已保存 Key */
  id?: string
  baseUrl?: string
  apiKey?: string
  model?: string
  reasoning?: boolean
  supportsTools?: boolean
  extraBody?: string
  maxTokens?: number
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
  usage: AiUsage | null
}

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
  payload: AiModelWritePayload,
): Promise<AiModel> {
  const { data } = await http.post<{ model: AiModel }>('/ai/models', payload)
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

import axios from 'axios'
import i18n from '@/i18n'

/**
 * 部署路径前缀：来自 index.html 的 `<base href>`。
 * 根路径部署时是 `""`；`BASE_PATH=/ebill` 时后端会把它改写成 `/ebill/`。
 */
function resolveBasePath(): string {
  const href = document.querySelector('base')?.getAttribute('href') || '/'
  return href.replace(/\/+$/, '')
}

export const basePath = resolveBasePath()

/** 当前会话的 CSRF token（登录 / 初始化 / `/auth/me` 响应返回，随会话绑定） */
let csrfToken = ''

export function setCsrfToken(token: string): void {
  csrfToken = token
}

export function getCsrfToken(): string {
  return csrfToken
}

export function clearCsrfToken(): void {
  csrfToken = ''
}

let onUnauthorized: (() => void) | null = null

export function setUnauthorizedHandler(handler: () => void): void {
  onUnauthorized = handler
}

export function notifyUnauthorized(): void {
  onUnauthorized?.()
}

export const http = axios.create({
  baseURL: `${basePath}/api`,
  timeout: 10_000,
  withCredentials: true,
})

// 非安全方法自动带 X-CSRF-Token（与服务端会话校验配套）
http.interceptors.request.use((config) => {
  const method = (config.method ?? 'get').toUpperCase()
  if (method !== 'GET' && method !== 'HEAD' && method !== 'OPTIONS' && csrfToken) {
    config.headers.set('X-CSRF-Token', csrfToken)
  }
  return config
})

// 任意 401（登录 / 初始化接口自身除外）→ 清空登录态并回登录页
http.interceptors.response.use(undefined, (error) => {
  if (axios.isAxiosError(error) && error.response?.status === 401) {
    const url = error.config?.url ?? ''
    if (!url.includes('/auth/login') && !url.includes('/auth/setup')) {
      onUnauthorized?.()
    }
  }
  return Promise.reject(error)
})

interface ApiErrorBody {
  error?: {
    message?: string
  }
}

export function getApiErrorMessage(
  error: unknown,
  fallback?: string,
): string {
  if (axios.isAxiosError(error)) {
    const message = (error.response?.data as ApiErrorBody | undefined)?.error?.message
    if (message) {
      return message
    }
    if (error.code === 'ERR_NETWORK') {
      return i18n.global.t('common.errNetwork')
    }
  }
  return fallback ?? i18n.global.t('common.errRequest')
}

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

export const http = axios.create({
  baseURL: `${basePath}/api`,
  timeout: 10_000,
  withCredentials: true,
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

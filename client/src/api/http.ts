import axios from 'axios'
import i18n from '@/i18n'

export const http = axios.create({
  baseURL: '/api',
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

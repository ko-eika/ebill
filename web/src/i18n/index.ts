import { createI18n } from 'vue-i18n'
import en from './en'
import zhCN from './zh-CN'

export type AppLocale = 'zh-CN' | 'en'

/**
 * 语言优先级：用户显式选择（localStorage）> 系统语言 > 简体中文。
 * 系统语言以 en 开头用英文，其余未适配语言回退中文。
 */
export function detectLocale(): AppLocale {
  try {
    const saved = localStorage.getItem('eb-locale')
    if (saved === 'zh-CN' || saved === 'en') {
      return saved
    }
  } catch {
    // 隐私模式等场景 localStorage 不可用，直接走系统语言
  }
  const tag = (typeof navigator !== 'undefined' ? navigator.language : '') ?? ''
  return tag.toLowerCase().startsWith('en') ? 'en' : 'zh-CN'
}

export const i18n = createI18n({
  legacy: false,
  locale: detectLocale(),
  fallbackLocale: 'zh-CN',
  messages: {
    'zh-CN': zhCN,
    en,
  },
})

export default i18n

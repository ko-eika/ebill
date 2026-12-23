/** 金额格式化：¥1,260.00 */
export function formatMoney(amount: number): string {
  const value = Math.abs(amount).toLocaleString('zh-CN', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })
  return `${amount < 0 ? '-' : ''}¥${value}`
}

/** 文件大小格式化：128 KB / 1.2 MB */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

/** 本地日期 YYYY-MM-DD */
export function toLocalDate(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

/** 今天（本地）YYYY-MM-DD */
export function todayISO(): string {
  return toLocalDate(new Date())
}

/** 当前月份 YYYY-MM */
export function currentMonth(): string {
  return todayISO().slice(0, 7)
}

const ZH_WEEKDAYS = ['星期日', '星期一', '星期二', '星期三', '星期四', '星期五', '星期六']

/** 时间线日期标题：2026年12月18日 星期五（英文使用完整星期） */
export function formatDateWithWeekday(date: string, locale = 'zh-CN'): string {
  const parts = date.split('-').map(Number)
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return date
  const [year, month, day] = parts
  const value = new Date(year!, month! - 1, day!)
  if (locale === 'zh-CN') {
    return `${year}年${month}月${day}日 ${ZH_WEEKDAYS[value.getDay()] ?? ''}`
  }
  return new Intl.DateTimeFormat(locale, {
    year: 'numeric',
    month: 'long',
    day: 'numeric',
    weekday: 'long',
  }).format(value)
}
